//! What a scan's work costs, and from it the remaining time the scan reports.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::daemon::utils::scanner::{PORT_SCAN_BATCH_MAX, SCAN_TIMEOUT};

/// Ports of one host scanned between two progress steps. Each step waits for its slowest port, so
/// a step of the largest batch keeps those waits few on a host that drops probes. A longer step
/// would outlast the watchdog's activity limit at the lowest rates.
pub(super) const PORTS_PER_STEP: usize = PORT_SCAN_BATCH_MAX;

/// What a deep scan spends on a host besides its TCP port scan: UDP and application probes,
/// endpoint requests and certificates.
const OTHER_PROBES_COST_CS: usize = 800; // ~8 seconds

/// Time (centiseconds) to start `ports` probes at a rate, where 0 is no limit.
fn paced_cost_cs(ports: usize, scan_rate_pps: u32) -> usize {
    (ports * 100)
        .checked_div(scan_rate_pps as usize)
        .unwrap_or_default()
}

/// Cost (centiseconds) of deep-scanning one host over `ports` TCP ports, for a host that answers.
/// One that drops probes takes longer, which the measured pace accounts for.
pub(super) fn deep_scan_cost_cs(ports: usize, scan_rate_pps: u32) -> usize {
    paced_cost_cs(ports, scan_rate_pps) + OTHER_PROBES_COST_CS
}

/// Cost (centiseconds) of a non-interfaced IP's TCP responsiveness check, which most of these
/// addresses leave unanswered: `ports` probes, `batch_size` at a time, each timing out twice.
/// Counted in the cost model, seeded into the total up front and accrued as each check finishes,
/// so progress and remaining time reflect draining a large non-interfaced range.
pub(super) fn responsiveness_cost_cs(ports: usize, batch_size: usize, scan_rate_pps: u32) -> usize {
    let timeouts_cs = 2 * SCAN_TIMEOUT.as_millis() as usize / 10;
    let by_batch = ports * timeouts_cs / batch_size.max(1);
    by_batch
        .max(paced_cost_cs(ports, scan_rate_pps))
        .max(timeouts_cs)
}

/// The share of `cost` that step `step` (from 0) of `steps` accrues. The shares add up to `cost`.
pub(super) fn step_cost(cost: usize, step: usize, steps: usize) -> usize {
    let steps = steps.max(1);
    cost * (step + 1) / steps - cost * step / steps
}

/// How far each running port scan is.
#[derive(Debug, Default)]
pub(super) struct RunningPortScans(Mutex<HashMap<IpAddr, PortScanProgress>>);

#[derive(Debug)]
struct PortScanProgress {
    started: Instant,
    last_step: Instant,
    done: usize,
    steps: usize,
}

impl RunningPortScans {
    /// Record that the port scan of `ip`, running since `started`, finished `done` of `steps`.
    pub(super) fn advance(
        &self,
        ip: IpAddr,
        started: Instant,
        now: Instant,
        done: usize,
        steps: usize,
    ) {
        let Ok(mut scans) = self.0.lock() else {
            return;
        };
        if done >= steps {
            scans.remove(&ip);
        } else {
            scans.insert(
                ip,
                PortScanProgress {
                    started,
                    last_step: now,
                    done,
                    steps,
                },
            );
        }
    }

    /// The longest any running port scan still takes at its own pace. The scan as a whole can't
    /// end sooner, however fast the other hosts went.
    pub(super) fn longest_remaining(&self, now: Instant) -> Duration {
        let Ok(scans) = self.0.lock() else {
            return Duration::ZERO;
        };
        scans
            .values()
            .map(|scan| {
                let per_step = (scan.last_step - scan.started).div_f64(scan.done.max(1) as f64);
                per_step
                    .mul_f64((scan.steps - scan.done) as f64)
                    .saturating_sub(now.saturating_duration_since(scan.last_step))
            })
            .max()
            .unwrap_or_default()
    }
}

/// What the deep scans have done so far, for the time they still take.
#[derive(Debug, Clone, Copy)]
pub(super) struct DeepScanWork {
    pub(super) elapsed: Duration,
    /// `elapsed` when the most recent host finished.
    pub(super) last_host_finished: Duration,
    /// Hosts scanned at once.
    pub(super) concurrency: usize,
    pub(super) hosts_discovered: usize,
    /// Addresses that turned out to have no host are in here too, but not in `hosts_discovered`.
    pub(super) hosts_scanned: usize,
    pub(super) total_cost: usize,
    pub(super) completed_cost: usize,
    pub(super) longest_running: Duration,
}

impl DeepScanWork {
    /// The time the deep scans still take.
    ///
    /// By cost, which also covers addresses still to be checked for a host. By hosts, once a full
    /// round of them has finished: before that, the time per finished host says nothing about
    /// the ones that ran beside it. Never below what the slowest running host still needs.
    pub(super) fn remaining(&self) -> Duration {
        let by_cost = match self.completed_cost {
            0 => Duration::ZERO,
            done => self
                .elapsed
                .mul_f64(self.total_cost.saturating_sub(done) as f64 / done as f64),
        };
        let by_hosts = if self.hosts_scanned >= self.concurrency.max(1) {
            // Paced to the last finish and counted down from there: until the next one, the time
            // that passes is work done, not a slower pace.
            self.last_host_finished
                .mul_f64(
                    self.hosts_discovered.saturating_sub(self.hosts_scanned) as f64
                        / self.hosts_scanned as f64,
                )
                .saturating_sub(self.elapsed.saturating_sub(self.last_host_finished))
        } else {
            Duration::ZERO
        };
        by_cost.max(by_hosts).max(self.longest_running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: usize = 65_535;

    fn within_a_third(estimate: Duration, truth: Duration) -> bool {
        estimate >= truth.mul_f64(0.67) && estimate <= truth.mul_f64(1.33)
    }

    /// An unlimited scan is never estimated longer than one with a high rate.
    #[test]
    fn a_scan_without_a_rate_costs_no_more_than_a_fast_one() {
        assert!(deep_scan_cost_cs(FULL, 0) <= deep_scan_cost_cs(FULL, 10_000));
        assert!(responsiveness_cost_cs(229, 200, 0) <= responsiveness_cost_cs(229, 200, 10_000));
    }

    #[test]
    fn the_steps_of_a_host_add_up_to_its_cost() {
        for (cost, steps) in [(66_335, 66), (1_029, 1), (7, 3)] {
            let sum: usize = (0..steps).map(|step| step_cost(cost, step, steps)).sum();
            assert_eq!(sum, cost);
        }
    }

    /// 200 equal hosts, 118 at once, 13 minutes each: when the first one finishes, the other 117
    /// are nearly done and 82 are still to start, so one more round remains.
    #[test]
    fn the_first_finished_host_does_not_multiply_the_remaining_time() {
        let host = deep_scan_cost_cs(FULL, 100);
        let round = Duration::from_secs(13 * 60);
        let work = DeepScanWork {
            elapsed: round,
            last_host_finished: round,
            concurrency: 118,
            hosts_discovered: 200,
            hosts_scanned: 1,
            total_cost: 200 * host,
            completed_cost: 118 * host,
            longest_running: Duration::from_secs(5),
        };
        assert!(
            within_a_third(work.remaining(), round.mul_f64(82.0 / 118.0)),
            "{:?}",
            work.remaining()
        );
    }

    /// The same scan at the end of its second round: no host has finished since the first round,
    /// and the 82 that remain are seconds from done.
    #[test]
    fn the_remaining_time_falls_while_a_round_of_hosts_runs() {
        let host = deep_scan_cost_cs(FULL, 100);
        let round = Duration::from_secs(13 * 60);
        let work = DeepScanWork {
            elapsed: round * 2,
            last_host_finished: round,
            concurrency: 118,
            hosts_discovered: 200,
            hosts_scanned: 118,
            total_cost: 200 * host,
            completed_cost: 200 * host - 82 * host / 100,
            longest_running: Duration::from_secs(8),
        };
        assert!(
            work.remaining() < Duration::from_secs(60),
            "{:?}",
            work.remaining()
        );
    }

    /// 199 of 200 hosts are done and one that drops probes has 10 of its 66 steps behind it.
    #[test]
    fn one_slow_host_left_holds_the_remaining_time() {
        let started = Instant::now();
        let elapsed = Duration::from_secs(10 * 35);
        let now = started + elapsed;
        let running = RunningPortScans::default();
        running.advance("10.0.0.9".parse().unwrap(), started, now, 10, 66);

        let host = deep_scan_cost_cs(FULL, 100);
        let work = DeepScanWork {
            elapsed: Duration::from_secs(26 * 60),
            last_host_finished: Duration::from_secs(26 * 60),
            concurrency: 118,
            hosts_discovered: 200,
            hosts_scanned: 199,
            total_cost: 200 * host,
            completed_cost: 199 * host + host * 10 / 66,
            longest_running: running.longest_remaining(now),
        };
        assert!(
            within_a_third(work.remaining(), Duration::from_secs(56 * 35)),
            "{:?}",
            work.remaining()
        );
    }

    #[test]
    fn a_finished_port_scan_no_longer_counts() {
        let started = Instant::now();
        let now = started + Duration::from_secs(60);
        let ip = "10.0.0.9".parse().unwrap();
        let running = RunningPortScans::default();
        running.advance(ip, started, now, 1, 2);
        assert!(!running.longest_remaining(now).is_zero());
        running.advance(ip, started, now, 2, 2);
        assert!(running.longest_remaining(now).is_zero());
    }
}

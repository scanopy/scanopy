//! Windows ICMP echo via the native iphlpapi API.
//!
//! Mirrors [`super::super::arp::sendarp`], which already reaches into this same Windows module for
//! `SendARP`. Unlike the raw-socket path this needs **no administrator rights**, which makes
//! Windows the one platform where ICMP is cheaper to obtain than ARP.

#[cfg(target_family = "windows")]
use std::net::Ipv4Addr;
#[cfg(target_family = "windows")]
use std::sync::Arc;
#[cfg(target_family = "windows")]
use std::sync::atomic::AtomicU64;

#[cfg(target_family = "windows")]
use anyhow::Result;

#[cfg(target_family = "windows")]
use super::types::IcmpScanResult;
#[cfg(target_family = "windows")]
use crate::daemon::utils::windows_ip_helper::IcmpEcho;

/// Concurrent echoes in flight, matching the SendARP path's chunking.
#[cfg(target_family = "windows")]
pub(crate) const ECHO_CONCURRENCY: usize = 50;

/// Per-request timeout in milliseconds. A LAN round trip is single-digit milliseconds; this is
/// generous enough for a slow device without stalling a sweep on a dead address.
#[cfg(target_family = "windows")]
pub(crate) const ECHO_TIMEOUT_MS: u32 = 1000;

/// Whether ICMP echo is usable. On Windows the API is always present and needs no privileges;
/// this only confirms a handle can be opened.
#[cfg(target_family = "windows")]
pub fn is_available() -> bool {
    match IcmpEcho::open() {
        Ok(_) => true,
        Err(e) => {
            // Reported on the run as `IcmpSweepUnavailable`. This keeps the OS error.
            tracing::debug!(error = %e, "IcmpCreateFile failed");
            false
        }
    }
}

/// Sweep `targets` with ICMP echo requests, streaming responders as they answer.
///
/// Same contract as the raw-socket path: `retries` extra rounds go only to addresses that stayed
/// silent, and `packets_sent` counts every attempt so the caller's progress paces against the
/// real send schedule.
#[cfg(target_family = "windows")]
pub fn sweep(
    targets: Vec<Ipv4Addr>,
    retries: u32,
    rate_pps: u32,
    packets_sent: Arc<AtomicU64>,
) -> Result<std::sync::mpsc::Receiver<IcmpScanResult>> {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let (tx, rx) = std::sync::mpsc::channel();
    let send_delay = Duration::from_micros(1_000_000 / rate_pps.max(1) as u64);
    let total_rounds = 1 + retries;

    std::thread::spawn(move || {
        let found: Mutex<HashSet<Ipv4Addr>> = Mutex::new(HashSet::new());

        for _round in 1..=total_rounds {
            let round_targets: Vec<Ipv4Addr> = {
                let found = found.lock().unwrap();
                targets
                    .iter()
                    .filter(|ip| !found.contains(ip))
                    .copied()
                    .collect()
            };
            if round_targets.is_empty() {
                break;
            }

            for chunk in round_targets.chunks(ECHO_CONCURRENCY) {
                std::thread::scope(|s| {
                    for &ip in chunk {
                        let tx = tx.clone();
                        let found = &found;
                        let packets_sent = packets_sent.clone();
                        s.spawn(move || {
                            packets_sent.fetch_add(1, Ordering::Relaxed);
                            if !echo_single(ip) {
                                return;
                            }
                            let mut found = found.lock().unwrap();
                            if found.insert(ip) {
                                tracing::debug!(ip = %ip, "ICMP: Host answered echo");
                                let _ = tx.send(IcmpScanResult { ip });
                            }
                        });
                    }
                });
                // Rate-limit per chunk rather than per packet: the chunk already blocks for up to
                // ECHO_TIMEOUT_MS, so sleeping per packet would compound into a far slower sweep
                // than the configured rate implies.
                std::thread::sleep(send_delay * chunk.len() as u32);
            }
        }
    });

    Ok(rx)
}

/// One echo request. `true` only when the target itself answered.
#[cfg(target_family = "windows")]
fn echo_single(target_ip: Ipv4Addr) -> bool {
    IcmpEcho::open().is_ok_and(|icmp| icmp.answers(target_ip, ECHO_TIMEOUT_MS))
}

// Stubs for non-Windows platforms, which use the raw-socket path instead.
#[cfg(not(target_family = "windows"))]
pub fn is_available() -> bool {
    false
}

#[cfg(not(target_family = "windows"))]
pub fn sweep(
    _targets: Vec<std::net::Ipv4Addr>,
    _retries: u32,
    _rate_pps: u32,
    _packets_sent: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> anyhow::Result<std::sync::mpsc::Receiver<super::types::IcmpScanResult>> {
    Err(anyhow::anyhow!("IcmpSendEcho is only available on Windows"))
}

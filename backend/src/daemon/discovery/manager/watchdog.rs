//! The session watchdog: ends a session that ignored its cancellation, outlived its maximum
//! duration, stopped advancing or stopped its heartbeat, and exits the daemon for its supervisor to restart when the
//! session's task survives the abort.

use anyhow::anyhow;
use chrono::{DateTime, Utc};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{DaemonDiscoverySessionManager, Stopped, scan_settings_of};
use crate::daemon::discovery::service::ops::{DiscoveryAbort, DiscoveryOps};
use crate::daemon::discovery::service::phase::{HEARTBEAT_LIMIT, ScanPhase};
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::discovery::r#impl::scan_settings::defaults;
use crate::server::discovery::r#impl::types::DiscoveryType;

/// How far past a session's own maximum duration the watchdog waits before stopping it. The scan
/// enforces that maximum itself inside the network phase; the margin lets that check fire first
/// whenever it can, so the watchdog only acts on a session stuck somewhere the check never runs.
const WATCHDOG_MARGIN: Duration = Duration::from_secs(10 * 60);

/// How long a session may run without advancing before the watchdog stops it. Above the longest
/// stretch a healthy scan goes without advancing: one SNMP execute, capped at 15 minutes.
const SESSION_ACTIVITY_LIMIT: Duration = Duration::from_secs(20 * 60);

/// How long a cancelled session has to stop on its own before the watchdog aborts it, and how long
/// an aborted session's task has to end before the watchdog restarts the daemon.
pub(super) const CANCEL_GRACE: Duration = Duration::from_secs(30);

/// How long the watchdog spends reporting a stuck session before it exits anyway. Covers the
/// DaemonPoll report's own 10-second limit.
const STUCK_REPORT_TIMEOUT: Duration = Duration::from_secs(20);

/// How often the watchdog checks the running session.
const WATCH_INTERVAL: Duration = Duration::from_secs(5);

/// The exit code of a daemon that exits to recover from a stuck session. Nonzero, so every
/// supervisor restarts it: Docker's `unless-stopped`, systemd's `Restart=always`, launchd's
/// `KeepAlive`, BSD's `daemon -r` and the Windows service's failure action.
const STUCK_EXIT_CODE: i32 = 70;

/// A session whose task kept running after the watchdog aborted it.
#[derive(Debug, Clone, Copy)]
pub struct StuckSession {
    pub session_id: Uuid,
    pub phase: ScanPhase,
    /// How long it went without responding: from its last heartbeat, or from the stop when that
    /// came first.
    pub stuck_for: Duration,
}

/// What the watchdog does with a stuck session once its failure is reported.
pub(super) type StuckExit = Arc<dyn Fn(&StuckSession) + Send + Sync>;

/// Exit so the supervisor restarts the daemon. A task stuck in synchronous code holds its
/// discovery worker until the process ends, so a restart is the only way to get the worker back.
pub(super) fn exit_for_restart(stuck: &StuckSession) {
    tracing::error!(
        session_id = %stuck.session_id,
        phase = stuck.phase.name(),
        stuck_secs = stuck.stuck_for.as_secs(),
        "Discovery session stopped responding and ignored its abort; exiting so the daemon restarts"
    );
    std::process::exit(STUCK_EXIT_CODE);
}

impl DaemonDiscoverySessionManager {
    /// Watch the session until it leaves the slot, and end it when [`expiry_due`] says so. Runs
    /// on the control runtime, outside the session's task, so a wedge inside the task cannot stop
    /// it.
    pub(super) fn watch(self: &Arc<Self>, session_id: Uuid, cap: Duration) {
        let manager = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(WATCH_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                let Some(manager) = manager.upgrade() else {
                    return;
                };
                if !manager
                    .sweep(
                        session_id,
                        cap,
                        Instant::now(),
                        crate::server::shared::clock::now(),
                    )
                    .await
                {
                    return;
                }
            }
        });
    }

    /// One watchdog check of `session_id` at `now`. Returns whether it is still worth watching:
    /// false once the session has left the slot or this check finished it.
    ///
    /// Ending a session takes two checks. The first that finds an expiry cancels and aborts the
    /// task. A later one finishes the session once the task has ended, or, [`CANCEL_GRACE`] after
    /// the abort with the task still running, reports it stuck and restarts the daemon.
    pub(super) async fn sweep(
        &self,
        session_id: Uuid,
        cap: Duration,
        now: Instant,
        now_utc: DateTime<Utc>,
    ) -> bool {
        let Some(state) = self.slot.watch_state(session_id).await else {
            return false;
        };
        if let Some(stopped) = state.stopped {
            if state.finished {
                self.finish_stopped(session_id).await;
                return false;
            }
            if now.saturating_duration_since(stopped.at) < CANCEL_GRACE {
                return true;
            }
            let stop_requested = state
                .cancel_requested_at
                .map_or(stopped.at, |cancelled| cancelled.min(stopped.at));
            // A silent heartbeat means the task stopped responding at its last tick, before the
            // stop: count from there, not only the grace after it.
            let unresponsive_since = match stopped.expiry {
                Expiry::HeartbeatStopped { silent } => {
                    stop_requested.min(stopped.at.checked_sub(silent).unwrap_or(stopped.at))
                }
                _ => stop_requested,
            };
            self.restart_stuck(
                session_id,
                state.discovery_type,
                now.saturating_duration_since(unresponsive_since),
            )
            .await;
            return false;
        }

        let progress = self.session_progress(session_id).await;
        let since = |at: DateTime<Utc>| {
            now_utc
                .signed_duration_since(at)
                .to_std()
                .unwrap_or_default()
        };
        let watched = Watched {
            started_at: state.started_at,
            network_phase_started: progress.as_ref().and_then(|p| p.network_phase_started),
            cancel_requested_at: state.cancel_requested_at,
            quiet: progress.as_ref().map(|p| since(p.last_activity_at)),
            heartbeat_silent: progress
                .as_ref()
                .and_then(|p| p.last_heartbeat_at)
                .map(since),
        };
        let Some(expiry) = expiry_due(now, cap, &watched) else {
            return true;
        };
        let phase = progress.as_ref().map_or(ScanPhase::Setup, |p| p.phase);
        let in_flight = progress.map(|p| p.in_flight).unwrap_or_default();
        log_expiry(
            session_id,
            expiry,
            state.started_at.elapsed(),
            phase,
            &in_flight,
        );
        let stopped = Stopped {
            at: now,
            expiry,
            in_flight,
        };
        if self.slot.stop(session_id, stopped).await {
            self.finish_stopped(session_id).await;
            return false;
        }
        true
    }

    /// What the running session, if it is `session_id`, says about how it is advancing.
    async fn session_progress(&self, session_id: Uuid) -> Option<SessionProgress> {
        let current = self.discovery_service.current_session.read().await;
        current
            .as_ref()
            .filter(|session| session.info.session_id == session_id)
            .map(|session| SessionProgress {
                network_phase_started: session.network_phase_started.get().copied(),
                last_activity_at: session.last_activity_at(),
                last_heartbeat_at: session.last_heartbeat_at(),
                phase: session.current_phase(),
                in_flight: session.in_flight_deep_scans(),
            })
    }

    /// Finish a session the watchdog stopped whose task has ended. Aborting the task skips
    /// everything it would have done to finish, including reporting the outcome (ServerPoll's only
    /// delivery path is the stored terminal payload), so the watchdog finishes the session itself.
    async fn finish_stopped(&self, session_id: Uuid) {
        let Some(session) = self.slot.take(session_id).await else {
            return;
        };
        let Some(stopped) = session.stopped else {
            return;
        };
        let elapsed = session.started_at.elapsed();

        let (result, token) = match stopped.expiry {
            // The cancelled token reports the session as cancelled, which it was.
            Expiry::CancelIgnored => (Err(anyhow!("Discovery cancelled")), session.token),
            Expiry::Cap { cap } => {
                let abort = DiscoveryAbort::Watchdog {
                    elapsed_secs: elapsed.as_secs(),
                    cap_secs: cap.as_secs(),
                };
                // A fresh token: a cancelled one would report the session as cancelled.
                (Err(abort.into()), CancellationToken::new())
            }
            Expiry::StoppedAdvancing { quiet } => {
                let abort = DiscoveryAbort::StoppedAdvancing {
                    quiet_secs: quiet.as_secs(),
                    in_flight: stopped.in_flight,
                };
                (Err(abort.into()), CancellationToken::new())
            }
            Expiry::HeartbeatStopped { silent } => {
                let abort = DiscoveryAbort::HeartbeatStopped {
                    silent_secs: silent.as_secs(),
                };
                (Err(abort.into()), CancellationToken::new())
            }
        };

        let ops = DiscoveryOps::new(&self.discovery_service, session.discovery_type);
        if let Err(e) = ops.finish_session(result, token).await {
            tracing::warn!(
                session_id = %session_id,
                error = %e,
                "Could not report the stopped session; it may have finished as it was stopped"
            );
        }
    }

    /// Report a session whose task survived its abort as failed, then hand it to
    /// `on_stuck`, which exits the daemon. The session stays in the slot, so nothing new
    /// starts on the wedged runtime before the exit.
    async fn restart_stuck(
        &self,
        session_id: Uuid,
        discovery_type: DiscoveryType,
        stuck_for: Duration,
    ) {
        let mut phase = ScanPhase::Setup;
        // Bounded: the stuck task may hold a lock the report needs, and the exit must happen.
        let reported = tokio::time::timeout(STUCK_REPORT_TIMEOUT, async {
            let session = self.discovery_service.get_session().await.ok();
            if let Some(session) = &session {
                phase = session.current_phase();
                session.push_warning(DiscoveryWarning::SessionStuckDaemonRestarted {
                    phase: phase.name().to_string(),
                    stuck_secs: stuck_for.as_secs(),
                });
            }
            let abort = DiscoveryAbort::Stuck {
                phase: phase.name(),
                stuck_secs: stuck_for.as_secs(),
            };
            DiscoveryOps::new(&self.discovery_service, discovery_type)
                .finish_session_before_restart(Err(abort.into()), CancellationToken::new())
                .await
        })
        .await;
        match reported {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::error!(
                session_id = %session_id,
                error = %e,
                "Could not report the stuck session"
            ),
            Err(_) => tracing::error!(
                session_id = %session_id,
                "Reporting the stuck session timed out"
            ),
        }

        (self.on_stuck)(&StuckSession {
            session_id,
            phase,
            stuck_for,
        });
    }
}

fn log_expiry(
    session_id: Uuid,
    expiry: Expiry,
    elapsed: Duration,
    phase: ScanPhase,
    in_flight: &[IpAddr],
) {
    match expiry {
        Expiry::HeartbeatStopped { silent } => tracing::warn!(
            session_id = %session_id,
            phase = phase.name(),
            silent_secs = silent.as_secs(),
            limit_secs = HEARTBEAT_LIMIT.as_secs(),
            "Discovery session {session_id} sent no heartbeat for {}s during {}; its task stopped \
             yielding, so it was stopped",
            silent.as_secs(),
            phase.name()
        ),
        Expiry::CancelIgnored => tracing::warn!(
            session_id = %session_id,
            grace_secs = CANCEL_GRACE.as_secs(),
            "Discovery session did not stop after its cancellation and was aborted"
        ),
        Expiry::Cap { cap } => tracing::error!(
            session_id = %session_id,
            running_for_secs = elapsed.as_secs(),
            cap_secs = cap.as_secs(),
            "Discovery session outlived its maximum duration and was stopped"
        ),
        Expiry::StoppedAdvancing { quiet } => tracing::error!(
            session_id = %session_id,
            quiet_secs = quiet.as_secs(),
            in_flight = ?in_flight,
            "Discovery session stopped advancing and was stopped"
        ),
    }
}

/// What the running session says about how it is advancing.
struct SessionProgress {
    network_phase_started: Option<Instant>,
    last_activity_at: DateTime<Utc>,
    /// `None` while the session's heartbeat loop is not running.
    last_heartbeat_at: Option<DateTime<Utc>>,
    phase: ScanPhase,
    in_flight: Vec<IpAddr>,
}

/// What the watchdog knows about a session at one check.
struct Watched {
    started_at: Instant,
    network_phase_started: Option<Instant>,
    cancel_requested_at: Option<Instant>,
    /// How long since the session last advanced. `None` before the session exists on the daemon
    /// or after it has finished there.
    quiet: Option<Duration>,
    /// How long since the session's heartbeat loop last ticked. `None` while the loop is not
    /// running.
    heartbeat_silent: Option<Duration>,
}

/// Why the watchdog ends a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Expiry {
    /// It was cancelled and kept running past [`CANCEL_GRACE`].
    CancelIgnored,
    /// It outlived its maximum duration.
    Cap { cap: Duration },
    /// It went [`SESSION_ACTIVITY_LIMIT`] without advancing.
    StoppedAdvancing { quiet: Duration },
    /// Its heartbeat loop went [`HEARTBEAT_LIMIT`] without ticking while running. The loop shares
    /// the session's task, so the task stopped yielding, and the server reaps a session silent for
    /// 5 minutes long before [`SESSION_ACTIVITY_LIMIT`].
    HeartbeatStopped { silent: Duration },
}

/// Whether the watchdog ends the session at `now`, and why. A cancellation the session ignored
/// comes first, because the user asked for it to end.
///
/// The network phase's own time limit counts from its start, not the session's, so a long first
/// phase would otherwise put a scan that ends at its limit past the cap. A session stuck before
/// the network phase keeps the install clock.
fn expiry_due(now: Instant, cap: Duration, watched: &Watched) -> Option<Expiry> {
    if watched
        .cancel_requested_at
        .is_some_and(|at| now.saturating_duration_since(at) >= CANCEL_GRACE)
    {
        return Some(Expiry::CancelIgnored);
    }
    let cap_deadline = match watched.network_phase_started {
        Some(started) => (watched.started_at + cap).max(started + cap),
        None => watched.started_at + cap,
    };
    if now >= cap_deadline {
        return Some(Expiry::Cap { cap });
    }
    if let Some(silent) = watched.heartbeat_silent
        && silent >= HEARTBEAT_LIMIT
    {
        return Some(Expiry::HeartbeatStopped { silent });
    }
    match watched.quiet {
        Some(quiet) if quiet >= SESSION_ACTIVITY_LIMIT => Some(Expiry::StoppedAdvancing { quiet }),
        _ => None,
    }
}

/// How long a session may run before the watchdog stops it.
pub(super) fn watchdog_cap(discovery_type: &DiscoveryType) -> Duration {
    let max_secs = scan_settings_of(discovery_type)
        .and_then(|settings| settings.max_discovery_duration)
        .unwrap_or_else(defaults::max_discovery_duration);
    Duration::from_secs(u64::from(max_secs)) + WATCHDOG_MARGIN
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::manager::CancelTarget;
    use crate::daemon::discovery::service::base::DaemonDiscoveryService;
    use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
    use crate::daemon::discovery::types::warnings::DiscoveryWarningCode;
    use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::task::JoinHandle;

    /// A work future that never looks at its token: what a wedged await looks like to the slot.
    /// An abort ends it, as it does any task that yields.
    fn ignores_its_token(_token: CancellationToken) -> JoinHandle<()> {
        tokio::spawn(std::future::pending::<()>())
    }

    /// Records each stuck session the watchdog hands over, instead of exiting.
    fn recording_hook() -> (StuckExit, Arc<Mutex<Vec<StuckSession>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let recorded = calls.clone();
        let hook: StuckExit = Arc::new(move |stuck: &StuckSession| {
            recorded.lock().unwrap().push(*stuck);
        });
        (hook, calls)
    }

    /// A manager whose slot runs `session_id` as a future that ignores cancellation, with the
    /// session live on the daemon.
    async fn wedged_manager(
        session_id: Uuid,
    ) -> (
        Arc<DaemonDiscoverySessionManager>,
        Arc<Mutex<Vec<StuckSession>>>,
    ) {
        let service = DaemonDiscoveryService::running_for_test(session_id).await;
        let (hook, calls) = recording_hook();
        let mut manager =
            DaemonDiscoverySessionManager::new(service, tokio::runtime::Handle::current());
        manager.on_stuck = hook;
        let manager = Arc::new(manager);
        manager
            .slot
            .install(session_id, DiscoveryType::default(), ignores_its_token)
            .await
            .ok()
            .unwrap();
        (manager, calls)
    }

    async fn terminal(manager: &DaemonDiscoverySessionManager) -> Option<DiscoveryUpdatePayload> {
        manager
            .discovery_service
            .terminal_payload
            .read()
            .await
            .clone()
    }

    /// Sweep at `now` until the watchdog lets the session go, letting the aborted task end
    /// between sweeps.
    async fn sweep_until_released(
        manager: &DaemonDiscoverySessionManager,
        session_id: Uuid,
        now: Instant,
    ) {
        let cap = watchdog_cap(&DiscoveryType::default());
        while manager
            .sweep(session_id, cap, now, crate::server::shared::clock::now())
            .await
        {
            tokio::task::yield_now().await;
        }
    }

    /// The heartbeat proves the task is alive, not that the scan moves, so a scan wedged on one
    /// host used to run until the 6-hour cap. It ends once it has gone the activity limit without
    /// advancing, and says which hosts it was still deep-scanning.
    #[tokio::test]
    async fn a_session_that_stops_advancing_is_ended_naming_the_hosts_it_was_on() {
        let session_id = Uuid::new_v4();
        let (manager, stuck) = wedged_manager(session_id).await;
        let session = manager.discovery_service.get_session().await.unwrap();
        let _in_flight = session.track_deep_scan(IpAddr::from([10, 0, 0, 7]));
        let quiet_since = crate::server::shared::clock::now() - chrono::Duration::minutes(21);
        session
            .last_activity_ms
            .store(quiet_since.timestamp_millis(), Ordering::Relaxed);

        sweep_until_released(&manager, session_id, Instant::now()).await;

        assert!(manager.slot.running().await.is_none());
        assert!(stuck.lock().unwrap().is_empty());
        let terminal = terminal(&manager).await.expect("the stop was reported");
        assert_eq!(terminal.phase, DiscoveryPhase::Failed);
        assert_eq!(
            terminal.reason,
            Some(DiscoveryTerminalReason::SessionStoppedAdvancing)
        );
        assert!(terminal.error.unwrap_or_default().contains("10.0.0.7"));
    }

    /// Cancel only signals the token, so a session stuck in an await that ignores it kept running
    /// and kept the server's queue blocked. Past the grace period the watchdog aborts it, and once
    /// the task has ended reports it cancelled. The daemon keeps running.
    #[tokio::test]
    async fn a_cancelled_session_that_ends_on_abort_is_finished_as_cancelled() {
        let session_id = Uuid::new_v4();
        let (manager, stuck) = wedged_manager(session_id).await;
        let cap = watchdog_cap(&DiscoveryType::default());
        assert!(manager.cancel(CancelTarget::Session(session_id)).await);

        assert!(
            manager
                .sweep(
                    session_id,
                    cap,
                    Instant::now(),
                    crate::server::shared::clock::now()
                )
                .await
        );
        assert!(manager.slot.running().await.is_some());

        let past_grace = Instant::now() + CANCEL_GRACE + Duration::from_secs(1);
        sweep_until_released(&manager, session_id, past_grace).await;

        assert!(manager.slot.running().await.is_none());
        assert!(stuck.lock().unwrap().is_empty());
        let terminal = terminal(&manager).await.expect("the cancel was reported");
        assert_eq!(terminal.phase, DiscoveryPhase::Cancelled);
    }

    /// What the stuck-session hook saw when the watchdog called it.
    struct AtExit {
        stuck: StuckSession,
        terminal: Option<DiscoveryUpdatePayload>,
        saved: Option<DiscoveryUpdatePayload>,
    }

    /// A session spinning in synchronous code holds its discovery worker and ignores both its
    /// cancel and its abort. The API, polling and watchdog run on the control runtime, so they
    /// keep going. A second grace after the abort, the watchdog reports the scan failed with the
    /// phase it stopped in, saves that result for the restarted daemon, and exits.
    #[test]
    fn a_session_spinning_on_the_scan_runtime_is_reported_and_the_daemon_restarts() {
        let control = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let scan = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let spinning = Arc::new(AtomicBool::new(true));
        let session_id = Uuid::new_v4();

        let at_exit = control.block_on(async {
            let service = DaemonDiscoveryService::running_for_test(session_id).await;
            let config_dir = service.config_store.dir().to_path_buf();
            let session = service.get_session().await.unwrap();
            session.push_warning(DiscoveryWarning::IcmpSweepUnavailable);
            session.set_phase(ScanPhase::IcmpSweep);

            let at_exit = Arc::new(Mutex::new(None));
            let mut manager =
                DaemonDiscoverySessionManager::new(service.clone(), scan.handle().clone());
            manager.on_stuck = {
                let at_exit = at_exit.clone();
                let service = service.clone();
                let config_dir = config_dir.clone();
                Arc::new(move |stuck: &StuckSession| {
                    let saved = std::fs::read(config_dir.join("pending_terminal.json"))
                        .ok()
                        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                    let terminal = service
                        .terminal_payload
                        .try_read()
                        .ok()
                        .and_then(|payload| payload.clone());
                    *at_exit.lock().unwrap() = Some(AtExit {
                        stuck: *stuck,
                        terminal,
                        saved,
                    });
                })
            };
            let manager = Arc::new(manager);

            let spin = spinning.clone();
            manager
                .slot
                .install(session_id, DiscoveryType::default(), |_token| {
                    manager.scan_runtime.spawn(async move {
                        while spin.load(Ordering::Relaxed) {
                            std::hint::spin_loop();
                        }
                    })
                })
                .await
                .ok()
                .unwrap();

            let answered =
                tokio::time::timeout(Duration::from_secs(1), tokio::spawn(async { 7 })).await;
            assert!(
                matches!(answered, Ok(Ok(7))),
                "the control runtime stopped answering"
            );

            assert!(manager.cancel(CancelTarget::Session(session_id)).await);
            let cap = watchdog_cap(&DiscoveryType::default());
            let now_utc = crate::server::shared::clock::now();
            let aborted_at = Instant::now() + CANCEL_GRACE + Duration::from_secs(1);
            assert!(manager.sweep(session_id, cap, aborted_at, now_utc).await);
            assert!(at_exit.lock().unwrap().is_none());
            assert!(manager.slot.running().await.is_some());

            let past_second_grace = aborted_at + CANCEL_GRACE + Duration::from_secs(1);
            assert!(
                !manager
                    .sweep(session_id, cap, past_second_grace, now_utc)
                    .await
            );

            let _ = std::fs::remove_dir_all(&config_dir);
            at_exit.lock().unwrap().take()
        });

        spinning.store(false, Ordering::Relaxed);
        scan.shutdown_background();

        let at_exit = at_exit.expect("the watchdog did not hand the stuck session over");
        assert_eq!(at_exit.stuck.session_id, session_id);
        assert_eq!(at_exit.stuck.phase, ScanPhase::IcmpSweep);
        for payload in [at_exit.terminal, at_exit.saved] {
            let payload = payload.expect("the failed result was not kept");
            assert_eq!(payload.phase, DiscoveryPhase::Failed);
            let codes: Vec<DiscoveryWarningCode> =
                payload.warnings.iter().map(|w| w.code()).collect();
            assert!(codes.contains(&DiscoveryWarningCode::IcmpSweepUnavailable));
            assert!(payload.warnings.iter().any(|w| matches!(
                w,
                DiscoveryWarning::SessionStuckDaemonRestarted { phase, .. } if phase == "icmp_sweep"
            )));
        }
    }

    /// A session stuck in synchronous code stops its own heartbeat, and the server reaps it after
    /// 5 minutes of silence, long before the activity limit. The watchdog ends it once its running
    /// heartbeat loop has gone the heartbeat limit without ticking, and when the task survives the
    /// abort, reports the phase it stopped in and restarts the daemon.
    #[tokio::test]
    async fn a_session_whose_heartbeat_stopped_is_restarted_naming_its_phase() {
        let session_id = Uuid::new_v4();
        let service = DaemonDiscoveryService::running_for_test(session_id).await;
        let config_dir = service.config_store.dir().to_path_buf();
        let session = service.get_session().await.unwrap();
        session.set_phase(ScanPhase::IcmpSweep);
        let _heartbeat = session.start_heartbeat();
        let silent_since = crate::server::shared::clock::now()
            - chrono::Duration::from_std(HEARTBEAT_LIMIT + Duration::from_secs(1)).unwrap();
        session
            .last_heartbeat_ms
            .store(silent_since.timestamp_millis(), Ordering::Relaxed);

        let (hook, stuck) = recording_hook();
        let mut manager =
            DaemonDiscoverySessionManager::new(service, tokio::runtime::Handle::current());
        manager.on_stuck = hook;
        let manager = Arc::new(manager);
        // A blocking task, which an abort cannot end: what a task spinning in synchronous code
        // looks like to the slot.
        let spinning = Arc::new(AtomicBool::new(true));
        let spin = spinning.clone();
        manager
            .slot
            .install(session_id, DiscoveryType::default(), |_token| {
                tokio::task::spawn_blocking(move || {
                    while spin.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                })
            })
            .await
            .ok()
            .unwrap();

        let cap = watchdog_cap(&DiscoveryType::default());
        let now_utc = crate::server::shared::clock::now();
        let stopped_at = Instant::now();
        assert!(manager.sweep(session_id, cap, stopped_at, now_utc).await);
        assert!(stuck.lock().unwrap().is_empty());
        let past_grace = stopped_at + CANCEL_GRACE + Duration::from_secs(1);
        assert!(!manager.sweep(session_id, cap, past_grace, now_utc).await);

        let terminal = terminal(&manager).await;
        spinning.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&config_dir);

        let stuck = stuck.lock().unwrap();
        assert_eq!(stuck.len(), 1);
        assert_eq!(stuck[0].phase, ScanPhase::IcmpSweep);
        // Counted from the last heartbeat, not only the grace after the stop.
        assert!(stuck[0].stuck_for >= HEARTBEAT_LIMIT + CANCEL_GRACE);
        let terminal = terminal.expect("the failed result was not kept");
        assert_eq!(terminal.phase, DiscoveryPhase::Failed);
        assert!(terminal.warnings.iter().any(|w| matches!(
            w,
            DiscoveryWarning::SessionStuckDaemonRestarted { phase, stuck_secs }
                if phase == "icmp_sweep" && *stuck_secs >= HEARTBEAT_LIMIT.as_secs()
        )));
    }

    /// The heartbeat limit is far below the activity limit, and a healthy scan goes up to 15
    /// minutes without advancing. A live heartbeat keeps that quiet stretch running.
    #[tokio::test]
    async fn a_quiet_session_with_a_live_heartbeat_keeps_running() {
        let session_id = Uuid::new_v4();
        let (manager, stuck) = wedged_manager(session_id).await;
        let session = manager.discovery_service.get_session().await.unwrap();
        let _heartbeat = session.start_heartbeat();
        let quiet_since = crate::server::shared::clock::now() - chrono::Duration::minutes(10);
        session
            .last_activity_ms
            .store(quiet_since.timestamp_millis(), Ordering::Relaxed);

        let cap = watchdog_cap(&DiscoveryType::default());
        let now_utc = crate::server::shared::clock::now();
        assert!(
            manager
                .sweep(session_id, cap, Instant::now(), now_utc)
                .await
        );
        assert!(manager.slot.running().await.is_some());
        assert!(stuck.lock().unwrap().is_empty());
        assert!(terminal(&manager).await.is_none());
    }

    /// Before the heartbeat loop starts and after it ends, its last tick is old by design: the
    /// session is starting or finishing, not stuck.
    #[tokio::test]
    async fn an_old_heartbeat_does_not_end_a_session_whose_loop_is_not_running() {
        let session_id = Uuid::new_v4();
        let (manager, stuck) = wedged_manager(session_id).await;
        let session = manager.discovery_service.get_session().await.unwrap();
        drop(session.start_heartbeat());
        let silent_since = crate::server::shared::clock::now() - chrono::Duration::minutes(10);
        session
            .last_heartbeat_ms
            .store(silent_since.timestamp_millis(), Ordering::Relaxed);

        let cap = watchdog_cap(&DiscoveryType::default());
        let now_utc = crate::server::shared::clock::now();
        assert!(
            manager
                .sweep(session_id, cap, Instant::now(), now_utc)
                .await
        );
        assert!(manager.slot.running().await.is_some());
        assert!(stuck.lock().unwrap().is_empty());
        assert!(terminal(&manager).await.is_none());
    }

    #[test]
    fn a_quiet_stretch_is_allowed_up_to_the_activity_limit() {
        let now = Instant::now();
        let watched = |quiet| Watched {
            started_at: now,
            network_phase_started: None,
            cancel_requested_at: None,
            quiet: Some(quiet),
            heartbeat_silent: None,
        };
        let cap = Duration::from_secs(6 * 3600);
        // One SNMP execute, the longest a healthy scan goes without advancing.
        assert_eq!(
            expiry_due(now, cap, &watched(Duration::from_secs(900))),
            None
        );
        assert_eq!(
            expiry_due(now, cap, &watched(SESSION_ACTIVITY_LIMIT)),
            Some(Expiry::StoppedAdvancing {
                quiet: SESSION_ACTIVITY_LIMIT
            })
        );
    }
}

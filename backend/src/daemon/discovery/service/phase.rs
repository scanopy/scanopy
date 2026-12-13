//! The step a running session is on, so a session the watchdog gives up on can say where it
//! stopped responding, and how often the session's heartbeat runs.

use std::time::Duration;

use super::ops::DiscoveryOps;

/// How often a running session resends its progress when nothing else has reported.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);

/// How long a session's heartbeat loop may go without ticking before the watchdog ends the
/// session. It follows the interval, and both stay well under the server's rule that reaps a
/// session it hears nothing from for 5 minutes, so the watchdog acts first.
pub const HEARTBEAT_LIMIT: Duration = Duration::from_secs(HEARTBEAT_INTERVAL.as_secs() * 4);

/// A step of a discovery session, in the order a scan runs them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, strum::IntoStaticStr, strum::FromRepr, strum::EnumIter,
)]
#[strum(serialize_all = "snake_case")]
#[repr(u8)]
pub enum ScanPhase {
    /// Starting the session and creating the daemon's own subnets.
    Setup,
    /// Recording the daemon's own host and its interfaces.
    SelfReport,
    /// Running integrations against the daemon's own host, such as Docker.
    LocalhostIntegrations,
    /// Resolving which subnets and addresses the network scan covers.
    Network,
    /// Browsing mDNS / DNS-SD.
    Mdns,
    /// Starting the ping sweep.
    IcmpSweep,
    /// Starting the ARP sweep.
    ArpSweep,
    /// Deep-scanning the hosts the sweeps found.
    DeepScan,
}

impl ScanPhase {
    pub fn name(self) -> &'static str {
        self.into()
    }

    pub(super) fn from_stored(value: u8) -> Self {
        Self::from_repr(value).unwrap_or(Self::Setup)
    }
}

impl DiscoveryOps {
    /// Record that the session has reached `phase`.
    pub async fn enter_phase(&self, phase: ScanPhase) {
        if let Ok(session) = self.get_session().await {
            session.set_phase(phase);
        }
        #[cfg(debug_assertions)]
        stall_if_requested(self.config_store.dir(), phase);
    }
}

/// The file that makes a debug daemon stall at a phase. Written by `make daemon DO=stall`.
#[cfg(debug_assertions)]
const STALL_FILE: &str = "debug-stall-phase";

/// Warn at session start when `<config_dir>/debug-stall-phase` exists: which phase the scan will
/// stall at, or, when the file names no phase [`DiscoveryOps::enter_phase`] can reach, the names
/// it accepts. Leaves the file for the stall to consume. Debug builds only.
#[cfg(debug_assertions)]
pub(super) fn warn_if_stall_armed(config_dir: &std::path::Path) {
    use strum::IntoEnumIterator;

    let Ok(requested) = std::fs::read_to_string(config_dir.join(STALL_FILE)) else {
        return;
    };
    let requested = requested.trim();
    // Setup is where the session starts, never a phase it enters.
    let reachable: Vec<&str> = ScanPhase::iter()
        .filter(|phase| *phase != ScanPhase::Setup)
        .map(ScanPhase::name)
        .collect();
    if reachable.contains(&requested) {
        tracing::warn!("Debug stall armed: this scan will stall at {requested}");
    } else {
        tracing::warn!(
            "Debug stall file ({STALL_FILE}) names {requested:?}, which is not a phase; this scan \
             will not stall. Valid phases: {}",
            reachable.join(", ")
        );
    }
}

/// Stall this thread forever when `<config_dir>/debug-stall-phase` names `phase`, the way a
/// synchronous loop that never yields does. Deletes the file first, so the restarted daemon's next
/// scan runs normally. Debug builds only: it reproduces a wedged session for testing the
/// watchdog's restart.
#[cfg(debug_assertions)]
fn stall_if_requested(config_dir: &std::path::Path, phase: ScanPhase) {
    let path = config_dir.join(STALL_FILE);
    let Ok(requested) = std::fs::read_to_string(&path) else {
        return;
    };
    if requested.trim() != phase.name() {
        return;
    }
    if let Err(e) = std::fs::remove_file(&path) {
        tracing::warn!(path = %path.display(), error = %e, "Could not remove the stall file; not stalling");
        return;
    }
    tracing::warn!(
        phase = phase.name(),
        "Stalling the scan on request ({STALL_FILE})"
    );
    loop {
        std::hint::spin_loop();
    }
}

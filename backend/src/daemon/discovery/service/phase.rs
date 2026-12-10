//! The step a running session is on, so a session the watchdog gives up on can say where it
//! stopped responding.

use super::ops::DiscoveryOps;

/// A step of a discovery session, in the order a scan runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::IntoStaticStr, strum::FromRepr)]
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

/// The file that makes a debug daemon stall at a phase. Written by `make daemon-stall`.
#[cfg(debug_assertions)]
const STALL_FILE: &str = "debug-stall-phase";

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

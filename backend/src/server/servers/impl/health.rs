//! A server's status, derived from its row and the organization's other servers.

use chrono::{DateTime, Utc};
use semver::Version;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::base::Server;
use super::slots::{InstanceLimits, is_refused};

/// The newest release: the one Scanopy Cloud runs, which an Outdated server is behind, and which an
/// air-gapped download and upgrade fetch.
pub fn current_release() -> Version {
    Version::parse(crate::server::openapi::SERVER_VERSION).expect("the crate version is semver")
}
use crate::installer::report::InstallOutcome;
use crate::server::issues::types::{
    IssueAction, IssueFix, IssueOverrides, IssuePriority, docs as fix_docs,
};
use crate::server::license::types::LicenseKeyType;
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

/// A server's status, the most severe that applies, in that order. The Servers table sorts and
/// filters on it, and every status but `Healthy` and `Confirmed` raises a `ServerHealth` Issue.
#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    ToSchema,
    PartialEq,
    Eq,
    Hash,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ServerHealth {
    /// The install reported a failed stage and the server hasn't checked in.
    InstallFailed,
    /// Past its class's instance limit: refused an entitlement, so it is read-only.
    OverLimit,
    /// Silent for the license silence threshold.
    NotCheckingIn,
    /// Offline key: nobody has confirmed the server is running.
    Unconfirmed,
    /// The install reported progress, and the server hasn't checked in yet.
    Installing,
    /// Created by the setup form, with no install report or check-in yet.
    AwaitingConnection,
    /// Runs a release older than the latest.
    Outdated,
    /// Offline key, confirmed running.
    Confirmed,
    /// Checking in, holding a slot, on the latest release.
    Healthy,
}

impl ServerHealth {
    /// The status `server` is in at `now`, among the organization's `servers`. `latest` is the
    /// newest release, when known.
    pub fn of(
        server: &Server,
        servers: &[Server],
        limits: InstanceLimits,
        latest: Option<&Version>,
        now: DateTime<Utc>,
    ) -> Self {
        let outdated = || {
            let reported = server
                .base
                .server_version
                .as_deref()
                .and_then(|v| Version::parse(v).ok());
            matches!((reported, latest), (Some(reported), Some(latest)) if reported < *latest)
        };

        if server.base.key_type == LicenseKeyType::Offline {
            return if !server.base.confirmed_running {
                Self::Unconfirmed
            } else if outdated() {
                Self::Outdated
            } else {
                Self::Confirmed
            };
        }

        if !server.has_checked_in() {
            return match server.base.install_report.as_ref().map(|r| &r.outcome) {
                Some(InstallOutcome::Failed(_)) => Self::InstallFailed,
                Some(InstallOutcome::Running | InstallOutcome::Reached) => Self::Installing,
                None => Self::AwaitingConnection,
            };
        }

        if !server.is_active_at(now) {
            Self::NotCheckingIn
        } else if is_refused(servers, server, limits, now) {
            Self::OverLimit
        } else if outdated() {
            Self::Outdated
        } else {
            Self::Healthy
        }
    }

    /// Whether the status needs someone to act, and so raises an Issue.
    pub fn needs_action(self) -> bool {
        !matches!(self, Self::Healthy | Self::Confirmed)
    }

    /// The server has never run: its install hasn't reported, is under way or failed, or nobody
    /// has confirmed an offline-key server running. No wildcard: the InstallServer step owns these
    /// states for the org's first server.
    pub fn is_before_first_run(self) -> bool {
        match self {
            Self::InstallFailed
            | Self::Unconfirmed
            | Self::Installing
            | Self::AwaitingConnection => true,
            Self::OverLimit
            | Self::NotCheckingIn
            | Self::Outdated
            | Self::Confirmed
            | Self::Healthy => false,
        }
    }

    /// The server the InstallServer step names, from the org's servers as `(id, created_at,
    /// status)`: the oldest that has never run, while none has. `None` once any server has run, or
    /// once the step is done (`step_done`: recorded, or the org's key has checked in), whose row no
    /// longer shows a server. The step shows that server's state, so it raises no ServerHealth
    /// Issue.
    pub fn pending_first_server(
        step_done: bool,
        servers: impl IntoIterator<Item = (Uuid, DateTime<Utc>, ServerHealth)>,
    ) -> Option<Uuid> {
        if step_done {
            return None;
        }
        let mut oldest: Option<(Uuid, DateTime<Utc>)> = None;
        for (id, created_at, health) in servers {
            if !health.is_before_first_run() {
                return None;
            }
            if oldest.is_none_or(|(_, at)| created_at < at) {
                oldest = Some((id, created_at));
            }
        }
        oldest.map(|(id, _)| id)
    }
}

/// A server's status names, ranks and fixes the ServerHealth Issue it raises. Healthy and Confirmed
/// raise none.
impl IssueOverrides for ServerHealth {
    fn issue_sentence(&self) -> Option<&'static str> {
        self.issue_name().map(|_| self.description())
    }

    fn issue_priority(&self) -> Option<IssuePriority> {
        Some(match self {
            Self::InstallFailed => IssuePriority::Critical,
            // The servers holding the slots keep working; only the one past the limit locks.
            Self::OverLimit => IssuePriority::Degraded,
            // A silent server runs on its last entitlement until that runs out.
            Self::NotCheckingIn => IssuePriority::Deadline,
            Self::Unconfirmed | Self::Installing | Self::AwaitingConnection => {
                IssuePriority::Degraded
            }
            // An older release lacks the security fixes in the newer ones.
            Self::Outdated => IssuePriority::Security,
            Self::Confirmed | Self::Healthy => return None,
        })
    }

    fn issue_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::InstallFailed => "Server install failed",
            Self::OverLimit => "Server past the license's server limit",
            Self::NotCheckingIn => "Reconnect the server before it turns read-only",
            Self::Unconfirmed => "Confirm the server is running",
            Self::Installing => "Server install hasn't finished",
            Self::AwaitingConnection => "Server hasn't been installed yet",
            Self::Outdated => "Server upgrade available",
            Self::Confirmed | Self::Healthy => return None,
        })
    }

    fn issue_fix(&self) -> Option<IssueFix> {
        use IssueAction as A;
        Some(match self {
            Self::InstallFailed
            | Self::Installing
            | Self::AwaitingConnection
            | Self::Unconfirmed => IssueFix::new(A::OpenServer),
            Self::OverLimit => IssueFix::new(A::ManageLicenseServers),
            Self::NotCheckingIn => IssueFix::new(A::TroubleshootLicenseCheckIn),
            Self::Outdated => IssueFix::with_docs(A::UpgradeServer, fix_docs::UPGRADE_SERVER),
            Self::Confirmed | Self::Healthy => return None,
        })
    }
}

impl HasId for ServerHealth {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for ServerHealth {
    fn color(&self) -> Color {
        match self {
            Self::InstallFailed | Self::OverLimit | Self::NotCheckingIn => Color::Red,
            Self::Unconfirmed | Self::Outdated => Color::Yellow,
            Self::Installing | Self::AwaitingConnection => Color::Blue,
            Self::Confirmed | Self::Healthy => Color::Green,
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::InstallFailed => Icon::CircleX,
            Self::OverLimit => Icon::Ban,
            Self::NotCheckingIn => Icon::Unplug,
            Self::Unconfirmed => Icon::CircleHelp,
            Self::Installing => Icon::LoaderCircle,
            Self::AwaitingConnection => Icon::Hourglass,
            Self::Outdated => Icon::CircleArrowUp,
            Self::Confirmed | Self::Healthy => Icon::CircleCheck,
        }
    }
}

impl TypeMetadataProvider for ServerHealth {
    fn name(&self) -> &'static str {
        match self {
            Self::InstallFailed => "Install failed",
            Self::OverLimit => "Over limit",
            Self::NotCheckingIn => "Not checking in",
            Self::Unconfirmed => "Unconfirmed",
            Self::Installing => "Installing",
            Self::AwaitingConnection => "Awaiting install",
            Self::Outdated => "Outdated",
            Self::Confirmed => "Confirmed",
            Self::Healthy => "Healthy",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::InstallFailed => {
                "The server's install stopped at a failed step. Open the server for the step and its fix."
            }
            Self::OverLimit => {
                "The license key covers fewer servers of this class, so this one is read-only. Delete a retired server or change the plan."
            }
            Self::NotCheckingIn => {
                "The server hasn't checked in for 7 days. It keeps running on its last license until that runs out, then turns read-only."
            }
            Self::Unconfirmed => {
                "The server uses an air-gapped key, so it never checks in. Mark it as running once it is installed."
            }
            Self::Installing => {
                "The server's install is in progress and the server hasn't checked in yet."
            }
            Self::AwaitingConnection => {
                "The server was set up but its install hasn't reported yet."
            }
            Self::Outdated => "A newer Scanopy release is available.",
            Self::Confirmed => "The air-gapped server is marked as running.",
            Self::Healthy => "The server checks in and holds a slot on the license key.",
        }
    }

    /// The [`IssueOverrides`] of the Issue this status raises. Empty for Healthy and Confirmed.
    fn metadata(&self) -> serde_json::Value {
        serde_json::Value::Object(self.issue_metadata())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installer::report::{InstallFailure, InstallReport, InstallStage};
    use crate::server::servers::r#impl::base::ServerBase;
    use uuid::Uuid;

    const LIMITS: InstanceLimits = InstanceLimits {
        production: Some(1),
        non_production: Some(1),
    };

    fn now() -> DateTime<Utc> {
        "2026-12-12T12:00:00Z".parse().unwrap()
    }

    fn checked_in(seen_days_ago: i64, version: &str) -> Server {
        let seen = now() - chrono::Duration::days(seen_days_ago);
        Server {
            id: Uuid::new_v4(),
            base: ServerBase {
                non_production: Some(false),
                server_version: Some(version.to_string()),
                first_seen_at: Some(seen),
                last_seen_at: Some(seen),
                active_since: Some(seen),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn installing(report: Option<InstallReport>) -> Server {
        Server {
            id: Uuid::new_v4(),
            base: ServerBase {
                non_production: Some(false),
                install_report: report,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn health(server: &Server, servers: &[Server]) -> ServerHealth {
        let latest = Version::new(0, 21, 0);
        ServerHealth::of(server, servers, LIMITS, Some(&latest), now())
    }

    /// Before its first check-in, a server's install report decides its status, and it never
    /// takes the slot a checked-in server holds.
    #[test]
    fn an_installing_server_reads_its_report_and_takes_no_slot() {
        let holder = checked_in(0, "0.21.0");
        let waiting = installing(None);
        let reached = installing(Some(InstallReport::reached(InstallStage::Database)));
        let failed = installing(Some(InstallReport::failed(InstallFailure::PortInUse)));
        let servers = [
            holder.clone(),
            waiting.clone(),
            reached.clone(),
            failed.clone(),
        ];

        assert_eq!(health(&waiting, &servers), ServerHealth::AwaitingConnection);
        assert_eq!(health(&reached, &servers), ServerHealth::Installing);
        assert_eq!(health(&failed, &servers), ServerHealth::InstallFailed);
        assert_eq!(health(&holder, &servers), ServerHealth::Healthy);
    }

    /// A checked-in server past its class's limit is over it, a silent one is not checking in,
    /// whatever its slot, and one behind the latest release is outdated.
    #[test]
    fn a_checked_in_server_ranks_silence_then_limit_then_version() {
        let first = checked_in(2, "0.21.0");
        let second = checked_in(1, "0.21.0");
        let silent = checked_in(30, "0.21.0");
        let old = Server {
            base: ServerBase {
                non_production: Some(true),
                ..checked_in(0, "0.20.5").base
            },
            ..checked_in(0, "0.20.5")
        };
        let servers = [first.clone(), second.clone(), silent.clone(), old.clone()];

        assert_eq!(health(&first, &servers), ServerHealth::Healthy);
        assert_eq!(health(&second, &servers), ServerHealth::OverLimit);
        assert_eq!(health(&silent, &servers), ServerHealth::NotCheckingIn);
        assert_eq!(health(&old, &servers), ServerHealth::Outdated);
    }

    /// An offline-key server is unconfirmed until someone marks it running, whatever its rows say.
    #[test]
    fn an_offline_server_needs_confirming() {
        let mut server = installing(None);
        server.base.key_type = LicenseKeyType::Offline;
        assert_eq!(health(&server, &[]), ServerHealth::Unconfirmed);
        assert!(ServerHealth::Unconfirmed.needs_action());

        server.base.confirmed_running = true;
        assert_eq!(health(&server, &[]), ServerHealth::Confirmed);
        assert!(!ServerHealth::Confirmed.needs_action());
    }
}

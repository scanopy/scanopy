use std::fmt::Display;

use chrono::{DateTime, Utc};
use clap::ValueEnum;
use semver::Version;
use serde::{Deserialize, Serialize};
use strum::{Display, VariantNames};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::server::credentials::r#impl::types::OsFamily;
use crate::server::shared::entities::{ChangeTriggersTopologyStaleness, EntityDiscriminants};
use crate::server::shared::events::{
    log::{EntityLog, EventLog, changes_log},
    types::{EventLogLevel, UpdateReason},
};
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

#[derive(
    Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Default, ToSchema, Validate,
)]
pub struct DaemonBase {
    /// The host this entity belongs to.
    pub host_id: Uuid,
    /// The site this entity belongs to.
    pub site_id: Uuid,
    /// Address the *server* dials for a ServerPoll daemon. Editable (a daemon can move);
    /// unused and not editable for DaemonPoll, which dials out instead.
    #[serde(default)]
    #[schema(required)]
    /// Base URL the server reaches this daemon on.
    #[schema(format = "uri", example = "https://daemon.example.com:60073")]
    pub url: String,
    /// Timestamp of last successful contact with daemon.
    /// NULL for provisioned ServerPoll daemons that haven't been contacted yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(read_only)]
    pub last_seen: Option<DateTime<Utc>>,
    /// How the daemon connects: it polls the server, or the server polls it.
    pub mode: DaemonMode,
    /// Human-facing name for this daemon.
    pub name: String,
    /// Tags assigned to this entity.
    #[serde(default)]
    #[schema(required)]
    pub tags: Vec<Uuid>,
    /// Daemon software version (semver format)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, pattern = r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$", example = "0.17.7")]
    pub version: Option<Version>,
    /// User responsible for maintaining this daemon
    pub user_id: Uuid,
    /// Foreign key to API key used for ServerPoll authentication.
    /// NULL for DaemonPoll daemons or those not yet linked to a key.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(read_only)]
    pub api_key_id: Option<Uuid>,
    /// Whether the daemon is unreachable (for ServerPoll circuit breaker).
    /// Set to true after repeated polling failures, reset via retry-connection endpoint.
    #[serde(default)]
    pub is_unreachable: bool,
    /// Whether the daemon is on standby due to inactivity (no discovery in 30 days).
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub standby: bool,
    /// Timestamp of the most recent standby → active transition. Set by
    /// `process_startup` when a restarted daemon is un-standby'd, and by
    /// the discovery auto-wake path. The nightly inactivity check skips
    /// daemons within the grace window (see `STANDBY_GRACE_PERIOD_DAYS`)
    /// to prevent the "restart → cleared → re-standby'd before discovery
    /// runs" race.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(read_only)]
    pub standby_cleared_at: Option<DateTime<Utc>>,
    /// The operating system the daemon runs on. Picked when the daemon is created, then checked
    /// against what the daemon reports on every handshake once it is new enough to report (see
    /// `version_status.supports_os_reporting`); a daemon on another OS is refused. Credentials
    /// set up for another OS's file paths cannot be used by it. `None` for a daemon created
    /// before this was recorded that has not yet reported.
    #[serde(default)]
    #[schema(required)]
    pub os: Option<DaemonOs>,
    /// The latest stage this daemon's install reported, and how it went. Written by the server from
    /// the installer's reports and from refusals of the daemon's first connection.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(read_only)]
    pub install_report: Option<crate::installer::report::InstallReport>,
}

/// What [`DaemonBase::accept_reported_os`] did with the OS a handshake reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportedOsOutcome {
    /// Nothing to record: the daemon reported no OS, or the one already recorded.
    Unchanged,
    /// No OS was recorded, so the reported one now is.
    Recorded,
    /// The recorded OS was a pick this daemon never confirmed, and it reports another. The
    /// reported one replaced `picked`.
    Adopted { picked: DaemonOs },
}

/// A daemon reported an OS other than the one it was created for, so its handshake is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaemonOsMismatch {
    pub expected: DaemonOs,
    pub actual: DaemonOs,
}

impl From<DaemonOsMismatch> for crate::server::shared::types::api::ApiError {
    fn from(m: DaemonOsMismatch) -> Self {
        Self::daemon_os_mismatch(m.expected.name(), m.actual.name())
    }
}

impl DaemonBase {
    /// Check the OS a handshake reported against the recorded one, recording it where there is
    /// nothing to check against.
    ///
    /// Reads `self.version` as the version stored *before* this handshake, so call it before the
    /// handshake's version is written. That version says whether the recorded OS has been checked
    /// before: a daemon that already reported it from an OS-reporting version is held to it, and a
    /// daemon reporting for the first time after an upgrade adopts what it reports, because the
    /// pick it was created with was never verified and refusing would lock a working daemon out.
    /// A daemon that has never connected adopts what it reports too: its OS was a pick in the setup
    /// wizard, which defaults to the browser's, and the Linux and macOS install commands are the same.
    pub fn accept_reported_os(
        &mut self,
        reported: Option<DaemonOs>,
    ) -> Result<ReportedOsOutcome, DaemonOsMismatch> {
        let Some(actual) = reported else {
            return Ok(ReportedOsOutcome::Unchanged);
        };
        let Some(expected) = self.os else {
            self.os = Some(actual);
            return Ok(ReportedOsOutcome::Recorded);
        };
        if expected == actual {
            return Ok(ReportedOsOutcome::Unchanged);
        }
        let verified_before = self.last_seen.is_some()
            && crate::server::daemons::r#impl::version::supports_os_reporting(
                self.version.as_ref(),
            );
        if verified_before {
            return Err(DaemonOsMismatch { expected, actual });
        }
        self.os = Some(actual);
        Ok(ReportedOsOutcome::Adopted { picked: expected })
    }
}

/// Deserialize a daemon-reported OS, reading a value this server does not know as `None`.
///
/// A newer daemon may report an OS added after this server was built. Failing on it would fail the
/// whole handshake payload it rides in; treating it as unreported only skips the check.
pub fn lenient_daemon_os<'de, D>(deserializer: D) -> Result<Option<DaemonOs>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.and_then(|s| {
        use strum::IntoEnumIterator;
        DaemonOs::iter().find(|os| <&'static str>::from(*os) == s)
    }))
}

/// Operating system a daemon is installed on, as picked when it is created.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Deserialize,
    Serialize,
    strum_macros::IntoStaticStr,
    strum_macros::EnumIter,
    strum_macros::VariantNames,
    ToSchema,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum DaemonOs {
    Linux,
    MacOS,
    Windows,
    FreeBsd,
}

impl DaemonOs {
    /// The OS this binary was built for. A daemon reports it in warnings so they can name it.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOS
        } else if cfg!(target_os = "freebsd") {
            Self::FreeBsd
        } else {
            Self::Linux
        }
    }

    /// The command that prints one run's log lines on a daemon host of this OS.
    ///
    /// Every log file of an installed daemon sits in one directory: a service writes
    /// `<slot>.log` there (`AppConfig::default_system_log_path`, which this server binary cannot
    /// call for another OS), and a Docker install mounts the same directory for `<name>.log`. Every
    /// line of a run carries its session id, so one search across the directory finds that run's
    /// lines whatever the slot, without the server knowing it. On macOS launchd also copies stdout
    /// to `<slot>.out.log`; `sort -u` drops those duplicates and keeps the lines in time order,
    /// since each starts with its timestamp.
    pub fn log_command(&self, session_id: &str) -> String {
        match OsFamily::from(*self) {
            OsFamily::Unix => {
                format!("sudo grep -h '{session_id}' /var/log/scanopy/*.log | sort -u")
            }
            OsFamily::Windows => format!(
                "Select-String -Path \"$env:ProgramData\\scanopy\\*.log\" -Pattern '{session_id}' -SimpleMatch | ForEach-Object Line"
            ),
        }
    }
}

/// Stands in for the session id in the `log_command` that `daemon-os.json` carries; the UI swaps
/// in the run's.
const LOG_COMMAND_SESSION_PLACEHOLDER: &str = "<SESSION_ID>";

impl From<DaemonOs> for OsFamily {
    fn from(os: DaemonOs) -> Self {
        match os {
            DaemonOs::Windows => OsFamily::Windows,
            DaemonOs::Linux | DaemonOs::MacOS | DaemonOs::FreeBsd => OsFamily::Unix,
        }
    }
}

impl HasId for DaemonOs {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for DaemonOs {
    fn color(&self) -> Color {
        EntityDiscriminants::Daemon.color()
    }

    fn icon(&self) -> Icon {
        EntityDiscriminants::Daemon.icon()
    }
}

/// Emitted as `daemon-os.json`: the OS family each install OS maps to, so the create-daemon modal
/// stamps credentials and checks existing ones without its own copy of the mapping; and the
/// command that prints a run's log lines on that OS, with the placeholder to swap the run in for.
impl TypeMetadataProvider for DaemonOs {
    fn name(&self) -> &'static str {
        match self {
            DaemonOs::Linux => "Linux",
            DaemonOs::MacOS => "macOS",
            DaemonOs::Windows => "Windows",
            DaemonOs::FreeBsd => "FreeBSD",
        }
    }

    fn description(&self) -> &'static str {
        ""
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "os_family": OsFamily::from(*self),
            "log_command": self.log_command(LOG_COMMAND_SESSION_PLACEHOLDER),
            "log_command_session_placeholder": LOG_COMMAND_SESSION_PLACEHOLDER,
        })
    }
}

#[derive(
    Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Default, ToSchema, Validate,
)]
pub struct Daemon {
    /// Server-assigned unique identifier.
    #[serde(default)]
    #[schema(read_only, required)]
    pub id: Uuid,
    /// When this record was last modified.
    #[serde(default)]
    #[schema(read_only, required)]
    pub updated_at: DateTime<Utc>,
    /// When this record was first created.
    #[serde(default)]
    #[schema(read_only, required)]
    pub created_at: DateTime<Utc>,
    #[serde(flatten)]
    #[validate(nested)]
    pub base: DaemonBase,
}

/// Every heartbeat moves `last_seen`, so that alone logs nothing; `tags` live in their own
/// junction. Going unreachable gets a WARN line of its own, saying why, so it isn't lost among
/// the changes; a start gets an INFO line, since a restart on the same version changes nothing
/// else.
impl EntityLog for Daemon {
    const LOG_IGNORED_PATHS: &'static [&'static str] = &["last_seen", "tags"];

    fn update_log(&self, before: &Self, id: Uuid, reason: &UpdateReason) -> EventLog {
        let log = changes_log(before, self, id, reason, Self::LOG_IGNORED_PATHS);
        if self.base.is_unreachable && !before.base.is_unreachable {
            log.with_line(
                EventLogLevel::Warn,
                format!(
                    "Daemon {} unreachable: {}",
                    self.base.name,
                    reason.describe()
                ),
            )
        } else if matches!(reason, UpdateReason::DaemonStarted) {
            let version = self
                .base
                .version
                .as_ref()
                .map_or_else(|| "unknown".to_string(), ToString::to_string);
            log.with_line(
                EventLogLevel::Info,
                format!("Daemon {} started, version {version}", self.base.name),
            )
        } else {
            log
        }
    }
}

impl Daemon {
    /// Check if daemon supports full ServerPoll mode (v0.14.0+).
    ///
    /// Legacy daemons (< v0.14.0) only support `/api/discovery/initiate` and
    /// `/api/discovery/cancel` endpoints without authentication.
    /// They don't support the newer endpoints: `/api/status`, `/api/poll`,
    /// `/api/first-contact`, `/api/discovery/entities-created`.
    ///
    /// Returns `false` for daemons without a version (assume legacy).
    pub fn supports_full_server_poll(&self) -> bool {
        // Floor owned by the version registry (single source of truth).
        crate::server::daemons::r#impl::version::supports_full_server_poll(
            self.base.version.as_ref(),
        )
    }

    /// Whether this daemon's `ready_for_work` means it is idle; see
    /// [`crate::server::daemons::r#impl::version::reports_ready_for_work`].
    pub fn reports_ready_for_work(&self) -> bool {
        crate::server::daemons::r#impl::version::reports_ready_for_work(self.base.version.as_ref())
    }
}

impl Display for Daemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.base.url, self.id)
    }
}

/// Daemon operating mode that determines the communication pattern.
///
/// - **DaemonPoll** (formerly "Pull"): Daemon makes outbound connections to the server.
///   The daemon registers itself and polls for work. Best for daemons behind NAT/firewall.
///
/// - **ServerPoll** (formerly "Push"): Server makes connections to the daemon.
///   Server polls daemon for status and discovery results. Best for DMZ deployments
///   where daemon cannot make outbound connections.
#[derive(
    Debug,
    Display,
    Copy,
    Clone,
    Serialize,
    Deserialize,
    Default,
    PartialEq,
    Eq,
    ValueEnum,
    Hash,
    VariantNames,
    ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum DaemonMode {
    /// Server polls daemon (daemon cannot make outbound connections)
    #[serde(alias = "push", alias = "Push")]
    #[value(alias = "push")]
    ServerPoll,
    /// Daemon polls server (default, firewall-friendly)
    #[default]
    #[serde(alias = "pull", alias = "Pull")]
    #[value(alias = "pull")]
    DaemonPoll,
}

impl ChangeTriggersTopologyStaleness<Daemon> for Daemon {
    fn triggers_staleness(&self, _other: Option<Daemon>) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn daemon(os: Option<DaemonOs>, version: Option<&str>, connected: bool) -> DaemonBase {
        DaemonBase {
            os,
            version: version.map(|v| Version::parse(v).unwrap()),
            last_seen: connected.then(crate::server::shared::clock::now),
            ..Default::default()
        }
    }

    /// A heartbeat moves only `last_seen` and logs nothing; a change of state logs its changes;
    /// going unreachable adds a WARN line carrying why.
    #[test]
    fn a_heartbeat_logs_nothing_and_going_unreachable_says_why() {
        let mut before = crate::server::shared::types::examples::daemon();
        before.base.is_unreachable = false;
        let id = before.id;

        let mut heartbeat = before.clone();
        heartbeat.base.last_seen = Some(crate::server::shared::clock::now());
        assert!(
            heartbeat
                .update_log(&before, id, &UpdateReason::DaemonHeartbeat)
                .is_silent()
        );

        let mut standby = before.clone();
        standby.base.standby = !before.base.standby;
        let log = standby.update_log(&before, id, &UpdateReason::DaemonStandbyChanged);
        assert!(!log.is_silent());
        assert!(log.line.is_none());

        let mut unreachable = before.clone();
        unreachable.base.is_unreachable = true;
        let reason = UpdateReason::DaemonPollFailed {
            error: "connection refused".to_string(),
            rejected_by_daemon: false,
        };
        let line = unreachable
            .update_log(&before, id, &reason)
            .line
            .expect("an unreachable daemon gets a line");
        assert!(matches!(line.level, EventLogLevel::Warn));
        assert!(line.text.contains("connection refused"), "{}", line.text);
    }

    const REPORTING: &str = "0.17.20";
    const PRE_REPORTING: &str = "0.17.19";

    #[test]
    fn a_daemon_that_reports_nothing_is_not_checked() {
        let mut base = daemon(Some(DaemonOs::Windows), Some(REPORTING), true);
        assert_eq!(
            base.accept_reported_os(None),
            Ok(ReportedOsOutcome::Unchanged)
        );
        assert_eq!(base.os, Some(DaemonOs::Windows));
    }

    #[test]
    fn a_daemon_with_no_recorded_os_records_the_reported_one() {
        let mut base = daemon(None, Some(PRE_REPORTING), true);
        assert_eq!(
            base.accept_reported_os(Some(DaemonOs::Linux)),
            Ok(ReportedOsOutcome::Recorded)
        );
        assert_eq!(base.os, Some(DaemonOs::Linux));
    }

    #[test]
    fn a_matching_report_is_accepted() {
        let mut base = daemon(Some(DaemonOs::Linux), Some(REPORTING), true);
        assert_eq!(
            base.accept_reported_os(Some(DaemonOs::Linux)),
            Ok(ReportedOsOutcome::Unchanged)
        );
    }

    #[test]
    fn a_daemon_being_installed_on_another_os_adopts_it() {
        // The wizard picked macOS from the browser, and the same command installed it on Linux.
        let mut base = daemon(Some(DaemonOs::MacOS), None, false);
        assert_eq!(
            base.accept_reported_os(Some(DaemonOs::Linux)),
            Ok(ReportedOsOutcome::Adopted {
                picked: DaemonOs::MacOS
            })
        );
        assert_eq!(base.os, Some(DaemonOs::Linux));
    }

    #[test]
    fn the_first_report_after_an_upgrade_replaces_an_unverified_pick() {
        let mut base = daemon(Some(DaemonOs::MacOS), Some(PRE_REPORTING), true);
        assert_eq!(
            base.accept_reported_os(Some(DaemonOs::Linux)),
            Ok(ReportedOsOutcome::Adopted {
                picked: DaemonOs::MacOS
            })
        );
        assert_eq!(base.os, Some(DaemonOs::Linux));
    }

    #[test]
    fn a_daemon_that_reported_before_is_held_to_its_os() {
        let mut base = daemon(Some(DaemonOs::Linux), Some(REPORTING), true);
        assert!(base.accept_reported_os(Some(DaemonOs::Windows)).is_err());
        assert_eq!(base.os, Some(DaemonOs::Linux));
    }

    #[test]
    fn startup_from_a_daemon_that_predates_os_reporting_still_parses() {
        let request: crate::server::daemons::r#impl::api::DaemonStartupRequest =
            serde_json::from_str(r#"{"daemon_version":"0.17.18"}"#).unwrap();
        assert_eq!(request.os, None);
    }

    #[test]
    fn an_os_this_server_does_not_know_reads_as_unreported() {
        let request: crate::server::daemons::r#impl::api::DaemonStartupRequest =
            serde_json::from_str(r#"{"daemon_version":"0.18.0","os":"openbsd"}"#).unwrap();
        assert_eq!(request.os, None);
        assert_eq!(request.daemon_version, Version::new(0, 18, 0));
    }

    #[test]
    fn a_reported_os_round_trips() {
        let json = serde_json::to_string(&Some(DaemonOs::FreeBsd)).unwrap();
        let request: crate::server::daemons::r#impl::api::DaemonStartupRequest =
            serde_json::from_str(&format!(r#"{{"daemon_version":"0.18.0","os":{json}}}"#)).unwrap();
        assert_eq!(request.os, Some(DaemonOs::FreeBsd));
    }

    /// The command prints one run's lines from every daemon log in the directory, once each and in
    /// time order, including the copy launchd keeps of a macOS daemon's stdout.
    #[cfg(unix)]
    #[test]
    fn the_log_command_prints_one_runs_lines_once_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let run = "0b8f7c52-4d1e-4f3a-9a77-1c2d3e4f5a6b";
        let other = "9c1d2e3f-0000-4000-8000-123456789abc";
        let write = |name: &str, lines: &[String]| {
            std::fs::write(dir.path().join(name), lines.join("\n") + "\n").unwrap()
        };
        let line = |at: &str, session: &str| {
            format!("2026-10-30T03:{at}Z  INFO discovery{{session_id={session}}}: step")
        };
        write(
            "scanopy-daemon.log",
            &[line("39:01", run), line("39:02", other), line("39:05", run)],
        );
        write(
            "scanopy-daemon.out.log",
            &[line("39:01", run), line("39:05", run)],
        );
        write("scanopy-daemon-2.log", &[line("39:03", other)]);

        let command = DaemonOs::Linux
            .log_command(run)
            .replace("sudo ", "")
            .replace("/var/log/scanopy", &dir.path().display().to_string());
        let output = std::process::Command::new("sh")
            .args(["-c", &command])
            .output()
            .unwrap();

        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{}\n{}\n", line("39:01", run), line("39:05", run))
        );
    }
}

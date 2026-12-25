use std::fmt::Display;

use chrono::{DateTime, Utc};
use clap::ValueEnum;
use semver::Version;
use serde::{Deserialize, Serialize};
use strum::{Display, VariantNames};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::installer::report::InstallTarget;
use crate::server::credentials::r#impl::types::OsFamily;
use crate::server::daemons::r#impl::api::DaemonReachProblem;
use crate::server::discovery::service::cleanup::STALL_THRESHOLD;
use crate::server::license::install_artifacts::ServerArch;
use crate::server::shared::entities::{ChangeTriggersTopologyStaleness, EntityDiscriminants};
use crate::server::shared::events::{
    log::{EntityLog, EventLog, changes_log},
    types::{EventLogLevel, UpdateReason},
};
use crate::server::shared::trusted_ca::tls_error;
use crate::server::shared::types::{
    Color, Icon,
    api::ApiError,
    error_codes::ErrorCode,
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
    /// The port the daemon listens on, when a reverse proxy answers at `url`. The server then
    /// checks the proxy's certificate. `None` when the daemon itself answers at `url`: it listens
    /// on that port, and over `https://` the server accepts only the certificate derived from the
    /// daemon's API key.
    #[serde(default)]
    #[schema(required, minimum = 1)]
    pub listen_port: Option<u16>,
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
    /// runs" race. `is_parked` compares it with `last_seen`.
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

/// How long a DaemonPoll daemon may go without checking in before its health says so. It checks
/// in on every work request, every 30 seconds by default and every 2 minutes on standby. The server
/// doesn't know an interval a user set, so this sits at three times [`STALL_THRESHOLD`], well above
/// any interval that still lets a scan report progress.
pub(crate) const CHECK_IN_GRACE: chrono::TimeDelta =
    chrono::TimeDelta::minutes(3 * STALL_THRESHOLD.num_minutes());

impl DaemonBase {
    /// Whether this is a DaemonPoll daemon that has connected and not checked in for longer than
    /// [`CHECK_IN_GRACE`].
    pub fn has_gone_quiet(&self) -> bool {
        self.mode == DaemonMode::DaemonPoll
            && self.last_seen.is_some_and(|seen| {
                crate::server::shared::clock::now().signed_duration_since(seen) > CHECK_IN_GRACE
            })
    }

    /// Whether the daemon went on standby and no longer asks for work, so only a restart brings it
    /// back (see `last_without_standby_polling`). A scan started on it clears `standby` without
    /// reaching it, and then it has been quiet since before `standby_cleared_at`.
    pub fn is_parked(&self) -> bool {
        self.mode == DaemonMode::DaemonPoll
            && !crate::server::daemons::r#impl::version::asks_for_work_on_standby(
                self.version.as_ref(),
            )
            && (self.standby || (self.has_gone_quiet() && self.standby_cleared_at > self.last_seen))
    }

    /// Refuses a scan on a parked daemon, which would wait for a daemon that never asks for it.
    pub fn require_not_parked(&self) -> Result<(), ApiError> {
        if !self.is_parked() {
            return Ok(());
        }
        Err(ApiError::coded(
            axum::http::StatusCode::CONFLICT,
            ErrorCode::DaemonRestartNeeded {
                daemon: self.name.clone(),
            },
        ))
    }

    /// Refuse a listen port that isn't one, or one where no reverse proxy can answer over HTTPS.
    pub fn check_listen_port(
        mode: DaemonMode,
        url: &str,
        listen_port: Option<u16>,
    ) -> Result<(), ApiError> {
        match (mode, listen_port) {
            (_, None) => Ok(()),
            (_, Some(0)) => Err(ApiError::bad_request("listen_port must be 1 or higher")),
            (DaemonMode::ServerPoll, Some(_)) if is_https(url) => Ok(()),
            (DaemonMode::ServerPoll, Some(_)) => Err(ApiError::bad_request(
                "listen_port only applies to an https:// url, where a reverse proxy answers",
            )),
            (DaemonMode::DaemonPoll, Some(_)) => Err(ApiError::bad_request(
                "listen_port only applies to ServerPoll daemons; a DaemonPoll daemon dials the server",
            )),
        }
    }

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

    /// The oldest release of this OS that a Scanopy `target` built for `arch` runs on, or `None`
    /// when no such build is published. The installer CLI shares the daemon's floor. Each floor
    /// comes from the release build, and the release workflow checks it:
    ///
    /// - Linux: the binaries are static musl, so no libc version applies. Rust's std needs kernel
    ///   3.2 on x86_64 and 4.1 on aarch64 (rustc platform support). Nothing in the binary records
    ///   it, so `backend/scripts/kernel-floor-boot-test.sh` boots an old kernel and runs them.
    /// - macOS: the Mach-O minimum version the release build writes, 10.12 for x86_64 and 11.0
    ///   for arm64 (Rust's deployment-target defaults).
    /// - Windows: Rust's std imports `ProcessPrng`, which Windows 10 and Server 2016 added, and
    ///   `backend/.cargo/config.toml` links with subsystem version 10.0 so the loader enforces it.
    ///   The server installs PostgreSQL 17, whose installer supports Windows Server 2019 (build
    ///   17763) and later.
    /// - FreeBSD: the ABI version the cross build's 12.3 sysroot writes into the binary's
    ///   `.note.tag`; it also links `pthread_setname_np` from libthr's FBSD_1.6 set.
    ///
    /// `os_floor::release_binaries_state_their_floor` compares the floors a binary records.
    pub fn minimum_version(self, arch: ServerArch, target: InstallTarget) -> Option<Version> {
        use InstallTarget::*;
        use ServerArch::*;
        match (self, arch, target) {
            (Self::Linux, Amd64, Daemon | Server) => Some(Version::new(3, 2, 0)),
            (Self::Linux, Arm64, Daemon | Server) => Some(Version::new(4, 1, 0)),
            (Self::MacOS, Amd64, Daemon) => Some(Version::new(10, 12, 0)),
            (Self::MacOS, Arm64, Daemon) => Some(Version::new(11, 0, 0)),
            (Self::Windows, Amd64, Daemon) => Some(Version::new(10, 0, 0)),
            (Self::Windows, Amd64, Server) => Some(Version::new(10, 0, 17763)),
            (Self::FreeBsd, Amd64, Daemon) => Some(Version::new(12, 3, 0)),
            (Self::MacOS | Self::FreeBsd, _, Server)
            | (Self::Windows | Self::FreeBsd, Arm64, _) => None,
            // An agent install puts no program of its own on the host, only the CLI that runs it.
            (_, _, Agent) => None,
        }
    }

    /// The Windows client and server releases the Windows floor for `target` covers.
    fn windows_releases(target: InstallTarget) -> (&'static str, &'static str) {
        match target {
            InstallTarget::Daemon | InstallTarget::Agent => ("Windows 10", "Windows Server 2016"),
            InstallTarget::Server => ("Windows 10 version 1809", "Windows Server 2019"),
        }
    }

    /// What this OS's version numbers count: the kernel on Linux, the OS release elsewhere.
    pub fn version_subject(self) -> &'static str {
        match self {
            Self::Linux => "Linux kernel",
            Self::MacOS | Self::Windows | Self::FreeBsd => self.name(),
        }
    }

    /// The `target` floor `version` as people name it: "Linux kernel 3.2", "macOS 11", "Windows
    /// 10 or Windows Server 2016".
    pub fn release_name(self, target: InstallTarget, version: &Version) -> String {
        match self {
            Self::Windows => {
                let (client, server) = Self::windows_releases(target);
                format!("{client} or {server}")
            }
            _ => format!("{} {}", self.version_subject(), short_version(version)),
        }
    }

    /// Every published floor of this OS, for the wizard and the docs table.
    fn minimum_versions(self) -> Vec<MinimumOsVersion> {
        use strum::IntoEnumIterator;
        InstallTarget::iter()
            .flat_map(|target| ServerArch::iter().map(move |arch| (target, arch)))
            .filter_map(|(target, arch)| {
                let version = self.minimum_version(arch, target)?;
                let windows = (self == Self::Windows).then(|| Self::windows_releases(target));
                Some(MinimumOsVersion {
                    target,
                    arch,
                    version: version.to_string(),
                    short: short_version(&version),
                    windows_client: windows.map(|(client, _)| client.to_string()),
                    windows_server: windows.map(|(_, server)| server.to_string()),
                })
            })
            .collect()
    }
}

/// One published OS floor. Travels in `daemon-os.json`'s `minimum_versions`, which the install
/// wizard and the website's docs table read.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MinimumOsVersion {
    pub target: InstallTarget,
    pub arch: ServerArch,
    /// The oldest supported version, compared with the running OS's.
    pub version: String,
    /// The version as its release is named: "11", "10.12", "3.2".
    pub short: String,
    /// Windows only: the oldest client release the floor covers.
    pub windows_client: Option<String>,
    /// Windows only: the oldest server release the floor covers.
    pub windows_server: Option<String>,
}

/// A version as an OS release names it: "11" for 11.0.0, "10.12" for 10.12.0, "3.2.1" in full.
fn short_version(version: &Version) -> String {
    match (version.minor, version.patch) {
        (0, 0) => version.major.to_string(),
        (minor, 0) => format!("{}.{minor}", version.major),
        _ => version.to_string(),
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
            "minimum_versions": self.minimum_versions(),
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

/// Who answers at a daemon's `https://` address, which decides the certificate the server accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpsPeer {
    /// The daemon, with the certificate derived from its API key.
    Daemon,
    /// A reverse proxy in front of it, with a certificate from an authority the server trusts.
    Proxy,
}

impl HttpsPeer {
    /// What is wrong at the address, when `error` says that its HTTPS failed.
    pub fn problem(self, error: &(dyn std::error::Error + 'static)) -> Option<DaemonReachProblem> {
        match self {
            Self::Daemon => tls_error(error).map(|error| match error {
                // The answer wasn't TLS.
                rustls::Error::InvalidMessage(_) => DaemonReachProblem::NoHttps,
                // Another certificate, or a service without the key exchange every such daemon has.
                _ => DaemonReachProblem::OtherCertificate,
            }),
            Self::Proxy => tls_error(error).map(|error| match error {
                rustls::Error::InvalidMessage(_) => DaemonReachProblem::ProxyNoHttps,
                rustls::Error::InvalidCertificate(certificate) => {
                    proxy_certificate_problem(certificate)
                }
                _ => DaemonReachProblem::ProxyHandshakeFailed,
            }),
        }
    }
}

fn proxy_certificate_problem(error: &rustls::CertificateError) -> DaemonReachProblem {
    use rustls::CertificateError::*;
    match error {
        Expired | ExpiredContext { .. } | NotValidYet | NotValidYetContext { .. } => {
            DaemonReachProblem::ProxyCertificateNotCurrent
        }
        NotValidForName | NotValidForNameContext { .. } => {
            DaemonReachProblem::ProxyCertificateOtherName
        }
        _ => DaemonReachProblem::ProxyCertificateUntrusted,
    }
}

fn is_https(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| url.scheme() == "https")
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

    /// Who answers when the server connects to this daemon over HTTPS.
    pub fn https_peer(&self) -> Option<HttpsPeer> {
        let dials_https = self.base.mode == DaemonMode::ServerPoll && is_https(&self.base.url);
        dials_https.then_some(match self.base.listen_port {
            None => HttpsPeer::Daemon,
            Some(_) => HttpsPeer::Proxy,
        })
    }

    /// Whether the server reaches this daemon over HTTPS that the daemon itself serves, so only the
    /// certificate derived from its API key is accepted.
    pub fn serves_own_https(&self) -> bool {
        self.https_peer() == Some(HttpsPeer::Daemon)
    }

    /// Where this daemon would serve its own HTTPS, when the server reaches it over `http://` with no
    /// proxy and its version may serve it: the same address and port.
    pub fn own_https_url(&self) -> Option<String> {
        let is_direct = self.base.mode == DaemonMode::ServerPoll && self.base.listen_port.is_none();
        if !is_direct
            || !crate::server::daemons::r#impl::version::may_serve_https(self.base.version.as_ref())
        {
            return None;
        }
        let mut url = url::Url::parse(&self.base.url)
            .ok()
            .filter(|url| url.scheme() == "http")?;
        let port = url.port_or_known_default();
        url.set_scheme("https").ok()?;
        url.set_port(port).ok()?;
        Some(url.as_str().trim_end_matches('/').to_string())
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

/// Checks [`DaemonOs::minimum_version`] against the floor each release binary records. The release
/// workflow runs it on the built binaries, so a toolchain or SDK change that moves a floor fails
/// the release instead of leaving the wizard and docs stating the old one. Linux binaries record
/// no floor; the release workflow boots the floor kernel and runs them instead.
#[cfg(test)]
mod os_floor {
    use super::*;
    use object::read::macho::{LoadCommandVariant, MachOFile64};
    use object::read::pe::{ImageNtHeaders, ImageOptionalHeader, PeFile64};
    use object::{Endianness, Object, ObjectSection};

    /// Mach-O packs a version as xxxx.yy.zz in one word.
    fn unpack(word: u32) -> Version {
        Version::new(
            u64::from(word >> 16),
            u64::from((word >> 8) & 0xff),
            u64::from(word & 0xff),
        )
    }

    /// The minimum macOS version in the binary's load commands.
    fn macos_floor(data: &[u8]) -> Version {
        let file = MachOFile64::<Endianness>::parse(data).expect("a 64-bit Mach-O");
        let endian = file.endian();
        for command in file.macho_load_commands().unwrap() {
            match command.unwrap().variant().unwrap() {
                LoadCommandVariant::BuildVersion(build) => return unpack(build.minos.get(endian)),
                LoadCommandVariant::VersionMin(min) => return unpack(min.version.get(endian)),
                _ => {}
            }
        }
        panic!("no minimum version load command");
    }

    /// The `__FreeBSD_version` the binary's ABI note records (1203000 for 12.3), as major.minor.
    fn freebsd_floor(data: &[u8]) -> Version {
        let file = object::File::parse(data).expect("an ELF file");
        let note = file
            .section_by_name(".note.tag")
            .expect("a .note.tag section")
            .data()
            .unwrap();
        let word = |at: usize| u32::from_le_bytes(note[at..at + 4].try_into().unwrap());
        // The first note: name size, descriptor size, type, the padded name "FreeBSD", then the
        // descriptor. Type 1 is NT_FREEBSD_ABI_TAG.
        assert_eq!(word(8), 1, "the first note is the ABI tag");
        let abi = word(12 + (word(0) as usize).div_ceil(4) * 4);
        Version::new(u64::from(abi / 100_000), u64::from(abi / 1000 % 100), 0)
    }

    /// The subsystem version the binary's PE header records, which the Windows loader enforces.
    /// Also requires the C runtime to be linked in, since nothing installs the VC++ runtime.
    fn windows_floor(name: &str, data: &[u8]) -> Version {
        let file = PeFile64::parse(data).expect("a PE32+ file");
        let header = file.nt_headers().optional_header();
        let vc_runtime = file
            .imports()
            .unwrap()
            .iter()
            .map(|import| String::from_utf8_lossy(import.library()).to_lowercase())
            .find(|library| library.starts_with("vcruntime"));
        assert_eq!(vc_runtime, None, "{name} imports the VC++ runtime");
        assert_eq!(
            header.major_operating_system_version(),
            header.major_subsystem_version(),
            "{name}: OS and subsystem versions differ"
        );
        Version::new(
            u64::from(header.major_subsystem_version()),
            u64::from(header.minor_subsystem_version()),
            0,
        )
    }

    /// The release assets built for `os` on `arch` for `target`: the daemon and the installer CLI,
    /// which shares its floor, or the server.
    fn release_assets(os: DaemonOs, arch: ServerArch, target: InstallTarget) -> Vec<String> {
        let os_slug = match os {
            DaemonOs::MacOS => "darwin",
            other => other.into(),
        };
        let ext = if os == DaemonOs::Windows { ".exe" } else { "" };
        let platform = format!("{os_slug}-{}{ext}", arch.slug());
        match target {
            InstallTarget::Daemon => {
                vec![
                    format!("scanopy-daemon-{platform}"),
                    format!("scanopy-{platform}"),
                ]
            }
            InstallTarget::Server => vec![format!("scanopy-server-{platform}")],
            InstallTarget::Agent => vec![],
        }
    }

    #[test]
    #[ignore = "reads release binaries from SCANOPY_RELEASE_ARTIFACTS; the release workflow runs it"]
    fn release_binaries_state_their_floor() {
        use strum::IntoEnumIterator;
        #[allow(
            clippy::disallowed_methods,
            reason = "Set by the release workflow for this test"
        )]
        let dir = std::path::PathBuf::from(
            std::env::var("SCANOPY_RELEASE_ARTIFACTS")
                .expect("SCANOPY_RELEASE_ARTIFACTS names the folder of release binaries"),
        );
        // Linux binaries record no floor; the kernel boot test covers them.
        let published = DaemonOs::iter()
            .filter(|os| *os != DaemonOs::Linux)
            .flat_map(|os| ServerArch::iter().map(move |arch| (os, arch)))
            .flat_map(|(os, arch)| InstallTarget::iter().map(move |target| (os, arch, target)));
        for (os, arch, target) in published {
            let Some(stated) = os.minimum_version(arch, target) else {
                continue;
            };
            for name in release_assets(os, arch, target) {
                let data = std::fs::read(dir.join(&name))
                    .unwrap_or_else(|e| panic!("{name} in {}: {e}", dir.display()));
                let recorded = match os {
                    DaemonOs::MacOS => macos_floor(&data),
                    DaemonOs::FreeBsd => freebsd_floor(&data),
                    DaemonOs::Windows => windows_floor(&name, &data),
                    DaemonOs::Linux => unreachable!("Linux is filtered out"),
                };
                match target {
                    InstallTarget::Daemon | InstallTarget::Agent => {
                        assert_eq!(stated, recorded, "{name}")
                    }
                    // The Windows server's floor comes from the PostgreSQL it installs, so it sits
                    // above what the binary itself records.
                    InstallTarget::Server => {
                        assert!(stated >= recorded, "{name}: {stated} < {recorded}")
                    }
                }
            }
        }
    }
}

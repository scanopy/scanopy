//! What an install reports: the stage it reached, or the coded cause that stopped it.
//!
//! Every value here is a bounded enum or a timestamp. A report never carries error text, an
//! address, a hostname, a path or a key, so it can travel to the daemon's server or to Scanopy
//! Cloud and be shown on any page that may show the install.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoEnumIterator, IntoStaticStr};
use utoipa::ToSchema;

use crate::installer::network::NetworkProblem;
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

/// Where a ServerPoll daemon's install report waits for its server to collect it: the path the
/// server polls on the daemon's port, served by the installer while it holds the port and by the
/// daemon after, and the file in the daemon's config folder the daemon serves it from.
pub const DAEMON_INSTALL_REPORT_PATH: &str = "/api/install-report";
pub const DAEMON_INSTALL_REPORT_FILE: &str = "install-report.json";

/// The daemon's latest startup connection problem, a [`NetworkProblem`](crate::installer::network::NetworkProblem),
/// in its config folder. The Connect step names it when the daemon doesn't connect.
pub const DAEMON_CONNECTION_PROBLEM_FILE: &str = "connection-problem.json";

/// What an install is installing.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    EnumIter,
    IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallTarget {
    Daemon,
    Server,
    /// `scanopy mcp install`: Scanopy as a tool of an AI agent.
    Agent,
}

/// What an AI agent sets up for its user.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    IntoStaticStr,
    clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum SetupTarget {
    Daemon,
    Server,
}

/// A step of an install, in the order an install passes through them.
///
/// The declaration order is the order the wizards list the stages in, so a report of a later
/// stage means every earlier stage that applies to its target passed.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    ToSchema,
    EnumIter,
    IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallStage {
    /// Checks run before anything is written: privileges, ports, the service manager, Docker, and
    /// whether the remote this install depends on answers.
    Preflight,
    /// The server's setup settings fetched from Scanopy Cloud.
    Settings,
    /// The binary or image downloaded and checked against the release's checksums.
    Download,
    /// The server's PostgreSQL installed and its role and database created.
    Database,
    /// The binary in place, or the compose file written.
    Place,
    /// The configuration written.
    WriteConfig,
    /// The system service registered, or the compose project started.
    Service,
    /// The process started: configuration loaded and, for the server, the database migrated and
    /// the port bound.
    Start,
    /// The daemon registered with its server, or the server checked in with its license.
    Connect,
    /// Scanopy added to the AI agent's own list of tools.
    AddToAgent,
}

impl InstallStage {
    /// The targets that pass through this stage.
    pub fn targets(self) -> &'static [InstallTarget] {
        use InstallTarget::*;
        match self {
            Self::Settings | Self::Database => &[Server],
            Self::AddToAgent => &[Agent],
            Self::Preflight | Self::WriteConfig => &[Daemon, Server, Agent],
            Self::Download | Self::Place | Self::Service | Self::Start | Self::Connect => {
                &[Daemon, Server]
            }
        }
    }

    /// The stages a target passes through, in order.
    pub fn for_target(target: InstallTarget) -> impl Iterator<Item = Self> {
        Self::iter().filter(move |s| s.targets().contains(&target))
    }
}

/// The coded cause an install stage failed with.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    IntoStaticStr,
)]
#[serde(tag = "type", content = "problem", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallFailure {
    /// The install command is missing a required flag, or a flag has a value that can't be used.
    #[schema(title = "CommandInvalid")]
    CommandInvalid,
    /// The install isn't running with administrator or root rights.
    #[schema(title = "NotElevated")]
    NotElevated,
    /// This OS or CPU architecture has no release.
    #[schema(title = "UnsupportedPlatform")]
    UnsupportedPlatform,
    /// The port the process listens on is taken by another process.
    #[schema(title = "PortInUse")]
    PortInUse,
    /// systemd, launchd, rc.d or the Windows service manager isn't available.
    #[schema(title = "ServiceManagerMissing")]
    ServiceManagerMissing,
    /// curl, which the server's script downloads with, isn't installed.
    #[schema(title = "CurlMissing")]
    CurlMissing,
    /// Docker isn't installed.
    #[schema(title = "DockerMissing")]
    DockerMissing,
    /// Docker is installed without the Compose v2 plugin.
    #[schema(title = "ComposeMissing")]
    ComposeMissing,
    /// The installing user can't reach the Docker daemon's socket.
    #[schema(title = "DockerPermission")]
    DockerPermission,
    /// The remote this install depends on didn't answer usably.
    #[schema(title = "Unreachable")]
    Unreachable(NetworkProblem),
    /// The download source refused or failed the download.
    #[schema(title = "DownloadFailed")]
    DownloadFailed(NetworkProblem),
    /// The downloaded file didn't match the release's checksum.
    #[schema(title = "ChecksumMismatch")]
    ChecksumMismatch,
    /// Scanopy Cloud has no setup settings for this key and server type.
    #[schema(title = "SettingsMissing")]
    SettingsMissing,
    /// The host already has another Scanopy server, or one installed by the other method, or the
    /// database of an earlier install whose password isn't in the folder.
    #[schema(title = "ServerInstalled")]
    ServerInstalled,
    /// The copied folder was downloaded for another architecture or OS release than this server.
    #[schema(title = "FolderMismatch")]
    FolderMismatch,
    /// The host's PostgreSQL can't hold the server's database: it isn't installed, doesn't answer,
    /// is too old or lacks an extension.
    #[schema(title = "PostgresqlNotReady")]
    PostgresqlNotReady,
    /// A file the install needs is there and couldn't be read.
    #[schema(title = "ReadFailed")]
    ReadFailed,
    /// The local database step failed: PostgreSQL couldn't be installed, or the scanopy database
    /// couldn't be created in it.
    #[schema(title = "DatabaseInstallFailed")]
    DatabaseInstallFailed,
    /// PostgreSQL refused the configured credentials.
    #[schema(title = "DatabaseAuth")]
    DatabaseAuth,
    /// PostgreSQL didn't answer.
    #[schema(title = "DatabaseUnreachable")]
    DatabaseUnreachable,
    /// A database migration failed on first start.
    #[schema(title = "MigrationFailed")]
    MigrationFailed,
    /// A file couldn't be written: no space, or no permission on its folder.
    #[schema(title = "WriteFailed")]
    WriteFailed,
    /// The service manager refused to register or start the service, or Docker to start the
    /// containers.
    #[schema(title = "ServiceRegisterFailed")]
    ServiceRegisterFailed,
    /// The configuration didn't load.
    #[schema(title = "ConfigInvalid")]
    ConfigInvalid,
    /// The process exited or crashed after it started.
    #[schema(title = "Crashed")]
    Crashed,
    /// The server answers, and runs an older release than the install's or doesn't name one. Only
    /// warns.
    #[schema(title = "ReleaseUnconfirmed")]
    ReleaseUnconfirmed,
    /// The server refused the daemon's key, or Scanopy Cloud refused the license key.
    #[schema(title = "KeyRejected")]
    KeyRejected,
    /// The daemon's version is older than its server accepts.
    #[schema(title = "VersionTooOld")]
    VersionTooOld,
    /// The daemon runs on another OS than it was set up for.
    #[schema(title = "OsMismatch")]
    OsMismatch,
    /// The host runs an OS release older than the minimum this install supports. Only warns: the
    /// install continues.
    #[schema(title = "OsBelowMinimum")]
    OsBelowMinimum,
    /// The daemon started but didn't connect to its server in time.
    #[schema(title = "ConnectTimeout")]
    ConnectTimeout,
    /// The daemon started, and every attempt to reach its server failed for this reason.
    #[schema(title = "DaemonCantReach")]
    DaemonCantReach(NetworkProblem),
    /// The server didn't reach a ServerPoll daemon on its port in time.
    #[schema(title = "ServerCantReach")]
    ServerCantReach,
    /// The user has none of the AI agents Scanopy can add itself to.
    #[schema(title = "AgentMissing")]
    AgentMissing,
    /// The user has several AI agents and picked none of them.
    #[schema(title = "AgentNotChosen")]
    AgentNotChosen,
    /// An AI agent's command or settings file didn't take Scanopy.
    #[schema(title = "AgentRefused")]
    AgentRefused,
}

impl InstallFailure {
    /// Every failure, for metadata and the property test. Variants holding a
    /// [`NetworkProblem`] appear once per class.
    pub fn all() -> Vec<Self> {
        use InstallFailure::*;
        let mut all = vec![
            CommandInvalid,
            NotElevated,
            UnsupportedPlatform,
            PortInUse,
            ServiceManagerMissing,
            CurlMissing,
            DockerMissing,
            ComposeMissing,
            DockerPermission,
            ChecksumMismatch,
            SettingsMissing,
            ServerInstalled,
            FolderMismatch,
            PostgresqlNotReady,
            ReadFailed,
            DatabaseInstallFailed,
            DatabaseAuth,
            DatabaseUnreachable,
            MigrationFailed,
            WriteFailed,
            ServiceRegisterFailed,
            ConfigInvalid,
            Crashed,
            ReleaseUnconfirmed,
            KeyRejected,
            VersionTooOld,
            OsMismatch,
            OsBelowMinimum,
            ConnectTimeout,
            ServerCantReach,
            AgentMissing,
            AgentNotChosen,
            AgentRefused,
        ];
        for problem in NetworkProblem::iter() {
            all.push(Unreachable(problem));
            all.push(DownloadFailed(problem));
            all.push(DaemonCantReach(problem));
        }
        all
    }

    /// The stage this failure stops.
    pub fn stage(self) -> InstallStage {
        use InstallFailure::*;
        match self {
            CommandInvalid
            | NotElevated
            | UnsupportedPlatform
            | PortInUse
            | ServerInstalled
            | ServiceManagerMissing
            | CurlMissing
            | DockerMissing
            | ComposeMissing
            | DockerPermission
            | Unreachable(_)
            | KeyRejected
            | VersionTooOld
            | OsMismatch
            | OsBelowMinimum => InstallStage::Preflight,
            SettingsMissing | FolderMismatch | PostgresqlNotReady | ReadFailed => {
                InstallStage::Settings
            }
            DownloadFailed(_) | ChecksumMismatch => InstallStage::Download,
            DatabaseInstallFailed => InstallStage::Database,
            WriteFailed => InstallStage::WriteConfig,
            ServiceRegisterFailed => InstallStage::Service,
            ConfigInvalid | DatabaseAuth | DatabaseUnreachable | MigrationFailed | Crashed
            | ReleaseUnconfirmed => InstallStage::Start,
            ConnectTimeout | DaemonCantReach(_) | ServerCantReach => InstallStage::Connect,
            AgentMissing | AgentNotChosen | AgentRefused => InstallStage::AddToAgent,
        }
    }

    /// The installs that can fail this way. The docs have a section for each.
    pub fn targets(self) -> &'static [InstallTarget] {
        use InstallFailure::*;
        use InstallTarget::*;
        match self {
            VersionTooOld | DaemonCantReach(_) | ServerCantReach => &[Daemon],
            ServerInstalled
            | CurlMissing
            | SettingsMissing
            | FolderMismatch
            | PostgresqlNotReady
            | ReadFailed
            | DatabaseInstallFailed
            | DatabaseAuth
            | DatabaseUnreachable
            | MigrationFailed
            | ReleaseUnconfirmed => &[Server],
            AgentMissing | AgentNotChosen | AgentRefused => &[Agent],
            CommandInvalid | Unreachable(_) | WriteFailed | KeyRejected => &[Daemon, Server, Agent],
            NotElevated
            | UnsupportedPlatform
            | PortInUse
            | ServiceManagerMissing
            | DockerMissing
            | ComposeMissing
            | DockerPermission
            | DownloadFailed(_)
            | ChecksumMismatch
            | ServiceRegisterFailed
            | ConfigInvalid
            | Crashed
            | OsMismatch
            | OsBelowMinimum
            | ConnectTimeout => &[Daemon, Server],
        }
    }

    /// Whether this failure is Scanopy's fault rather than the host's, so the fix is a bug report.
    pub fn is_bug(self) -> bool {
        use InstallFailure::*;
        matches!(self, Crashed | MigrationFailed | ConfigInvalid)
    }

    /// The docs section that explains this failure for a `target` install. Each troubleshooting
    /// page has a section per failure, headed by the failure's name, so the anchor is the name the
    /// terminal and the wizard show.
    pub fn docs_url(self, target: InstallTarget) -> String {
        use crate::server::shared::types::metadata::TypeMetadataProvider;
        let page = match target {
            InstallTarget::Daemon => "https://scanopy.net/docs/troubleshooting/daemon-setup/",
            InstallTarget::Server => "https://scanopy.net/docs/troubleshooting/self-hosted-server/",
            InstallTarget::Agent => "https://scanopy.net/docs/troubleshooting/ai-agent/",
        };
        format!("{page}#{}", heading_anchor(self.name()))
    }
}

/// The anchor the docs site gives a heading: lowercase, punctuation dropped, spaces as hyphens.
fn heading_anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// How far a stage got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", content = "failure", rename_all = "snake_case")]
pub enum InstallOutcome {
    /// The stage is under way. An install sends this when a stage starts and every
    /// [`HEARTBEAT_INTERVAL`](crate::installer::runner::HEARTBEAT_INTERVAL) while it runs, so a
    /// silence means the install stopped.
    #[schema(title = "Running")]
    Running,
    /// The stage passed.
    #[schema(title = "Reached")]
    Reached,
    /// The stage failed with this cause.
    #[schema(title = "Failed")]
    Failed(InstallFailure),
}

/// The latest stage an install reported, and how it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct InstallReport {
    pub stage: InstallStage,
    pub outcome: InstallOutcome,
    /// When the install sent this report.
    pub at: DateTime<Utc>,
}

impl InstallReport {
    pub fn reached(stage: InstallStage) -> Self {
        Self {
            stage,
            outcome: InstallOutcome::Reached,
            at: crate::server::shared::clock::now(),
        }
    }

    pub fn failed(failure: InstallFailure) -> Self {
        Self {
            stage: failure.stage(),
            outcome: InstallOutcome::Failed(failure),
            at: crate::server::shared::clock::now(),
        }
    }

    pub fn failure(&self) -> Option<InstallFailure> {
        match self.outcome {
            InstallOutcome::Failed(failure) => Some(failure),
            InstallOutcome::Running | InstallOutcome::Reached => None,
        }
    }

    /// Whether `next` replaces this report. A run of the install starts at Preflight, so a
    /// Preflight report always does. A stage running replaces only a stage still running at or
    /// before it, or a stage passed before it, so a heartbeat that arrives late never takes back a
    /// stage the daemon itself reported passed. Otherwise a stage passing never replaces a failure
    /// at a later stage: that failure came from the same run, recorded by the server while the
    /// installer's report for the earlier stage was on its way.
    pub fn replaced_by(&self, next: &InstallReport) -> bool {
        if next.stage == InstallStage::Preflight {
            return true;
        }
        if next.outcome == InstallOutcome::Running {
            return match self.outcome {
                InstallOutcome::Running => next.stage >= self.stage,
                InstallOutcome::Reached => next.stage > self.stage,
                InstallOutcome::Failed(_) => false,
            };
        }
        next.failure().is_some() || self.failure().is_none() || next.stage >= self.stage
    }
}

/// What a daemon or the installer sends: the stage and its outcome. The server stamps the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct InstallReportRequest {
    pub stage: InstallStage,
    pub outcome: InstallOutcome,
}

impl InstallReportRequest {
    /// The report an install left in a daemon's config folder.
    pub fn read_left_in(config_dir: &Path) -> Option<Self> {
        let bytes = std::fs::read(config_dir.join(DAEMON_INSTALL_REPORT_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// A request reporting that `failure` stopped its stage.
    pub fn failed(failure: InstallFailure) -> Self {
        Self {
            stage: failure.stage(),
            outcome: InstallOutcome::Failed(failure),
        }
    }

    /// The report to store, or `None` when a failure names a stage other than its own, which
    /// only a hand-made request can do.
    pub fn into_report(self) -> Option<InstallReport> {
        if let InstallOutcome::Failed(failure) = self.outcome
            && failure.stage() != self.stage
        {
            return None;
        }
        Some(InstallReport {
            stage: self.stage,
            outcome: self.outcome,
            at: crate::server::shared::clock::now(),
        })
    }
}

impl HasId for InstallStage {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallStage {
    fn color(&self) -> Color {
        Color::Gray
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Preflight => Icon::ListChecks,
            Self::Settings => Icon::Settings,
            Self::Download => Icon::Download,
            Self::Database => Icon::Database,
            Self::Place => Icon::HardDrive,
            Self::WriteConfig => Icon::FileCog,
            Self::Service => Icon::Cog,
            Self::Start => Icon::Play,
            Self::Connect => Icon::Plug,
            Self::AddToAgent => Icon::Sparkle,
        }
    }
}

impl TypeMetadataProvider for InstallStage {
    fn name(&self) -> &'static str {
        match self {
            Self::Preflight => "Check the host",
            Self::Settings => "Fetch settings",
            Self::Download => "Download",
            Self::Database => "Set up the database",
            Self::Place => "Install the binary",
            Self::WriteConfig => "Write the configuration",
            Self::Service => "Start the service",
            Self::Start => "Start up",
            Self::Connect => "Connect",
            Self::AddToAgent => "Add to agent",
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "targets": self.targets() })
    }
}

impl HasId for InstallFailure {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallFailure {
    fn color(&self) -> Color {
        Color::Red
    }

    fn icon(&self) -> Icon {
        use InstallFailure::*;
        match self {
            CommandInvalid => Icon::Terminal,
            NotElevated | KeyRejected => Icon::ShieldX,
            UnsupportedPlatform | OsMismatch | OsBelowMinimum => Icon::Cpu,
            PortInUse => Icon::Plug,
            ServerInstalled => Icon::Server,
            ServiceManagerMissing | ServiceRegisterFailed => Icon::Cog,
            DockerMissing | ComposeMissing | DockerPermission => Icon::Container,
            Unreachable(_) | ConnectTimeout | DaemonCantReach(_) | ServerCantReach => Icon::WifiOff,
            CurlMissing | DownloadFailed(_) | ChecksumMismatch => Icon::Download,
            SettingsMissing | FolderMismatch | ConfigInvalid => Icon::FileX,
            PostgresqlNotReady
            | DatabaseInstallFailed
            | DatabaseAuth
            | DatabaseUnreachable
            | MigrationFailed => Icon::Database,
            WriteFailed | ReadFailed => Icon::HardDrive,
            Crashed => Icon::Bug,
            VersionTooOld | ReleaseUnconfirmed => Icon::CircleArrowUp,
            AgentMissing | AgentNotChosen | AgentRefused => Icon::Sparkle,
        }
    }
}

impl TypeMetadataProvider for InstallFailure {
    fn name(&self) -> &'static str {
        use InstallFailure::*;
        match self {
            CommandInvalid => "Install command invalid",
            NotElevated => "Not run as administrator",
            UnsupportedPlatform => "Unsupported platform",
            PortInUse => "Port already in use",
            ServiceManagerMissing => "No service manager",
            CurlMissing => "curl not installed",
            DockerMissing => "Docker not installed",
            ComposeMissing => "Docker Compose not installed",
            DockerPermission => "No access to Docker",
            Unreachable(_) => "Can't reach the server",
            DownloadFailed(_) => "Download failed",
            ChecksumMismatch => "Download corrupted",
            SettingsMissing => "No setup settings",
            ServerInstalled => "Server already installed",
            FolderMismatch => "Folder is missing files",
            PostgresqlNotReady => "PostgreSQL not ready",
            ReadFailed => "Couldn't read a file",
            DatabaseInstallFailed => "PostgreSQL install failed",
            DatabaseAuth => "Database password rejected",
            DatabaseUnreachable => "Database not answering",
            MigrationFailed => "Database migration failed",
            WriteFailed => "Couldn't write files",
            ServiceRegisterFailed => "Service didn't start",
            ConfigInvalid => "Configuration invalid",
            Crashed => "Crashed after starting",
            ReleaseUnconfirmed => "Release not confirmed",
            KeyRejected => "Key rejected",
            VersionTooOld => "Version too old",
            OsMismatch => "Wrong operating system",
            OsBelowMinimum => "Operating system too old",
            ConnectTimeout => "Didn't connect",
            DaemonCantReach(_) => "Can't reach the server",
            ServerCantReach => "Server can't reach the daemon",
            AgentMissing => "No AI agent found",
            AgentNotChosen => "No AI agent chosen",
            AgentRefused => "Agent refused Scanopy",
        }
    }

    fn description(&self) -> &'static str {
        use InstallFailure::*;
        match self {
            CommandInvalid => {
                "Copy the install command again from the setup page and run it unchanged."
            }
            NotElevated => {
                "Run the install command again with sudo, or from an administrator terminal on Windows."
            }
            UnsupportedPlatform => {
                "Scanopy has no release for this operating system or CPU. Install on a supported host."
            }
            PortInUse => {
                "Another process listens on the port. Stop it, or set a different port and run the install again."
            }
            ServiceManagerMissing => {
                "Install on a host with systemd, launchd or the Windows service manager, or run the binary yourself."
            }
            CurlMissing => "Install curl, then run the command again.",
            DockerMissing => "Install Docker, then run the install command again.",
            ComposeMissing => {
                "Install the Docker Compose plugin (docker compose), then run the install command again."
            }
            DockerPermission => {
                "Run the install command with sudo, or add your user to the docker group."
            }
            Unreachable(_) => {
                "The host couldn't reach the server. Check its DNS, firewall, proxy and clock."
            }
            DownloadFailed(_) => {
                "The download failed. Check the host's internet access and proxy, then run the install again."
            }
            ChecksumMismatch => {
                "The downloaded file didn't match the release. Something on the network altered it. Run the install again."
            }
            SettingsMissing => {
                "Save the server's settings in the setup form, then run the install command again."
            }
            ServerInstalled => {
                "This host already has a Scanopy server, or the data of one. Install on another host, or follow the install's message to replace it."
            }
            FolderMismatch => {
                "The copied folder lacks a file this server installs from. Run the download again and copy the whole folder over."
            }
            PostgresqlNotReady => {
                "The server needs PostgreSQL 13 or later, running on this host with the pgcrypto extension. Follow the install's message, then run the install command again."
            }
            ReadFailed => {
                "The installer couldn't read a file it needs. Check the file's permissions and text encoding."
            }
            DatabaseInstallFailed => {
                "PostgreSQL couldn't be set up on this server. Fix the error the install printed, or run the setup again with an existing database chosen."
            }
            DatabaseAuth => {
                "PostgreSQL rejected the database password. Check the password in the install command."
            }
            DatabaseUnreachable => {
                "PostgreSQL didn't answer. Check that it's running and reachable from the server."
            }
            MigrationFailed => {
                "The database couldn't be migrated. Report a bug with the server's log."
            }
            WriteFailed => {
                "The installer couldn't write its files. Check free disk space and folder permissions."
            }
            ServiceRegisterFailed => {
                "The service manager or Docker didn't start the service. Check the install's output and the service's logs."
            }
            ConfigInvalid => {
                "The configuration didn't load. Run the install command again to rewrite it."
            }
            Crashed => {
                "The process stopped after it started. Check its logs, and report a bug with them."
            }
            ReleaseUnconfirmed => {
                "The server answers, but not with the release this install is for. Run `scanopy server upgrade`. With Docker Compose, first check the image your compose file names."
            }
            KeyRejected => {
                "The key was refused. Copy the install command again from the setup page."
            }
            VersionTooOld => {
                "This version is older than the server accepts. Install the current release."
            }
            OsMismatch => {
                "It was set up for another operating system. Set it up again for this one."
            }
            OsBelowMinimum => {
                "This host runs an older OS release than Scanopy supports. The install continues, but Scanopy may fail to start or misbehave. Upgrade the OS, or install on a host that meets the minimum."
            }
            ConnectTimeout => {
                "The daemon started but didn't connect to the server. Check the host can reach the server, then check the daemon's log."
            }
            DaemonCantReach(_) => {
                "The daemon couldn't reach the server. Fix the network problem, then run the install command again."
            }
            ServerCantReach => {
                "The server couldn't reach the daemon on its port. Allow the server through the host's firewall to that port."
            }
            AgentMissing => {
                "Install an AI agent Scanopy supports and run the command again, or add the settings the command prints to your own agent."
            }
            AgentNotChosen => {
                "Run the command again and type the number of the agent that should do the setup, or add the settings the command prints to your own agent."
            }
            AgentRefused => {
                "Scanopy couldn't be added to your AI agent. Add it yourself with what the command prints."
            }
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "stage": self.stage(),
            "docs_urls": self
                .targets()
                .iter()
                .map(|target| {
                    let key: &'static str = (*target).into();
                    (key.to_string(), self.docs_url(*target).into())
                })
                .collect::<serde_json::Map<_, _>>(),
            "bug": self.is_bug(),
            // A bug report attaches the file this command saves on the host where the install ran.
            "diagnose_commands": self
                .targets()
                .iter()
                .filter(|_| self.is_bug())
                .map(|target| {
                    let key: &'static str = (*target).into();
                    (key.to_string(), format!("scanopy {key} diagnose").into())
                })
                .collect::<serde_json::Map<_, _>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every failure stops a stage its own target passes through, so the wizard can always place
    /// it in the list it shows.
    #[test]
    fn every_failure_lands_on_a_stage_of_a_target() {
        for failure in InstallFailure::all() {
            assert!(
                !failure.stage().targets().is_empty(),
                "{failure:?} stops a stage no target passes through"
            );
        }
    }

    /// An agent install is one more target. It takes and adds no stage of the other two.
    #[test]
    fn daemon_and_server_installs_pass_through_the_stages_they_always_did() {
        use InstallStage::*;
        let daemon = [
            Preflight,
            Download,
            Place,
            WriteConfig,
            Service,
            Start,
            Connect,
        ];
        let server = [
            Preflight,
            Settings,
            Download,
            Database,
            Place,
            WriteConfig,
            Service,
            Start,
            Connect,
        ];
        assert!(InstallStage::for_target(InstallTarget::Daemon).eq(daemon));
        assert!(InstallStage::for_target(InstallTarget::Server).eq(server));
    }

    /// A failure stops a stage that each install it can happen to passes through.
    #[test]
    fn a_failure_belongs_to_the_installs_that_reach_its_stage() {
        for failure in InstallFailure::all() {
            for target in failure.targets() {
                assert!(
                    failure.stage().targets().contains(target),
                    "{failure:?} can't stop a {target:?} install"
                );
            }
        }
    }

    /// Every failure links to a section of its own on the page for the install that failed, and
    /// failures share a section only when they share a name.
    #[test]
    fn every_failure_links_to_its_own_section_for_each_install() {
        use crate::server::shared::types::metadata::TypeMetadataProvider;
        for target in InstallTarget::iter() {
            let mut anchors = std::collections::HashMap::new();
            for failure in InstallFailure::all()
                .into_iter()
                .filter(|f| f.targets().contains(&target))
            {
                let url = failure.docs_url(target);
                let anchor = url
                    .split_once('#')
                    .map(|(_, a)| a.to_string())
                    .unwrap_or_default();
                assert!(
                    !anchor.is_empty(),
                    "{failure:?} links to a page with no section"
                );
                if let Some(name) = anchors.insert(anchor.clone(), failure.name()) {
                    assert_eq!(name, failure.name(), "two failures share #{anchor}");
                }
            }
        }
    }

    #[test]
    fn a_request_naming_another_stage_than_its_failure_is_refused() {
        let request = InstallReportRequest {
            stage: InstallStage::Download,
            outcome: InstallOutcome::Failed(InstallFailure::PortInUse),
        };
        assert_eq!(request.into_report(), None);

        let request = InstallReportRequest {
            stage: InstallStage::Preflight,
            outcome: InstallOutcome::Failed(InstallFailure::PortInUse),
        };
        assert!(request.into_report().is_some());
    }

    #[test]
    fn a_report_round_trips_through_json() {
        let report = InstallReport::failed(InstallFailure::Unreachable(NetworkProblem::Dns));
        let json = serde_json::to_value(report).unwrap();
        assert_eq!(
            serde_json::from_value::<InstallReport>(json).unwrap(),
            report
        );
    }

    /// The installer's report for a stage can arrive after the server recorded a later stage's
    /// failure in the same run. It must not hide the failure, while a new run must.
    #[test]
    fn a_late_stage_report_keeps_the_failure_and_a_new_run_replaces_it() {
        let refused = InstallReport::failed(InstallFailure::ConnectTimeout);
        assert!(!refused.replaced_by(&InstallReport::reached(InstallStage::Service)));
        assert!(refused.replaced_by(&InstallReport::reached(InstallStage::Preflight)));
        assert!(
            InstallReport::reached(InstallStage::Service)
                .replaced_by(&InstallReport::reached(InstallStage::Start))
        );
    }

    /// A heartbeat can land after the daemon reported the same stage passed, or after the run
    /// failed. It refreshes a running stage and moves past a passed one, and takes back neither.
    #[test]
    fn a_heartbeat_never_takes_back_a_passed_or_failed_stage() {
        let running = |stage| InstallReport {
            stage,
            outcome: InstallOutcome::Running,
            at: crate::server::shared::clock::now(),
        };
        let started = InstallReport::reached(InstallStage::Start);
        assert!(!started.replaced_by(&running(InstallStage::Start)));
        assert!(started.replaced_by(&running(InstallStage::Connect)));
        assert!(running(InstallStage::Start).replaced_by(&running(InstallStage::Start)));
        assert!(!running(InstallStage::Connect).replaced_by(&running(InstallStage::Start)));
        let failed = InstallReport::failed(InstallFailure::Crashed);
        assert!(!failed.replaced_by(&running(InstallStage::Connect)));
        assert!(
            failed.replaced_by(&running(InstallStage::Preflight)),
            "a new run starts at Preflight and replaces the old failure at once"
        );
    }
}

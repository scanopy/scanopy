//! What to check when an installed daemon or server doesn't answer: the troubleshooting
//! checklists. The app renders them from generated metadata, and an AI agent reads the same
//! checks with their commands to run on the host.
//!
//! Commands and texts carry `{slots}` ([`CheckSlot`]) for what only the reader knows, such as the
//! daemon's name. A step whose slot has no value is left out.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoEnumIterator, IntoStaticStr};
use utoipa::ToSchema;

use crate::installer::report::InstallTarget;
use crate::server::daemons::r#impl::base::DaemonMode;
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, WINDOWS_VERIFY_COMMAND, verify_command,
};
use crate::server::license::service::CLOUD_BASE_URL;
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

/// Where the checked daemon or server runs.
#[derive(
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
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum CheckHost {
    Linux,
    MacOs,
    FreeBsd,
    Windows,
    /// In a container.
    Docker,
    /// In a container on Windows, where a command outside the container runs in PowerShell. Only a
    /// server installs this way.
    #[serde(rename = "docker_windows")]
    #[strum(serialize = "docker_windows")]
    DockerWindows,
}

/// A value the reader fills into a check's `{slot}`.
#[derive(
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
pub enum CheckSlot {
    /// The daemon's name, which its log and container are named after.
    DaemonName,
    /// Where the server reaches a daemon it polls.
    DaemonUrl,
    /// Where the daemon writes its log, when that is the default place.
    LogPath,
    /// Where the daemon writes its log, when its configuration names the place.
    CustomLogPath,
    /// Prints the end of the daemon's log.
    LogCommand,
    /// Restarts the daemon. Missing until the daemon has reported a version.
    RestartCommand,
    ServerUrl,
    /// The host in the server's URL.
    ServerHost,
    /// The port in the server's URL, as in "port 443 (HTTPS)".
    ServerPort,
}

/// What a step of a check does.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum CheckStepType {
    FindProcess,
    FindPort,
    Restart,
    Reinstall,
    CallServer,
    ResolveServer,
    OpenOutbound,
    ReadContainerLog,
    ReadMountedLog,
    ReadLog,
    ReadCustomLog,
    ReadJournal,
    ReadEdition,
    /// What the edition means and how to repair it, by how the server is installed.
    RepairEditionLinux,
    RepairEditionWindows,
    RepairEditionDocker,
    ReadKey,
    CallCloud,
    ReadServerLog,
}

/// One step of a check, for the hosts in `on`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CheckStep {
    #[serde(rename = "type")]
    pub r#type: CheckStepType,
    /// The hosts the step is for.
    pub on: Vec<CheckHost>,
    /// What to do, or what the command's output means.
    #[schema(value_type = Option<String>, required)]
    pub text: Option<&'static str>,
    /// The command to run on the host.
    #[schema(value_type = Option<String>, required)]
    pub command: Option<Cow<'static, str>>,
}

impl CheckStep {
    fn new(r#type: CheckStepType, on: &[CheckHost]) -> Self {
        Self {
            r#type,
            on: on.to_vec(),
            text: None,
            command: None,
        }
    }

    fn text(mut self, text: &'static str) -> Self {
        self.text = Some(text);
        self
    }

    fn run(mut self, command: impl Into<Cow<'static, str>>) -> Self {
        self.command = Some(command.into());
        self
    }
}

/// An error a daemon's log names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, EnumIter, IntoStaticStr)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DaemonLogError {
    ConnectionRefused,
    TimedOut,
    Certificate,
    KeyRejected,
    Dns,
    NotScanopy,
}

/// A log error with its cause and fix.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CheckError {
    #[serde(rename = "type")]
    pub r#type: DaemonLogError,
    /// What the error is called.
    #[schema(value_type = String)]
    pub name: &'static str,
    /// What usually causes it.
    #[schema(value_type = String)]
    pub cause: &'static str,
    /// How to fix it.
    #[schema(value_type = String)]
    pub fix: &'static str,
}

impl DaemonLogError {
    fn explained(self) -> CheckError {
        let (name, cause, fix) = match self {
            Self::ConnectionRefused => (
                "Connection refused",
                "Server not running or wrong URL/port",
                "Check server is running; verify URL and port",
            ),
            Self::TimedOut => (
                "Connection timed out",
                "Firewall blocking outbound traffic or server unreachable",
                "Check firewall allows outbound on {server_port}",
            ),
            Self::Certificate => (
                "TLS / certificate error",
                "Self-signed or untrusted certificate",
                "Enable self-signed certs in the daemon config",
            ),
            Self::KeyRejected => (
                "API key rejected",
                "Key is invalid or was regenerated",
                "Re-run the install command from the wizard",
            ),
            Self::Dns => (
                "DNS resolution failed",
                "Hostname cannot be resolved",
                "Check the server URL hostname and DNS configuration",
            ),
            Self::NotScanopy => (
                "Not a Scanopy server",
                "URL points to the wrong service",
                "Verify the server URL is correct",
            ),
        };
        CheckError {
            r#type: self,
            name,
            cause,
            fix,
        }
    }
}

/// A row of a troubleshooting checklist. Declared in the order the checklists show them.
#[derive(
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
pub enum TroubleshootingCheck {
    /// For a daemon that connects to the server.
    DaemonRunning,
    /// For a daemon the server connects to.
    DaemonListening,
    DaemonFirewall,
    ServerReachesDaemon,
    DaemonReachesServer,
    DaemonLogs,
    ServerEdition,
    ServerKey,
    /// Not for an air-gapped server, which never connects.
    ServerReachesCloud,
    ServerLogs,
}

const EVERY_HOST: &[CheckHost] = &[
    CheckHost::Linux,
    CheckHost::MacOs,
    CheckHost::FreeBsd,
    CheckHost::Windows,
    CheckHost::Docker,
];
const FIREWALL_NOTE: &str = "Firewall configuration varies by platform and provider. Consult your system or network administrator if unsure.";

impl TroubleshootingCheck {
    pub fn steps(self) -> Vec<CheckStep> {
        use CheckHost::*;
        use CheckStepType::*;
        let find_process = || {
            [
                (Docker, "docker ps | grep scanopy"),
                (Linux, "systemctl status scanopy-daemon"),
                (MacOs, "ps aux | grep scanopy-daemon"),
                (FreeBsd, "service scanopy-daemon status"),
                (Windows, "Get-Process scanopy-daemon*"),
            ]
            .map(|(host, command)| CheckStep::new(FindProcess, &[host]).run(command))
        };
        let repair = || {
            [
                CheckStep::new(Restart, EVERY_HOST)
                    .text("If the daemon isn't running, restart it:")
                    .run("{restart_command}"),
                CheckStep::new(Reinstall, EVERY_HOST)
                    .text("If the service doesn't exist, run the install command again."),
            ]
        };
        match self {
            Self::DaemonRunning => find_process().into_iter().chain(repair()).collect(),
            Self::DaemonListening => find_process()
                .into_iter()
                .chain(
                    [
                        (Linux, "ss -tlnp | grep 60073"),
                        (MacOs, "lsof -i :60073"),
                        (FreeBsd, "sockstat -4 -6 -l -p 60073"),
                        (Windows, "netstat -an | findstr 60073"),
                    ]
                    .map(|(host, command)| CheckStep::new(FindPort, &[host]).run(command)),
                )
                .chain(repair())
                .collect(),
            Self::DaemonFirewall | Self::ServerReachesDaemon => Vec::new(),
            Self::DaemonReachesServer => vec![
                CheckStep::new(CallServer, EVERY_HOST)
                    .text("Run this command to test connectivity. If it returns JSON, the server is reachable:")
                    .run("curl -s {server_url}/api/health"),
                CheckStep::new(ResolveServer, EVERY_HOST)
                    .text("If that fails, test DNS resolution. You should see an IP address in the response:")
                    .run("nslookup {server_host}"),
                CheckStep::new(OpenOutbound, EVERY_HOST)
                    .text("If DNS resolves but connectivity still fails, check that your firewall allows outbound traffic on {server_port}."),
            ],
            Self::DaemonLogs => vec![
                CheckStep::new(ReadContainerLog, &[Docker])
                    .text("Via Docker logs:")
                    .run("{log_command}"),
                CheckStep::new(ReadMountedLog, &[Docker])
                    .text("Or on the host via mounted volume:")
                    .run("tail -50 /var/log/scanopy/{daemon_name}.log"),
                CheckStep::new(ReadLog, &[Linux, MacOs, FreeBsd, Windows])
                    .text("Log file: {log_path}")
                    .run("{log_command}"),
                CheckStep::new(ReadCustomLog, &[Linux, MacOs, FreeBsd, Windows])
                    .text("Log file (custom path set): {custom_log_path}")
                    .run("{log_command}"),
                CheckStep::new(ReadJournal, &[Linux])
                    .text("Or via systemd journal:")
                    .run("journalctl -u scanopy-daemon -n 50 --no-pager"),
            ],
            Self::ServerEdition => vec![
                CheckStep::new(ReadEdition, &[Linux, Docker]).run(verify_command()),
                CheckStep::new(ReadEdition, &[Windows, DockerWindows]).run(WINDOWS_VERIFY_COMMAND),
                CheckStep::new(RepairEditionDocker, &[Docker, DockerWindows]).text("\"commercial\" means the key reached the server, and license_problem names what stops it connecting. \"community\" means it didn't: check that .env sits next to the compose file, then run the docker compose up command again. docker compose restart doesn't read a changed .env."),
                CheckStep::new(RepairEditionWindows, &[Windows]).text("\"commercial\" means the key reached the server, and license_problem names what stops it connecting. \"community\" means it didn't: check that C:\\ProgramData\\Scanopy\\server.env holds SCANOPY_LICENSE_KEY, then run Restart-Service scanopy-server."),
                CheckStep::new(RepairEditionLinux, &[Linux]).text("\"commercial\" means the key reached the server, and license_problem names what stops it connecting. \"community\" means it didn't: check that /etc/scanopy/server.env holds SCANOPY_LICENSE_KEY, then run sudo systemctl restart scanopy-server."),
            ],
            Self::ServerKey => vec![
                CheckStep::new(ReadKey, &[Docker, DockerWindows]).run(format!(
                    "docker compose -f {COMPOSE_FILE} exec server printenv SCANOPY_LICENSE_KEY | cut -c1-12"
                )),
                CheckStep::new(ReadKey, &[Windows]).run("Select-String -Path \"$env:ProgramData\\Scanopy\\server.env\" -Pattern '^SCANOPY_LICENSE_KEY=.{12}' | ForEach-Object { $_.Matches.Value }"),
                CheckStep::new(ReadKey, &[Linux]).run("sudo grep -o \"^SCANOPY_LICENSE_KEY=.\\{12\\}\" /etc/scanopy/server.env"),
            ],
            Self::ServerReachesCloud => vec![
                CheckStep::new(CallCloud, &[Linux])
                    .run(format!("curl -sSI -m 10 {CLOUD_BASE_URL}/api/health")),
                // From inside the container: a firewall can block it and not its host.
                CheckStep::new(CallCloud, &[Docker, DockerWindows]).run(format!(
                    "docker compose -f {COMPOSE_FILE} exec server curl -sSI -m 10 {CLOUD_BASE_URL}/api/health"
                )),
                CheckStep::new(CallCloud, &[Windows]).run(format!("Invoke-WebRequest -UseBasicParsing -Method Head -Uri {CLOUD_BASE_URL}/api/health")),
            ],
            Self::ServerLogs => vec![
                CheckStep::new(ReadServerLog, &[Docker, DockerWindows])
                    .run(format!("docker compose -f {COMPOSE_FILE} logs server | grep -i license")),
                CheckStep::new(ReadServerLog, &[Windows]).run("Select-String -Path \"$env:ProgramData\\Scanopy\\server.log\" -Pattern license"),
                CheckStep::new(ReadServerLog, &[Linux])
                    .run("sudo journalctl -u scanopy-server | grep -i license"),
            ],
        }
    }

    /// The checks for a `target` that doesn't answer, or a server that doesn't check in.
    pub fn of(target: InstallTarget) -> impl Iterator<Item = Self> {
        Self::iter().filter(move |check| check.target() == target)
    }

    /// What the check is about.
    pub fn target(self) -> InstallTarget {
        match self {
            Self::DaemonRunning
            | Self::DaemonListening
            | Self::DaemonFirewall
            | Self::ServerReachesDaemon
            | Self::DaemonReachesServer
            | Self::DaemonLogs => InstallTarget::Daemon,
            Self::ServerEdition | Self::ServerKey | Self::ServerReachesCloud | Self::ServerLogs => {
                InstallTarget::Server
            }
        }
    }

    /// The daemon mode the check is for. `None` for a check that fits both, or a server's.
    pub fn daemon_mode(self) -> Option<DaemonMode> {
        match self {
            Self::DaemonRunning | Self::DaemonReachesServer => Some(DaemonMode::DaemonPoll),
            Self::DaemonListening | Self::DaemonFirewall | Self::ServerReachesDaemon => {
                Some(DaemonMode::ServerPoll)
            }
            Self::DaemonLogs
            | Self::ServerEdition
            | Self::ServerKey
            | Self::ServerReachesCloud
            | Self::ServerLogs => None,
        }
    }

    /// A last remark on the check.
    pub fn note(self) -> Option<&'static str> {
        matches!(self, Self::DaemonFirewall | Self::DaemonReachesServer).then_some(FIREWALL_NOTE)
    }

    /// The errors the check can turn up, with their fixes.
    pub fn errors(self) -> Vec<CheckError> {
        match self {
            Self::DaemonLogs => DaemonLogError::iter()
                .map(DaemonLogError::explained)
                .collect(),
            Self::DaemonRunning
            | Self::DaemonListening
            | Self::DaemonFirewall
            | Self::ServerReachesDaemon
            | Self::DaemonReachesServer
            | Self::ServerEdition
            | Self::ServerKey
            | Self::ServerReachesCloud
            | Self::ServerLogs => Vec::new(),
        }
    }
}

impl HasId for TroubleshootingCheck {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for TroubleshootingCheck {
    fn color(&self) -> Color {
        Color::Gray
    }

    fn icon(&self) -> Icon {
        Icon::CircleQuestionMark
    }
}

impl TypeMetadataProvider for TroubleshootingCheck {
    fn name(&self) -> &'static str {
        match self {
            Self::DaemonRunning => "Is the daemon running?",
            Self::DaemonListening => "Is the daemon running and listening?",
            Self::DaemonFirewall => "Firewall / NAT",
            Self::ServerReachesDaemon => "Can the server reach the daemon?",
            Self::DaemonReachesServer => "Can the daemon reach the server?",
            Self::DaemonLogs => "Check daemon logs",
            Self::ServerEdition => "The server runs as the commercial edition",
            Self::ServerKey => "The server has your license key",
            Self::ServerReachesCloud => "The server can reach Scanopy Cloud",
            Self::ServerLogs => "Check the server logs",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::DaemonRunning => {
                "Run this command on the daemon host to check if the process is active:"
            }
            Self::DaemonListening => {
                "Check that the daemon process is running and listening on the configured port:"
            }
            Self::DaemonFirewall => {
                "The server must be able to reach the daemon at {daemon_url}. If behind NAT, configure port forwarding. Ensure the firewall allows inbound connections on the daemon port."
            }
            Self::ServerReachesDaemon => {
                "Use the button below to test if the server can connect to your daemon. The daemon must be reachable from the internet (or the server's network)."
            }
            Self::DaemonReachesServer | Self::ServerEdition => "",
            Self::DaemonLogs => {
                "Daemon logs contain detailed error information. Check the log file or use these commands:"
            }
            Self::ServerKey => {
                "This prints the first 12 characters of the key the server sees. They should match the start of your key."
            }
            Self::ServerReachesCloud => {
                "The server connects over HTTPS to app.scanopy.net on port 443. Run this on the server host:"
            }
            Self::ServerLogs => {
                "Lines about the license in the log say why each connection failed:"
            }
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "target": self.target(),
            "daemon_mode": self.daemon_mode(),
            "steps": self.steps(),
            "note": self.note(),
            "errors": self.errors(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// The `{names}` in `text`. A command's own braces, as in `.{12}` or `{ $_.Matches }`, hold no
    /// name.
    fn slots(text: &str) -> Vec<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}'))
            .map(|(name, _)| name)
            .filter(|name| {
                name.starts_with(|c: char| c.is_ascii_lowercase())
                    && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            })
            .collect()
    }

    /// A slot no reader fills would show its braces, or hide its step for good.
    #[test]
    fn every_slot_is_one_the_readers_fill() {
        let known: Vec<&str> = CheckSlot::iter().map(Into::into).collect();
        for check in TroubleshootingCheck::iter() {
            let steps = check.steps();
            let errors = check.errors();
            let texts = steps
                .iter()
                .flat_map(|s| s.text.into_iter().chain(s.command.as_deref()))
                .chain(errors.iter().flat_map(|e| [e.name, e.cause, e.fix]))
                .chain([check.description()]);
            for slot in texts.flat_map(slots) {
                assert!(known.contains(&slot), "{check:?}: {slot}");
            }
        }
    }

    /// The app keys the steps it shows by their type.
    #[test]
    fn a_check_has_one_step_of_a_type_per_host() {
        for check in TroubleshootingCheck::iter() {
            let steps = check.steps();
            for host in CheckHost::iter() {
                let mut shown = HashSet::new();
                for step in steps.iter().filter(|s| s.on.contains(&host)) {
                    let step = step.r#type;
                    assert!(shown.insert(step), "{check:?} on {host:?}: {step:?}");
                }
            }
        }
    }

    /// Every check that runs something on the host has a command for each host its peers cover,
    /// so nobody opens a check and finds nothing to run.
    #[test]
    fn a_check_with_commands_has_one_for_every_host_it_can_meet() {
        use CheckHost::*;
        for check in TroubleshootingCheck::iter() {
            let steps = check.steps();
            if steps.is_empty() {
                continue;
            }
            let on_server = steps.iter().all(|s| !s.on.contains(&MacOs));
            let hosts: Vec<CheckHost> = CheckHost::iter()
                .filter(|h| match h {
                    MacOs | FreeBsd => !on_server,
                    DockerWindows => on_server,
                    Linux | Windows | Docker => true,
                })
                .collect();
            for host in hosts {
                assert!(
                    steps
                        .iter()
                        .any(|s| s.on.contains(&host) && s.command.is_some()),
                    "{check:?} on {host:?}"
                );
            }
        }
    }
}

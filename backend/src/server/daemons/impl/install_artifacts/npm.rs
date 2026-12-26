//! The `scanopy` CLI through npm: npx downloads and runs it. A daemon or server install then keeps
//! that copy on the host.

use super::*;

/// Runs the CLI through npx. Without `@latest`, npx runs an older copy from its cache. Without
/// `--logs-max=0`, npm writes the command, with the keys and passwords in it, to a log file.
const NPX_CLI: &str = "npx -y --logs-max=0 scanopy@latest";

/// Where a command gets the `scanopy` CLI from.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    strum::EnumIter,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CliSource {
    /// npx runs it from npm. Needs Node.js on the host.
    Npm,
    /// `cli.sh` or `cli.ps1` installs it.
    #[default]
    Script,
}

/// A command that runs the CLI, for each shell.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ShellCommands {
    /// For a terminal on Linux, macOS or FreeBSD.
    pub unix: String,
    /// For PowerShell on Windows.
    pub windows: String,
}

impl CliSource {
    /// How each shell runs the CLI, before its arguments. The Unix CLI runs itself again through
    /// sudo for the commands that need root.
    pub fn cli(self) -> ShellCommands {
        match self {
            Self::Npm => ShellCommands {
                unix: NPX_CLI.to_string(),
                // PowerShell runs npm's `npx.ps1`, which the default policy on Windows 10 and 11
                // blocks. The setting ends with the PowerShell window.
                windows: format!("Set-ExecutionPolicy Bypass -Scope Process -Force; {NPX_CLI}"),
            },
            Self::Script => ShellCommands {
                unix: "scanopy".to_string(),
                windows: WINDOWS_CLI.to_string(),
            },
        }
    }
}

impl ShellCommands {
    /// The CLI through npx, with the arguments quoted for each shell.
    pub(crate) fn npm(unix_args: &str, windows_args: &str) -> Self {
        let cli = CliSource::Npm.cli();
        Self {
            unix: format!("{} {unix_args}", cli.unix),
            windows: format!("{} {windows_args}", cli.windows),
        }
    }

    pub(super) fn for_os(&self, os: DaemonOs) -> &str {
        match os {
            DaemonOs::Linux | DaemonOs::MacOS | DaemonOs::FreeBsd => &self.unix,
            DaemonOs::Windows => &self.windows,
        }
    }
}

impl DownloadSource {
    /// Runs `scanopy daemon install` through npx, with the flags quoted for each shell.
    pub(super) fn npm_install(self, unix_flags: &str, windows_flags: &str) -> ShellCommands {
        let install = self.daemon_args("install");
        ShellCommands::npm(
            &format!("{install} {unix_flags}"),
            &format!("{install} {windows_flags}"),
        )
    }
}

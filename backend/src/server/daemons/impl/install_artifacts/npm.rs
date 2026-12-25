//! The `scanopy` CLI through npm: npx downloads and runs it, and leaves no `scanopy` command on the
//! host.

use super::*;

/// Runs the CLI through npx. Without `@latest`, npx runs an older copy from its cache. Without
/// `--logs-max=0`, npm writes the command, with the keys and passwords in it, to a log file.
macro_rules! npx_cli {
    () => {
        "npx -y --logs-max=0 scanopy@latest"
    };
}
pub(crate) const NPX_CLI: &str = npx_cli!();
/// PowerShell runs npm's `npx.ps1`, which the default policy on Windows 10 and 11 blocks. The
/// setting ends with the PowerShell window.
const NPX_CLI_POWERSHELL: &str = concat!(
    "Set-ExecutionPolicy Bypass -Scope Process -Force; ",
    npx_cli!()
);

/// Where a command gets the `scanopy` CLI from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CliSource {
    /// npx runs it from npm. Needs Node.js on the host.
    Npm,
    /// `cli.sh` or `cli.ps1` installs it.
    #[default]
    Script,
}

/// A command that runs the CLI through npx, for each shell.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NpmCommands {
    /// For a terminal on Linux, macOS or FreeBSD.
    pub unix: String,
    /// For PowerShell on Windows.
    pub windows: String,
}

impl NpmCommands {
    /// How each shell runs the CLI, before its arguments.
    pub fn cli() -> Self {
        Self {
            unix: NPX_CLI.to_string(),
            windows: NPX_CLI_POWERSHELL.to_string(),
        }
    }

    /// `scanopy` with the arguments quoted for each shell.
    pub(crate) fn new(unix_args: &str, windows_args: &str) -> Self {
        let cli = Self::cli();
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
    pub(super) fn npm_install(self, unix_flags: &str, windows_flags: &str) -> NpmCommands {
        let install = self.daemon_args("install");
        NpmCommands::new(
            &format!("{install} {unix_flags}"),
            &format!("{install} {windows_flags}"),
        )
    }
}

//! The command that connects an AI agent on the user's machine: it installs the `scanopy` CLI, which
//! saves the key, adds `scanopy mcp` to the agent and can start it on a setup.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::installer::report::InstallTarget;
use crate::server::daemons::r#impl::install_artifacts::{DownloadSource, WINDOWS_CLI};
use crate::server::license::install_artifacts::{quote_bash, quote_powershell};
use crate::server::license::service::CLOUD_BASE_URL;

/// The command that connects an AI agent on a machine, with the key in it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpInstallCommands {
    /// For a terminal on Linux, macOS or FreeBSD.
    pub unix: String,
    /// For PowerShell on Windows. It asks for administrator rights itself, for the CLI only.
    pub windows: String,
}

impl McpInstallCommands {
    pub fn new(
        source: DownloadSource,
        server_url: &str,
        key: &str,
        set_up: Option<InstallTarget>,
    ) -> Self {
        let set_up = set_up.map_or_else(String::new, |target| {
            format!(" --set-up {}", <&str>::from(target))
        });
        let install = |quote: fn(&str) -> String| {
            let server = if server_url.trim_end_matches('/') == CLOUD_BASE_URL {
                String::new()
            } else {
                format!(" --server-url {}", quote(server_url))
            };
            format!("mcp install{server} --key {}{set_up}", quote(key))
        };
        Self {
            unix: format!(
                "{} && scanopy {}",
                source.unix_cli_bootstrap(),
                install(quote_bash)
            ),
            windows: windows(source, &install(quote_powershell)),
        }
    }
}

/// The CLI goes to Program Files, so its install asks for administrator rights. What follows runs as
/// the user, whose settings and AI agent it is for. That window closes when the install ends, so a
/// failure waits there to be read.
fn windows(source: DownloadSource, install: &str) -> String {
    let elevated = format!(
        "try {{ {}; exit 0 }} catch {{ Write-Host $_ -ForegroundColor Red; Read-Host 'Press Enter to close'; exit 1 }}",
        source.windows_cli_bootstrap()
    );
    let arguments = quote_powershell(&format!(
        "-NoProfile -ExecutionPolicy Bypass -Command {elevated}"
    ));
    format!(
        "$cli = $null; try {{ $cli = Start-Process powershell -Verb RunAs -Wait -PassThru -ArgumentList {arguments} }} catch {{ }}; if ($cli.ExitCode -eq 0) {{ {WINDOWS_CLI} {install} }} else {{ Write-Host 'The Scanopy CLI was not installed, so nothing was set up. Paste the command again and choose Yes when Windows asks for permission.' }}"
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::installer::mcp::{McpArgs, McpCommand};
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        mcp: McpArgs,
    }

    /// The arguments a shell passes to `scanopy mcp` for `command`, as the CLI reads them.
    fn read(command: &str) -> (Option<String>, Option<String>, Option<InstallTarget>) {
        let (_, args) = command.split_once("&& scanopy mcp ").unwrap();
        let script = format!("printf '%s\\n' {args}");
        let output = std::process::Command::new("sh")
            .args(["-c", &script])
            .output()
            .unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        let cli = Cli::parse_from(std::iter::once("mcp").chain(output.lines()));
        let Some(McpCommand::Install(args)) = cli.mcp.command else {
            panic!("{command}");
        };
        (args.key, args.server_url, args.set_up)
    }

    #[test]
    fn the_cli_reads_back_what_the_command_was_made_for() {
        let key = Some("scp_m_test".to_string());
        for url in ["https://scanopy.example", "http://a'b; touch $HOME `id`"] {
            let command = |url, set_up| {
                McpInstallCommands::new(DownloadSource::Scarf, url, "scp_m_test", set_up).unix
            };
            assert_eq!(
                read(&command(url, Some(InstallTarget::Daemon))),
                (
                    key.clone(),
                    Some(url.to_string()),
                    Some(InstallTarget::Daemon)
                )
            );
            assert_eq!(
                read(&command(CLOUD_BASE_URL, None)),
                (key.clone(), None, None)
            );
        }
    }
}

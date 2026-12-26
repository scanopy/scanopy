//! The command that connects an AI agent on the user's machine: it installs the `scanopy` CLI, which
//! saves the key, adds `scanopy mcp` to the agent and can start it on a setup.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::installer::report::SetupTarget;
use crate::server::daemons::r#impl::install_artifacts::{
    DownloadSource, ShellCommands, WINDOWS_CLI,
};
use crate::server::license::install_artifacts::{quote_bash, quote_powershell};
use crate::server::license::service::CLOUD_BASE_URL;
use crate::server::shared::api_key_common::MCP_PATH;

/// The command that connects an AI agent on a machine, with the key in it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpInstallCommands {
    /// For a terminal on Linux, macOS or FreeBSD.
    pub unix: String,
    /// For PowerShell on Windows, opened as administrator: the CLI goes to Program Files.
    pub windows: String,
    /// The same with the CLI from npm in place of its install script.
    pub npm: ShellCommands,
    /// The address of the MCP server, for an agent that connects with the key and without the CLI.
    pub url: String,
}

impl McpInstallCommands {
    pub fn new(
        source: DownloadSource,
        server_url: &str,
        key: &str,
        set_up: Option<SetupTarget>,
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
            windows: format!(
                "{}; {WINDOWS_CLI} {}",
                source.windows_cli_bootstrap(),
                install(quote_powershell)
            ),
            npm: ShellCommands::npm(&install(quote_bash), &install(quote_powershell)),
            url: format!("{}{MCP_PATH}", server_url.trim_end_matches('/')),
        }
    }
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
    fn read(command: &str) -> (Option<String>, Option<url::Url>, Option<SetupTarget>) {
        let (_, args) = command.rsplit_once(" mcp ").unwrap();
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
        for url in [
            "https://scanopy.example",
            "http://scanopy.example/a'b; touch $HOME `id`",
        ] {
            let command = |url, set_up| {
                McpInstallCommands::new(DownloadSource::Scarf, url, "scp_m_test", set_up).unix
            };
            assert_eq!(
                read(&command(url, Some(SetupTarget::Daemon))),
                (
                    key.clone(),
                    Some(url.parse().unwrap()),
                    Some(SetupTarget::Daemon)
                )
            );
            assert_eq!(
                read(&command(CLOUD_BASE_URL, None)),
                (key.clone(), None, None)
            );
        }
    }

    /// A URL without a quote in it is quoted the same way for PowerShell and for a shell.
    #[test]
    fn every_command_asks_for_the_same() {
        let url = "https://scanopy.example/a b";
        let set_up = Some(SetupTarget::Server);
        for source in [DownloadSource::Scarf, DownloadSource::Github] {
            let commands = McpInstallCommands::new(source, url, "scp_m_test", set_up);
            let asked = read(&commands.unix);
            assert_eq!(read(&commands.windows), asked);
            assert_eq!(read(&commands.npm.unix), asked);
            assert_eq!(read(&commands.npm.windows), asked);
        }
    }
}

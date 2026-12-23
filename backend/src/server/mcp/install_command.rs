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
    /// For PowerShell on Windows, as an administrator.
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
            windows: format!(
                "{}; {WINDOWS_CLI} {}",
                source.windows_cli_bootstrap(),
                install(quote_powershell)
            ),
        }
    }
}

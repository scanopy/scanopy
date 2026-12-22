//! The command that connects the AI agents on the user's machine: it installs the `scanopy` CLI, then
//! saves the key and adds `scanopy mcp` to each agent found there.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::server::daemons::r#impl::install_artifacts::{DownloadSource, WINDOWS_CLI};
use crate::server::license::install_artifacts::{quote_bash, quote_powershell};

/// The command that adds Scanopy to the AI agents on a machine, with the key in it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpInstallCommands {
    /// For a terminal on Linux, macOS or FreeBSD.
    pub unix: String,
    /// For PowerShell on Windows, as an administrator.
    pub windows: String,
}

impl McpInstallCommands {
    /// The key goes in on standard input, so it isn't in the arguments other users of the machine
    /// can list.
    pub fn new(source: DownloadSource, server_url: &str, key: &str) -> Self {
        // An http server is one the user already signs in to unencrypted.
        let http = if server_url.starts_with("http://") {
            " --allow-insecure-http"
        } else {
            ""
        };
        Self {
            unix: format!(
                "{} && printf %s {} | scanopy mcp install --server-url {}{http} --key-file -",
                source.unix_cli_bootstrap(),
                quote_bash(key),
                quote_bash(server_url),
            ),
            windows: format!(
                "{}; {} | {WINDOWS_CLI} mcp install --server-url {}{http} --key-file -",
                source.windows_cli_bootstrap(),
                quote_powershell(key),
                quote_powershell(server_url),
            ),
        }
    }
}

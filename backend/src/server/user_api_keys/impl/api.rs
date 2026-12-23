use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::installer::report::InstallTarget;
use crate::server::mcp::install_command::McpInstallCommands;
use crate::server::user_api_keys::r#impl::base::UserApiKey;

/// A key to create.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateUserApiKeyRequest {
    #[serde(flatten)]
    pub api_key: UserApiKey,
    /// For an MCP key, what `mcp_install` starts the AI agent on. Unset only connects the agent.
    #[serde(default)]
    pub set_up: Option<InstallTarget>,
}

/// Response for user API key creation/rotation
/// Contains the full API key record plus the plaintext key (shown only once)
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserApiKeyResponse {
    /// The stored key record.
    pub api_key: UserApiKey,
    /// The plaintext API key - only returned once during creation or rotation
    #[schema(format = "password", read_only)]
    pub key: String,
    /// For an MCP key, the command that connects the AI agents on a machine with it.
    pub mcp_install: Option<McpInstallCommands>,
}

//! `scanopy mcp`: the MCP server an AI client starts on the user's machine. It forwards each call
//! to the Scanopy server's `/mcp` with the key `scanopy mcp install` saved, so the client's own
//! configuration holds no key.

mod connection;
mod fix;
mod install;
mod proxy;
mod setup;

pub(crate) use connection::Connection;

use clap::{Args, Subcommand};

#[derive(Args)]
pub struct McpArgs {
    #[command(subcommand)]
    pub command: Option<McpCommand>,
}

#[derive(Subcommand)]
pub enum McpCommand {
    /// Save an MCP key on this machine and add Scanopy to your AI clients.
    Install(install::McpInstallArgs),
}

pub async fn run(args: McpArgs) -> anyhow::Result<()> {
    match args.command {
        Some(McpCommand::Install(args)) => install::run(args).await,
        None => proxy::run().await,
    }
}

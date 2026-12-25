//! Installing Scanopy daemons and servers, and reporting how far an install got.
//!
//! Shared by the `scanopy` installer CLI, the daemon and server binaries' own `install`
//! subcommands, and the server handlers that store install reports. Nothing here is specific to
//! the server or the daemon, which is why it sits beside both.

pub mod bundle;
pub mod checks;
pub mod cli;
pub mod daemon;
pub mod data_folder;
pub mod diagnostics;
pub mod download;
pub mod key_file;
pub mod mcp;
pub mod network;
pub mod preflight;
pub mod report;
pub mod runner;
pub mod server;
pub mod service_manager;
#[cfg(unix)]
pub mod sudo;

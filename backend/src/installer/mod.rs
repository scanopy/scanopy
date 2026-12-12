//! Installing Scanopy daemons and servers, and reporting how far an install got.
//!
//! Shared by the `scanopy` installer CLI, the daemon and server binaries' own `install`
//! subcommands, and the server handlers that store install reports. Nothing here is specific to
//! the server or the daemon, which is why it sits beside both.

pub mod network;
pub mod report;

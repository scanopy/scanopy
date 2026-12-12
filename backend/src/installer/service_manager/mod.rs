//! System service registration for the daemon and the server: systemd on Linux, launchd on
//! macOS, rc.d on FreeBSD and OpenBSD, and the Service Control Manager on Windows.
//!
//! Every platform module exposes the same functions, and the one for this OS is re-exported here,
//! so callers never branch on the OS.

#[cfg(not(windows))]
use anyhow::{Context, Result};

#[cfg(any(target_os = "freebsd", target_os = "openbsd"))]
mod bsd;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_family = "windows")]
mod windows;
pub mod windows_scm;

#[cfg(any(target_os = "freebsd", target_os = "openbsd"))]
use bsd as platform;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_family = "windows")]
use windows as platform;

pub use platform::{
    default_bin_dir, deregister_service, elevation_hint, is_elevated, register_service,
    restart_service,
};

/// Identity and paths for a system service. The service runs
/// `{bin_path} --config-dir {config_dir} --log-file {log_file}` and reads all other settings
/// (including secrets, and its own name) from `config.json`. The explicit `--config-dir`/`--log-file`
/// are what let the service (running under a different profile than the installer) find the config
/// and logs the installer wrote, without depending on the runtime `$HOME`/`%APPDATA%`.
pub struct ServiceSpec {
    /// Service/unit identifier, e.g. `scanopy-daemon` or `scanopy-daemon-2`.
    pub service_id: String,
    /// Human-readable display name.
    pub display_name: String,
    /// The launchd job label (reverse-DNS), used on macOS only.
    pub launchd_label: String,
    /// Installed binary path the service should execute.
    pub bin_path: std::path::PathBuf,
    /// System config directory to bake into the launch command (`--config-dir`).
    pub config_dir: std::path::PathBuf,
    /// System log file to bake into the launch command (`--log-file`).
    pub log_file: std::path::PathBuf,
}

/// The current command line, re-quoted well enough to paste after `sudo`.
pub fn current_invocation() -> String {
    std::env::args()
        .map(|a| {
            if a.is_empty() || a.contains(char::is_whitespace) {
                format!("\"{a}\"")
            } else {
                a
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Run a command and fail if it exits non-zero. Shared by the Linux, macOS and BSD modules;
/// Windows registers through [`windows_scm`].
#[cfg(not(windows))]
fn run(cmd: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(cmd)
        .args(args)
        .status()
        .with_context(|| format!("Failed to execute `{cmd}`"))?;
    if !status.success() {
        anyhow::bail!("`{cmd} {}` failed ({status})", args.join(" "));
    }
    Ok(())
}

/// Whether this platform has the service manager the install registers with.
pub fn service_manager_present() -> bool {
    platform::service_manager_present()
}

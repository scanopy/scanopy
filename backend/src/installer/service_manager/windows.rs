//! Windows service registration via the Service Control Manager. The `sc.exe` calls are shared
//! with the server's own `install` command, in `installer::service_manager::windows_scm`.

use anyhow::Result;
use std::path::PathBuf;

use super::ServiceSpec;
use crate::installer::service_manager::windows_scm::{self, WindowsService};

pub use windows_scm::is_elevated;

pub fn elevation_hint() -> String {
    format!(
        "This command must be run as Administrator. Re-open your terminal with \
         \"Run as administrator\" and re-run:\n  {}",
        super::current_invocation()
    )
}

pub fn default_bin_dir() -> PathBuf {
    windows_scm::program_files_dir()
}

pub fn register_service(spec: &ServiceSpec) -> Result<()> {
    // The service reads secrets from config.json. It runs as LocalSystem (a different profile than
    // the installing user), so --config-dir/--log-file point it at the system paths the installer
    // wrote — %APPDATA% would otherwise resolve to LocalSystem's profile, not the user's.
    // `--service` tells the launched binary the SCM started it, so it runs under the service
    // control dispatcher (reports RUNNING/STOPPED) instead of as a plain console process — without
    // it, `sc start` times out with error 1053.
    windows_scm::register_service(&WindowsService {
        id: &spec.service_id,
        display_name: &spec.display_name,
        command_line: format!(
            "\"{}\" --service --config-dir \"{}\" --log-file \"{}\"",
            spec.bin_path.display(),
            spec.config_dir.display(),
            spec.log_file.display(),
        ),
        depends_on: None,
    })
}

/// Stop the service, wait until the SCM reports it stopped, then start it.
pub fn restart_service(spec: &ServiceSpec) -> Result<()> {
    windows_scm::restart_service(&spec.service_id)
}

/// Returns whether the service existed before removal. Stop/delete are best-effort (idempotent).
pub fn deregister_service(spec: &ServiceSpec) -> Result<bool> {
    windows_scm::deregister_service(&spec.service_id)
}

/// The Service Control Manager runs on every Windows.
pub fn service_manager_present() -> bool {
    true
}

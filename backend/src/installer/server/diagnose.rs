//! `scanopy server diagnose`: what this host recorded about its Scanopy server, saved for a bug
//! report.

use std::process::Command;

use crate::installer::diagnostics::Diagnostics;
use crate::installer::report::InstallTarget;
use crate::server::launch::SERVICE_ID;

/// Save the server's service record and logs, its containers' logs, and its integrated daemon's.
pub async fn run_diagnose() -> anyhow::Result<()> {
    let mut diagnostics = Diagnostics::new(InstallTarget::Server);
    add_server(&mut diagnostics);
    diagnostics.save_and_print(&[]);
    Ok(())
}

/// Add the records of every way a server can run here: its system service and that service's
/// log, the containers of a Compose install, and the integrated daemon.
pub(super) fn add_server(diagnostics: &mut Diagnostics) {
    diagnostics.service(SERVICE_ID, SERVICE_ID);
    #[allow(clippy::disallowed_methods, reason = "A variable of the host")]
    if cfg!(windows)
        && let Some(data) = std::env::var_os("ProgramData")
    {
        let log = std::path::Path::new(&data)
            .join("Scanopy")
            .join("server.log");
        diagnostics.log(&log, 0);
    }
    for container in scanopy_containers() {
        diagnostics.command(
            &format!("docker logs {container}"),
            "docker",
            &["logs".into(), "--tail".into(), "200".into(), container],
        );
    }
    if let Some(daemon) = crate::installer::daemon::integrated_daemon() {
        crate::installer::daemon::diagnose::add_slot(diagnostics, &daemon.slot);
    }
}

/// The names of this host's Scanopy containers, running or stopped. None when Docker isn't here.
fn scanopy_containers() -> Vec<String> {
    let Ok(out) = Command::new("docker")
        .args([
            "ps",
            "-a",
            "--filter",
            "name=scanopy",
            "--format",
            "{{.Names}}",
        ])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

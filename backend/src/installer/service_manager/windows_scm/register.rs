//! Service registration through `sc.exe`.

use anyhow::{Context, Result};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::WindowsService;

/// `net session` succeeds only for administrators, a dependency-free elevation probe.
pub fn is_elevated() -> bool {
    Command::new("net")
        .args(["session"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Runs `sc` with `args`, ignoring the result and its output.
fn sc_quietly(args: &[&str]) {
    let _ = Command::new("sc")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Runs `sc` with `args`, failing when it exits non-zero.
fn sc(args: &[&str]) -> Result<()> {
    let status = Command::new("sc")
        .args(args)
        .status()
        .context("Failed to execute `sc`")?;
    if !status.success() {
        anyhow::bail!("`sc {}` failed ({status})", args.join(" "));
    }
    Ok(())
}

/// Whether a service with this id is registered.
fn service_exists(id: &str) -> bool {
    Command::new("sc")
        .args(["query", id])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Registers `service` to start at boot and restart after a crash, then starts it. Running the
/// install again updates the existing registration in place and restarts the service on the new
/// binary. Deleting and recreating it instead fails with 1072 (marked for deletion) while the
/// old service is still running, because `sc delete` only removes it once its process exits.
pub fn register_service(service: &WindowsService) -> Result<()> {
    let exists = service_exists(service.id);

    // `sc create` and `sc config` require a space after each `key=`, so the value is a separate
    // argument.
    let mut register = vec![
        if exists { "config" } else { "create" },
        service.id,
        "binPath=",
        &service.command_line,
        "start=",
        "auto",
        "DisplayName=",
        service.display_name,
    ];
    match service.depends_on {
        Some(depends_on) => register.extend(["depend=", depends_on]),
        // `/` clears a dependency an earlier registration set.
        None if exists => register.extend(["depend=", "/"]),
        None => {}
    }
    sc(&register)?;
    // Restart the service 10s after it exits without reporting STOPPED. The daemon exits that way
    // when a scan wedges its discovery runtime, and the restart is how it recovers.
    sc(&[
        "failure",
        service.id,
        "reset=",
        "86400",
        "actions=",
        "restart/10000",
    ])?;
    if exists {
        restart_service(service.id)
    } else {
        sc(&["start", service.id])
    }
}

/// How long [`restart_service`] waits for the service to report STOPPED.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_POLL: Duration = Duration::from_millis(500);

/// Stop the service, wait until the SCM reports it stopped, then start it. `sc stop` returns
/// before the service has stopped, and `sc start` on a service still stopping fails, so the wait
/// is what makes this a restart.
pub fn restart_service(id: &str) -> Result<()> {
    // Fails harmlessly when the service is already stopped; a missing service fails `sc start`.
    sc_quietly(&["stop", id]);

    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        let query = Command::new("sc")
            .args(["query", id])
            .output()
            .context("Failed to execute `sc query`")?;
        if String::from_utf8_lossy(&query.stdout).contains("STOPPED") || !query.status.success() {
            break;
        }
        if Instant::now() >= deadline {
            anyhow::bail!(
                "Service '{id}' did not stop within {} seconds",
                STOP_TIMEOUT.as_secs()
            );
        }
        std::thread::sleep(STOP_POLL);
    }

    sc(&["start", id])
}

/// Returns whether the service existed before removal. Stop and delete are best-effort.
pub fn deregister_service(id: &str) -> Result<bool> {
    let existed = service_exists(id);

    sc_quietly(&["stop", id]);
    sc_quietly(&["delete", id]);

    Ok(existed)
}

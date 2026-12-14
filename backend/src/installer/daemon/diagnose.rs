//! `scanopy daemon diagnose`: what this host recorded about its daemons, saved for a bug report.

use super::*;
use crate::installer::diagnostics::Diagnostics;
use crate::installer::report::InstallTarget;

/// Save the log and service record of the daemon `instance` names, or of every daemon on this
/// host, into one diagnostics file.
pub async fn run_diagnose(instance: Option<String>) -> Result<()> {
    let installed = installed_daemons();
    let chosen: Vec<&Installed> = installed
        .iter()
        .filter(|i| {
            instance
                .as_deref()
                .is_none_or(|selector| i.matches(selector))
        })
        .collect();
    if chosen.is_empty() {
        match instance {
            Some(selector) => anyhow::bail!(
                "No daemon matching '{selector}' is installed here. Run `scanopy daemon list` to see them."
            ),
            None => println!("No Scanopy daemon is installed here, so this saves only the host."),
        }
    }
    let mut diagnostics = Diagnostics::new(InstallTarget::Daemon);
    for daemon in &chosen {
        add_slot(&mut diagnostics, &daemon.slot);
    }
    let keys: Vec<&str> = installed
        .iter()
        .filter_map(|i| i.api_key.as_deref())
        .collect();
    diagnostics.save_and_print(&keys);
    Ok(())
}

/// Add the log and service record of the daemon installed in `slot`.
fn add_slot(diagnostics: &mut Diagnostics, slot: &str) {
    let spec = system_service_spec(slot);
    diagnostics.log(&spec.log_file, 0);
    diagnostics.service(&spec.service_id, &spec.launchd_label);
}

/// Add every installed daemon `selector` names. A server's diagnostics add its integrated daemon
/// this way, by the name its install gave it.
pub(crate) fn add_matching(diagnostics: &mut Diagnostics, selector: &str) {
    for daemon in installed_daemons().iter().filter(|i| i.matches(selector)) {
        add_slot(diagnostics, &daemon.slot);
    }
}

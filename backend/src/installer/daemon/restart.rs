//! `scanopy-daemon restart`: restart one installed daemon's service, so it runs whatever binary is
//! now on disk.

use super::*;

pub(super) fn run_restart(args: RestartArgs) -> Result<()> {
    require_elevation("restart")?;
    crate::installer::data_folder::limit_data_folder()?;

    let installed = installed_daemons();
    let target = &installed[installed_target(&installed, args.instance.as_deref())?];
    let spec = system_service_spec(&target.slot);
    platform::restart_service(&spec)
        .with_context(|| format!("Failed to restart service '{}'", spec.service_id))?;
    println!(
        "Restarted service '{}' ({}).",
        spec.service_id,
        target.label()
    );

    // On Windows the upgrade command renames the running binary aside before moving the new one
    // in. Clear those copies once nothing runs them; another daemon still on the old image keeps
    // its copy until it restarts too.
    remove_retired_binaries(&spec.bin_path);
    Ok(())
}

//! `scanopy daemon upgrade`: download the latest daemon binary, put it in place, and restart the
//! daemons that run it.

use super::*;
use crate::installer::daemon::install::daemon_asset;
use crate::installer::download::ReleaseSource;

pub async fn run_upgrade(instance: Option<String>, source: ReleaseSource) -> Result<()> {
    require_elevation("upgrade")?;

    if installed_daemons().is_empty() {
        anyhow::bail!(
            "No Scanopy daemons are installed on this host. Run `{}` instead.",
            crate::installer::cli::command("daemon install")
        );
    }
    if crate::installer::cli::runs_through_npx() {
        crate::installer::cli::keep_npx_copy().await;
    }
    let asset = daemon_asset().map_err(|e| anyhow::anyhow!("{e}"))?;
    let dir = tempfile::tempdir().context("Failed to create a download folder")?;
    println!("==> Downloading {asset}");
    let binary = source
        .fetch(&asset, dir.path())
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    upgrade_from(&binary, instance.as_deref())
}

/// Put `binary` in place and restart the daemons that run it: the one `instance` names, or all of
/// them. An air-gapped server's upgrade passes the daemon binary from its copied folder.
pub(crate) fn upgrade_from(binary: &std::path::Path, instance: Option<&str>) -> Result<()> {
    crate::installer::data_folder::limit_data_folder()?;
    let installed = installed_daemons();
    // Every daemon on a host runs the one binary, so without a selector they all restart onto it.
    let targets: Vec<&Installed> = match instance {
        Some(selector) => vec![&installed[installed_target(&installed, Some(selector))?]],
        None => installed.iter().collect(),
    };
    let dest = platform::default_bin_dir().join(BINARY_FILE_NAME);
    place_binary_from(binary, &dest)?;

    for target in targets {
        let spec = system_service_spec(&target.slot);
        platform::restart_service(&spec)
            .with_context(|| format!("Failed to restart service '{}'", spec.service_id))?;
        println!("Restarted '{}' on the new binary.", target.label());
    }
    remove_retired_binaries(&dest);
    Ok(())
}

//! `scanopy daemon upgrade`: download the latest daemon binary, put it in place, and restart the
//! daemons that run it.

use super::*;
use crate::installer::daemon::install::daemon_asset;
use crate::installer::download::ReleaseSource;

pub async fn run_upgrade(instance: Option<String>, source: ReleaseSource) -> Result<()> {
    require_elevation("upgrade")?;

    let installed = installed_daemons();
    if installed.is_empty() {
        anyhow::bail!(
            "No Scanopy daemons are installed on this host. Run `scanopy daemon install` instead."
        );
    }
    // Every daemon on a host runs the one binary, so without a selector they all restart onto it.
    let targets: Vec<&Installed> = match instance.as_deref() {
        Some(selector) => vec![restart::restart_target(&installed, Some(selector))?],
        None => installed.iter().collect(),
    };

    let asset = daemon_asset().map_err(|e| anyhow::anyhow!("{e}"))?;
    let dir = tempfile::tempdir().context("Failed to create a download folder")?;
    println!("==> Downloading {asset}");
    let binary = source
        .fetch(&asset, dir.path())
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let dest = platform::default_bin_dir().join(BINARY_FILE_NAME);
    place_binary_from(&binary, &dest)?;

    for target in targets {
        let spec = system_service_spec(&target.slot);
        platform::restart_service(&spec)
            .with_context(|| format!("Failed to restart service '{}'", spec.service_id))?;
        println!("Restarted '{}' on the new binary.", target.label());
    }
    remove_retired_binaries(&dest);
    Ok(())
}

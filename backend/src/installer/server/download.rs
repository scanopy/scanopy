//! `scanopy server download`: on a machine with internet access, fetch an air-gapped server's
//! setup from Scanopy Cloud with its license key, and everything it installs from, into a
//! `scanopy` folder with the setup in `settings.json`. The server then installs from the copied
//! folder with `scanopy server install --release-dir .`.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use clap::Args;

use crate::installer::preflight::DockerState;
use crate::installer::runner::StepError;
use crate::server::daemons::r#impl::install_artifacts::DownloadSource;
use crate::server::license::install_artifacts::{
    InstallMethod, ServerInstallValues, ServerOs, daemon_bundle_script, render_server_install,
};
use crate::server::license::service::CLOUD_BASE_URL;

/// The folder the download step fills, which is copied to the server.
pub const DOWNLOAD_DIR: &str = "scanopy";
/// The setup the download step writes into the folder, which the install reads.
pub const SETTINGS_FILE: &str = "settings.json";

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct ServerDownloadArgs {
    /// The air-gapped license key from Settings > License in Scanopy Cloud.
    #[arg(long)]
    pub license_key: String,
    /// Download for the non-production server set up in Scanopy Cloud.
    #[arg(long)]
    pub non_production: bool,
    /// Download the Docker Compose file and images instead of the server binary.
    #[arg(long)]
    pub docker: bool,
    /// Fetch the setup from this Scanopy Cloud in place of app.scanopy.net.
    #[arg(long, hide = true)]
    pub license_server_url: Option<String>,
    /// Download from GitHub only, skipping get.scanopy.net.
    #[arg(long)]
    pub no_download_gateway: bool,
}

impl ServerDownloadArgs {
    /// The command's flags, each value quoted by `quote`.
    ///
    /// Exhaustive destructure (no `..`): a new flag fails to compile until it is rendered.
    pub fn render_flags(&self, quote: impl Fn(&str) -> String) -> String {
        let Self {
            license_key,
            non_production,
            docker,
            license_server_url,
            no_download_gateway,
        } = self;
        let mut flags = vec![format!("--license-key {}", quote(license_key))];
        let switches = [
            (*non_production, "--non-production"),
            (*docker, "--docker"),
            (*no_download_gateway, "--no-download-gateway"),
        ];
        flags.extend(
            switches
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, flag)| flag.to_string()),
        );
        if let Some(url) = license_server_url {
            flags.push(format!("--license-server-url {}", quote(url)));
        }
        flags.join(" ")
    }
}

/// Download an air-gapped server's files: `scanopy server download`.
pub async fn run_download(args: ServerDownloadArgs) -> Result<()> {
    // Every download saves the daemon images into the bundle, so it needs Docker. Checked first,
    // before anything is fetched.
    if let Some(failure) = DockerState::probe_engine().failure() {
        bail!(crate::installer::runner::failure_line(&StepError::new(
            failure,
            "the download saves Docker images, so it runs only where Docker does".to_string(),
        )));
    }
    let cloud = args.license_server_url.as_deref().unwrap_or(CLOUD_BASE_URL);
    println!("Fetching the server setup from Scanopy Cloud");
    let settings = super::fetch_setup(cloud, args.license_key.trim(), args.non_production)
        .await
        .map_err(|e| anyhow::anyhow!(crate::installer::runner::failure_line(&e)))?
        .settings;
    if !settings.air_gapped {
        bail!("this setup installs online. Run the install command on the server instead.");
    }
    if (settings.os == ServerOs::Windows) != cfg!(windows) {
        bail!(
            "the download for a {} server runs on {}, where its script's shell is",
            if settings.os == ServerOs::Windows {
                "Windows"
            } else {
                "Linux"
            },
            if settings.os == ServerOs::Windows {
                "Windows"
            } else {
                "Linux or macOS"
            },
        );
    }
    let source = if args.no_download_gateway || settings.disable_download_gateway {
        DownloadSource::Github
    } else {
        DownloadSource::Scarf
    };
    let method = InstallMethod::from_docker(args.docker);
    let scripts = render_server_install(
        &settings,
        source,
        None,
        &ServerInstallValues::placeholders(),
    );
    let prepare = scripts
        .command(method)
        .and_then(|command| command.prepare.clone())
        .context("this server's operating system offers no install by this method")?;
    run_script(&prepare, Path::new("."))?;

    // The daemon for every platform, which the server offers daemon hosts on its network.
    let dir = Path::new(DOWNLOAD_DIR);
    run_script(&daemon_bundle_script(settings.os), dir)?;
    std::fs::write(
        dir.join(SETTINGS_FILE),
        serde_json::to_vec_pretty(&settings)?,
    )
    .with_context(|| format!("couldn't write {}", dir.join(SETTINGS_FILE).display()))?;
    println!(
        "Downloaded the server's files into {DOWNLOAD_DIR}. Copy that folder to the server, then run the install command inside it."
    );
    Ok(())
}

/// Runs `script`, already wrapped for this platform's shell, in `dir`.
fn run_script(script: &str, dir: &Path) -> Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        command
    } else {
        let mut command = Command::new("bash");
        command.args(["-c", script]);
        command
    };
    let status = command.current_dir(dir).status()?;
    if !status.success() {
        bail!("the download stopped ({status}); its output is above");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: ServerDownloadArgs,
    }

    #[test]
    fn the_rendered_download_command_parses_back_to_the_same_args() {
        let args = ServerDownloadArgs {
            license_key: "key".to_string(),
            non_production: true,
            docker: true,
            license_server_url: Some("https://dev.example.com".to_string()),
            no_download_gateway: true,
        };
        let line = format!("scanopy {}", args.render_flags(|v| v.to_string()));
        let parsed = Cli::try_parse_from(line.split_whitespace()).unwrap().args;
        assert_eq!(parsed, args);
    }
}

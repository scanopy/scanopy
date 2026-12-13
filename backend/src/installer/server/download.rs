//! `scanopy server download`: on a machine with internet access, fetch everything an air-gapped
//! server installs from into a `scanopy` folder, with the setup in `settings.json`. The server
//! then installs from the copied folder with `scanopy server install --release-dir .`.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use base64ct::{Base64UrlUnpadded, Encoding};
use clap::Args;

use crate::server::daemons::r#impl::install_artifacts::DownloadSource;
use crate::server::license::install_artifacts::{
    InstallMethod, ServerInstallSettings, ServerInstallValues, ServerOs, daemon_bundle_script,
    render_server_install,
};

/// The folder the download step fills, which is copied to the server.
pub const DOWNLOAD_DIR: &str = "scanopy";
/// The setup the download step writes into the folder, which the install reads.
pub const SETTINGS_FILE: &str = "settings.json";

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct ServerDownloadArgs {
    /// The air-gapped server's setup, as the setup page encodes it.
    #[arg(long)]
    pub setup: String,
    /// Download the Docker Compose file and images instead of the server binary.
    #[arg(long)]
    pub docker: bool,
    /// Download from GitHub only, skipping get.scanopy.net.
    #[arg(long)]
    pub no_download_gateway: bool,
    /// Also download the daemon for every platform, for installing daemons on other hosts of the
    /// air-gapped network.
    #[arg(long)]
    pub all_daemons: bool,
}

impl ServerDownloadArgs {
    /// The command's flags, each value quoted by `quote`.
    ///
    /// Exhaustive destructure (no `..`): a new flag fails to compile until it is rendered.
    pub fn render_flags(&self, quote: impl Fn(&str) -> String) -> String {
        let Self {
            setup,
            docker,
            no_download_gateway,
            all_daemons,
        } = self;
        let mut flags = vec![format!("--setup {}", quote(setup))];
        let switches = [
            (*docker, "--docker"),
            (*no_download_gateway, "--no-download-gateway"),
            (*all_daemons, "--all-daemons"),
        ];
        flags.extend(
            switches
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, flag)| flag.to_string()),
        );
        flags.join(" ")
    }
}

/// `settings` as one command-line value. The settings hold no secret: the passwords and the key
/// go on the install command.
pub fn encode_setup(settings: &ServerInstallSettings) -> String {
    let json = serde_json::to_vec(settings).expect("install settings serialize");
    Base64UrlUnpadded::encode_string(&json)
}

pub fn decode_setup(setup: &str) -> Result<ServerInstallSettings> {
    let json = Base64UrlUnpadded::decode_vec(setup.trim())
        .map_err(|_| anyhow::anyhow!("--setup isn't a setup from the Scanopy setup page"))?;
    serde_json::from_slice(&json).context("--setup isn't a setup from the Scanopy setup page")
}

/// Download an air-gapped server's files: `scanopy server download`.
pub async fn run_download(args: ServerDownloadArgs) -> Result<()> {
    let settings = decode_setup(&args.setup)?;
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

    let dir = Path::new(DOWNLOAD_DIR);
    if args.all_daemons {
        run_script(&daemon_bundle_script(settings.os), dir)?;
    }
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
    fn the_rendered_download_command_parses_back_to_the_same_setup() {
        let settings = ServerInstallSettings {
            public_url: Some("https://scanopy.example.com".to_string()),
            air_gapped: true,
            integrated_daemon: true,
            ..Default::default()
        };
        let args = ServerDownloadArgs {
            setup: encode_setup(&settings),
            docker: true,
            no_download_gateway: true,
            all_daemons: true,
        };
        let line = format!("scanopy {}", args.render_flags(|v| v.to_string()));
        let parsed = Cli::try_parse_from(line.split_whitespace()).unwrap().args;
        assert_eq!(parsed, args);
        assert_eq!(decode_setup(&parsed.setup).unwrap(), settings);
    }
}

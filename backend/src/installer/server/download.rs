//! `scanopy server download`: on a machine with internet access, fetch an air-gapped server's
//! setup from Scanopy Cloud with its license key, and everything it installs from, into a
//! `scanopy` folder with the setup in `settings.json`. The server then installs from the copied
//! folder with `scanopy server install --release-dir .`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use async_trait::async_trait;
use clap::Args;

use crate::installer::bundle::{BundleSettings, DownloadBundle};
use crate::installer::download::{ReleaseSource, latest_tag};
use crate::installer::key_file::read_key;
use crate::installer::network::NetworkProblem;
use crate::installer::report::{InstallFailure, InstallStage, InstallTarget};
use crate::installer::runner::{
    Install, InstallContext, InstallStep, Platform, StepError, StepResultExt, failure_line,
};
use crate::server::daemons::r#impl::install_artifacts::DownloadSource;
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, InstallMethod, NEW_SUFFIX, POSTGRES_INSTALLER, ServerArch, ServerDistro,
    ServerInstallSettings, ServerInstallValues, ServerOs, WINDOWS_CLI_FILE, WINDOWS_SERVER_ASSET,
    render_server_install,
};
use crate::server::license::service::CLOUD_BASE_URL;

/// The folder the download step fills, which is copied to the server.
pub const DOWNLOAD_DIR: &str = "scanopy";
/// The setup the download step writes into the folder, which the install reads.
pub const SETTINGS_FILE: &str = "settings.json";
/// The license key the download step writes into the folder, readable by its owner only, which the
/// install reads so its command carries no key.
pub const LICENSE_KEY_FILE: &str = "license.key";
/// The script the download step writes into a Linux server's folder, which starts its CLI.
const CLI_FILE: &str = "scanopy";

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct ServerDownloadArgs {
    /// The air-gapped license key from Settings > License in Scanopy Cloud.
    #[arg(long, required_unless_present = "license_key_file")]
    pub license_key: Option<String>,
    /// A file holding the license key, or - to read it from standard input. Keeps the key out of
    /// the command.
    #[arg(long, conflicts_with = "license_key")]
    pub license_key_file: Option<PathBuf>,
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
    /// Send no download progress reports to Scanopy Cloud. The download sends none while install
    /// reports are paused, so the flag has no effect; existing commands that carry it still run.
    #[arg(long)]
    pub disable_install_reports: bool,
}

impl ServerDownloadArgs {
    /// The command's flags, each value quoted by `quote`.
    ///
    /// Exhaustive destructure (no `..`): a new flag fails to compile until it is rendered.
    pub fn render_flags(&self, quote: impl Fn(&str) -> String) -> String {
        let Self {
            license_key,
            license_key_file,
            non_production,
            docker,
            license_server_url,
            no_download_gateway,
            disable_install_reports,
        } = self;
        let mut flags: Vec<String> = license_key
            .iter()
            .map(|key| format!("--license-key {}", quote(key)))
            .collect();
        flags.extend(
            license_key_file
                .iter()
                .map(|file| format!("--license-key-file {}", quote(&file.to_string_lossy()))),
        );
        let switches = [
            (*non_production, "--non-production"),
            (*docker, "--docker"),
            (*no_download_gateway, "--no-download-gateway"),
            (*disable_install_reports, "--disable-install-reports"),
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

/// What the download's steps read and fill in.
pub struct ServerDownload {
    args: ServerDownloadArgs,
    /// The key from the command or its key file.
    license_key: String,
    /// The setup Scanopy Cloud returned, once the Settings step has run.
    settings: Option<ServerInstallSettings>,
    /// Shared with the reporter, which then names the server the setup created.
    instance_id: super::InstanceId,
    /// The release the daemon bundle is for, the latest's, once the Download step resolves it.
    tag: String,
    bundle_source: ReleaseSource,
    parent: PathBuf,
}

impl BundleSettings for ServerDownload {
    fn bundle_source(&self) -> &ReleaseSource {
        &self.bundle_source
    }
    fn bundle_tag(&self) -> &str {
        &self.tag
    }
    fn bundle_parent(&self) -> &Path {
        &self.parent
    }
}

/// Fetches the air-gapped setup the key names, and checks it is for a host like this one.
struct FetchDownloadSetup;

#[async_trait]
impl InstallStep<ServerDownload> for FetchDownloadSetup {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Fetching the server setup from Scanopy Cloud"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerDownload>) -> Result<(), StepError> {
        let download = &mut ctx.settings;
        let cloud = download
            .args
            .license_server_url
            .as_deref()
            .unwrap_or(CLOUD_BASE_URL);
        let fetched = super::fetch_setup(
            cloud,
            &download.license_key,
            download.args.non_production,
            None,
        )
        .await?;
        if let Some(id) = fetched.instance_id {
            let _ = download.instance_id.set(id);
        }
        let settings = fetched.settings;
        if !settings.air_gapped {
            return Err(StepError::new(
                InstallFailure::CommandInvalid,
                "this setup installs online. Run the install command on the server instead.",
            ));
        }
        if (settings.os == ServerOs::Windows) != cfg!(windows) {
            return Err(StepError::new(
                InstallFailure::OsMismatch,
                "the download runs on the operating system the server does, where its script's shell is",
            ));
        }
        download.settings = Some(settings);
        Ok(())
    }
}

/// Runs the setup's download script into the `scanopy` folder: the server and what it installs.
struct DownloadServerFiles;

#[async_trait]
impl InstallStep<ServerDownload> for DownloadServerFiles {
    fn stage(&self) -> InstallStage {
        InstallStage::Download
    }
    fn describe(&self) -> &'static str {
        "Downloading the server's files"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerDownload>) -> Result<(), StepError> {
        let download = &mut ctx.settings;
        let settings = download
            .settings
            .as_ref()
            .ok_or_else(|| StepError::new(InstallFailure::SettingsMissing, "no setup fetched"))?;
        let source = if download.args.no_download_gateway || settings.disable_download_gateway {
            DownloadSource::Github
        } else {
            DownloadSource::Scarf
        };
        let method = InstallMethod::from_docker(download.args.docker);
        let scripts =
            render_server_install(settings, source, None, &ServerInstallValues::placeholders());
        let prepare = scripts
            .command(method)
            .and_then(|command| command.prepare.clone())
            .ok_or_else(|| {
                StepError::new(
                    InstallFailure::UnsupportedPlatform,
                    "this server's operating system offers no install by this method",
                )
            })?;
        let assets = settings.air_gapped_assets(method);
        super::curl_for(&prepare)?;
        run_script(&prepare, Path::new("."))?;
        // The server's script takes the server from `latest`, so the daemon bundle and the
        // files the setup names are for the same release.
        download.tag = latest_tag().await?;
        // A local build's release folder holds these assets too, as it does the server's.
        download.bundle_source = match crate::installer::download::release_dir(None) {
            Some(dir) => ReleaseSource::Dir(dir),
            None => ReleaseSource::Tag(download.tag.clone()),
        };
        for asset in &assets {
            println!("    {asset}");
            download
                .bundle_source
                .fetch(asset, &download.parent)
                .await?;
        }
        if settings.os == ServerOs::Linux {
            write_cli(&download.parent).or_fail(InstallFailure::WriteFailed)?;
        }
        Ok(())
    }
}

/// Writes the folder's `scanopy`, which the install command runs: it starts the downloaded CLI for
/// the server's architecture.
fn write_cli(folder: &Path) -> std::io::Result<()> {
    use strum::IntoEnumIterator;
    let picks: String = ServerArch::iter()
        .map(|arch| format!("{}) cli={} ;;\n", arch.uname(), arch.cli_asset()))
        .collect();
    let path = folder.join(CLI_FILE);
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\n# Runs the scanopy CLI in this folder for this machine's architecture.\ncase \"$(uname -m)\" in\n{picks}*) echo \"Scanopy has no release for $(uname -m).\" >&2; exit 1 ;;\nesac\nexec \"$(dirname \"$0\")/$cli\" \"$@\"\n"
        ),
    )?;
    #[cfg(unix)]
    for file in ServerArch::iter()
        .map(|arch| folder.join(arch.cli_asset()))
        .chain([path])
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// The air-gapped download in a folder, told by its setup file or its license key.
pub(super) struct Download {
    settings: bool,
    key: bool,
    names: Vec<String>,
}

impl Download {
    pub(super) fn in_folder(folder: &Path) -> Self {
        let settings = std::fs::read(folder.join(SETTINGS_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<super::CopiedSetup>(&bytes).ok())
            .is_some_and(|setup| setup.settings.air_gapped);
        // Every license key is a JWT, which starts so.
        let key = std::fs::read_to_string(folder.join(LICENSE_KEY_FILE))
            .is_ok_and(|key| key.trim_start().starts_with("ey"));
        Self {
            settings,
            key,
            names: download_names(),
        }
    }

    pub(super) fn is_here(&self) -> bool {
        self.settings || self.key
    }

    /// Whether the download put the file `name` in its folder.
    pub(super) fn has(&self, name: &str) -> bool {
        match name {
            SETTINGS_FILE => self.settings,
            LICENSE_KEY_FILE => self.key,
            _ => {
                let name = name.strip_suffix(".part").unwrap_or(name);
                self.is_here() && self.names.iter().any(|own| own == name)
            }
        }
    }
}

/// The files a download puts in its folder besides the setup, the key and the daemon files, with
/// the names v0.20.6 and v0.20.7 saved some of them under.
fn download_names() -> Vec<String> {
    use strum::IntoEnumIterator;
    let earlier = [
        "scanopy-server",
        "scanopy-daemon",
        "scanopy-images.tar",
        "postgresql.tar",
    ];
    [
        CLI_FILE,
        COMPOSE_FILE,
        WINDOWS_CLI_FILE,
        WINDOWS_SERVER_ASSET,
        POSTGRES_INSTALLER,
    ]
    .into_iter()
    .chain(earlier)
    .map(str::to_string)
    .chain(ServerArch::iter().flat_map(|arch| {
        [
            arch.cli_asset(),
            arch.server_asset(),
            arch.compose_images_asset(),
        ]
        .into_iter()
        .chain(ServerDistro::iter().map(move |distro| distro.postgresql_asset(arch)))
    }))
    .collect()
}

/// Writes the fetched setup into the folder, where `scanopy server install` reads it.
struct WriteSettings;

#[async_trait]
impl InstallStep<ServerDownload> for WriteSettings {
    fn stage(&self) -> InstallStage {
        InstallStage::Download
    }
    fn describe(&self) -> &'static str {
        "Saving the setup into the folder"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerDownload>) -> Result<(), StepError> {
        let download = &ctx.settings;
        let path = download.parent.join(SETTINGS_FILE);
        let bytes = serde_json::to_vec_pretty(&download.settings.as_ref().map(|settings| {
            super::CopiedSetup {
                instance_id: download.instance_id.get().copied(),
                settings: settings.clone(),
            }
        }))
        .or_fail(InstallFailure::WriteFailed)?;
        std::fs::write(&path, bytes).map_err(|e| {
            StepError::new(
                InstallFailure::WriteFailed,
                format!("{}: {e}", path.display()),
            )
        })?;
        write_private(
            &download.parent.join(LICENSE_KEY_FILE),
            download.license_key.as_bytes(),
        )
        .map_err(|(path, e)| {
            StepError::new(
                InstallFailure::WriteFailed,
                format!("{}: {e}", path.display()),
            )
        })
    }
}

/// Write `bytes` to a file only its owner can read: it holds a key. A file that already exists is
/// made private before the key goes in.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<(), (PathBuf, std::io::Error)> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let write = || {
        let mut file = options.open(path)?;
        #[cfg(unix)]
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        std::io::Write::write_all(&mut file, bytes)
    };
    write().map_err(|e| (path.to_path_buf(), e))
}

/// Replace `path` in one step, so an interrupted write can't leave half of it. The new file is
/// private to its owner unless `permissions` says otherwise.
pub(crate) fn replace_private(
    path: &Path,
    bytes: &[u8],
    permissions: Option<std::fs::Permissions>,
) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(NEW_SUFFIX);
    let new = path.with_file_name(name);
    let written = write_private(&new, bytes)
        .map_err(|(_, e)| e)
        .and_then(|()| match permissions {
            Some(permissions) => std::fs::set_permissions(&new, permissions),
            None => Ok(()),
        })
        .and_then(|()| std::fs::rename(&new, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// The license key a download wrote into `folder`.
pub fn read_license_key(folder: &Path) -> anyhow::Result<String> {
    let path = folder.join(LICENSE_KEY_FILE);
    let key = std::fs::read_to_string(&path).map_err(|e| {
        anyhow::anyhow!(
            "{} is missing ({e}). Add --license-key with the air-gapped key from Settings > License in Scanopy Cloud.",
            path.display()
        )
    })?;
    Ok(key.trim().to_string())
}

fn steps() -> Install<ServerDownload> {
    Install {
        target: InstallTarget::Server,
        steps: vec![
            Box::new(FetchDownloadSetup),
            Box::new(DownloadServerFiles),
            Box::new(DownloadBundle),
            Box::new(WriteSettings),
        ],
    }
}

/// Download an air-gapped server's files: `scanopy server download`.
pub async fn run_download(args: ServerDownloadArgs) -> Result<()> {
    let license_key = match (&args.license_key, &args.license_key_file) {
        (Some(key), _) => key.trim().to_string(),
        (None, Some(file)) => read_key(file)?,
        (None, None) => anyhow::bail!("Add --license-key or --license-key-file."),
    };
    let instance_id = super::InstanceId::default();
    // Install reports paused until the Terms of Service update that allows install reports. This
    // reported each stage to Scanopy Cloud with the key, unless the command turned reports off.
    // let reporter = super::install_reporter(
    //     (!args.disable_install_reports).then(|| super::ReportTo {
    //         cloud_url: args.license_server_url.as_deref(),
    //         license_key: &license_key,
    //         non_production: args.non_production,
    //     }),
    //     instance_id.clone(),
    // );
    let reporter = None;
    let mut ctx = InstallContext {
        settings: ServerDownload {
            args,
            license_key,
            settings: None,
            instance_id,
            tag: String::new(),
            bundle_source: ReleaseSource::Online { gateway: false },
            parent: PathBuf::from(DOWNLOAD_DIR),
        },
        platform: Platform::current(),
        reporter,
    };
    steps()
        .run(&mut ctx)
        .await
        .map_err(|e| anyhow::anyhow!(failure_line(&e, InstallTarget::Server, &[])))?;
    println!(
        "Downloaded the server's files into {DOWNLOAD_DIR}. Copy that folder to the server, open a shell in it, and run the next command from Scanopy Cloud. Once the folder is on the server, delete it from this machine. It holds your license key."
    );
    Ok(())
}

/// Runs `script`, already wrapped for this platform's shell, in `dir`. The script downloads, so a
/// failure is reported as a download that stopped; its output on the terminal says why.
fn run_script(script: &str, dir: &Path) -> Result<(), StepError> {
    let failed = |detail: String| {
        StepError::new(
            InstallFailure::DownloadFailed(NetworkProblem::Connect),
            detail,
        )
    };
    let run = || {
        let mut child = super::script_command().current_dir(dir).spawn()?;
        super::send_script(&mut child, script)?;
        child.wait()
    };
    let status = run().map_err(|e| failed(format!("couldn't run the download script: {e}")))?;
    if !status.success() {
        return Err(failed(format!(
            "the download stopped ({status}); its output is above"
        )));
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
            license_key: Some("key".to_string()),
            license_key_file: None,
            non_production: true,
            docker: true,
            license_server_url: Some("https://dev.example.com".to_string()),
            no_download_gateway: true,
            disable_install_reports: true,
        };
        let line = format!("scanopy {}", args.render_flags(|v| v.to_string()));
        let parsed = Cli::try_parse_from(line.split_whitespace()).unwrap().args;
        assert_eq!(parsed, args);
    }
}

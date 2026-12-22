//! `scanopy server install`: fetch the setup saved in Scanopy Cloud for a license key, check the
//! host, then install the server by Docker Compose or as a service, and wait for it to answer.
//!
//! The method's own work (the compose file, PostgreSQL, the service) runs the script the setup
//! page shows, rendered here with the real key, passwords and instance id, so the browser's
//! command and the CLI install the same thing. The steps around it classify what fails.

use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use clap::Args;
use serde::{Deserialize, Serialize};

pub mod diagnose;
pub mod download;
pub mod package_postgresql;
pub mod uninstall;
pub mod upgrade;

use crate::installer::diagnostics::Diagnostics;
use crate::installer::key_file::read_key;
use crate::installer::network::{NetworkProblem, error_chain};
use crate::installer::preflight::{
    DockerReady, Elevated, OsVersionSupported, ServiceManagerPresent, port_in_use,
};
// Install reports paused: `InstallReportRequest` and `Reporter` come back with `install_reporter`.
use crate::installer::daemon::install::daemon_asset;
use crate::installer::report::{InstallFailure, InstallStage, InstallTarget};
use crate::installer::runner::{
    Install, InstallContext, InstallStep, Platform, StepError, StepResultExt,
};
use crate::installer::server::upgrade::InstalledServer;
use crate::server::config::env_var;
use crate::server::daemons::r#impl::install_artifacts::{DAEMON_BUNDLE_FOLDER, DownloadSource};
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, COMPOSE_PROJECT, ComposeStack, DAEMON_PROFILE, EarlierInstall, InstallMethod,
    NewSettings, POSTGRES_PASSWORD_VAR, PREVIOUS_INSTANCE_IDS, STEP_PREFIX, ServerArch,
    ServerDistro, ServerInstallSettings, ServerInstallValues, ServerOs, SettingsFile,
    WINDOWS_SERVER_ASSET, quote_bash, quote_powershell, render_server_install,
};
use crate::server::license::service::CLOUD_BASE_URL;
// Install reports paused: `ServerInstallReportRequest` comes back with `install_reporter`.
use crate::server::shared::outbound::{self, OutboundConnection};

/// The port the server listens on. The generated install keeps the default.
const SERVER_PORT: u16 = 60072;
/// How long the server gets to answer its health check after the install starts it. A first start
/// runs every migration.
const HEALTH_WAIT: Duration = Duration::from_secs(180);
const HEALTH_POLL: Duration = Duration::from_secs(5);

/// The settings file a binary install's service reads: `/etc/scanopy/server.env` on Linux, and
/// `%ProgramData%\Scanopy\server.env` on Windows. None on Windows without `ProgramData`.
pub(crate) fn server_env_file() -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        let data = std::env::var_os("ProgramData")?;
        Some(
            std::path::Path::new(&data)
                .join("Scanopy")
                .join("server.env"),
        )
    } else {
        Some(std::path::Path::new(uninstall::LINUX_SETTINGS_DIR).join("server.env"))
    }
}

#[derive(Args, Debug, Clone)]
pub struct ServerInstallArgs {
    /// The license key from Settings > License in Scanopy Cloud. An air-gapped install run from the
    /// folder `scanopy server download` created reads it from that folder.
    #[arg(long)]
    pub license_key: Option<String>,
    /// A file holding the license key, or - to read it from standard input. Keeps the key out of
    /// the command.
    #[arg(long, conflicts_with = "license_key")]
    pub license_key_file: Option<std::path::PathBuf>,
    /// Install the non-production server set up in Scanopy Cloud (staging, testing or recovery).
    #[arg(long)]
    pub non_production: bool,
    /// Install with Docker Compose instead of as a system service.
    #[arg(long)]
    pub docker: bool,
    /// The SMTP password, when the setup sends email through a relay that asks for one.
    #[arg(long)]
    pub smtp_password: Option<String>,
    /// The password of the existing PostgreSQL database the setup names.
    #[arg(long)]
    pub database_password: Option<String>,
    /// Fetch the setup from this Scanopy Cloud in place of app.scanopy.net. A dev or staging
    /// Cloud writes its own address here.
    #[arg(long, hide = true)]
    pub license_server_url: Option<String>,
    /// Download from GitHub only, skipping get.scanopy.net.
    #[arg(long)]
    pub no_download_gateway: bool,
    /// Send no install progress reports to Scanopy Cloud. The install sends none while install
    /// reports are paused, so the flag has no effect; existing commands that carry it still run.
    #[arg(long)]
    pub disable_install_reports: bool,
    /// Install the server binary and daemon from a folder of release assets where it holds them,
    /// instead of downloading. A local build is tested this way before it is released. Defaults to
    /// `SCANOPY_RELEASE_DIR`.
    #[arg(long, hide = true)]
    pub release_dir: Option<std::path::PathBuf>,
}

impl ServerInstallArgs {
    /// The command's flags, each value quoted by `quote` for the shell it is pasted into. The
    /// setup page renders its command only through this.
    ///
    /// Exhaustive destructure (no `..`): a new flag fails to compile until it is rendered or bound
    /// to `_` with the reason it can't be.
    pub fn render_flags(&self, quote: impl Fn(&str) -> String) -> String {
        let Self {
            license_key,
            license_key_file,
            non_production,
            docker,
            smtp_password,
            database_password,
            license_server_url,
            no_download_gateway,
            disable_install_reports,
            // A path on the machine running the install, so never part of the command shown.
            release_dir: _,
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
        let values = [
            ("--smtp-password", smtp_password),
            ("--database-password", database_password),
            ("--license-server-url", license_server_url),
        ];
        flags.extend(
            values.into_iter().filter_map(|(flag, value)| {
                value.as_deref().map(|v| format!("{flag} {}", quote(v)))
            }),
        );
        flags.join(" ")
    }
}

/// What Scanopy Cloud returns for the key's saved setup, or what an air-gapped server's folder
/// holds. The id is missing from a folder an earlier release downloaded.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct FetchedInstall {
    instance_id: Option<uuid::Uuid>,
    settings: ServerInstallSettings,
}

/// The setup file in an air-gapped server's folder.
#[derive(Debug, Serialize, Deserialize)]
struct CopiedSetup {
    /// Names the server the folder was downloaded for, so it isn't installed over another one.
    #[serde(default)]
    instance_id: Option<uuid::Uuid>,
    #[serde(flatten)]
    settings: ServerInstallSettings,
}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    data: Option<T>,
}

/// What the server's install steps read and fill in.
pub struct ServerInstall {
    args: ServerInstallArgs,
    /// The key from the command, or from the copied folder.
    license_key: String,
    /// Whether the command names the key, which then replaces the server's whatever its expiry.
    key_from_command: bool,
    /// The password of the database the install creates, when it creates one.
    new_database_password: String,
    fetched: Option<FetchedInstall>,
    /// The server this host already has, or had.
    existing: ExistingServer,
    /// The instance id the fetched setup names, shared with the reporter. The server checks in as
    /// soon as it starts, after which Cloud matches the install's reports by this id only.
    instance_id: InstanceId,
}

pub(super) type InstanceId = std::sync::Arc<std::sync::OnceLock<uuid::Uuid>>;

impl ServerInstall {
    fn cloud_url(&self) -> &str {
        self.args
            .license_server_url
            .as_deref()
            .unwrap_or(CLOUD_BASE_URL)
            .trim_end_matches('/')
    }

    fn offline_folder(&self) -> Option<std::path::PathBuf> {
        offline_folder(&self.args)
    }

    fn method(&self) -> InstallMethod {
        InstallMethod::from_docker(self.args.docker)
    }

    /// The values the install writes for `fetched`.
    fn values(&self, fetched: &FetchedInstall) -> ServerInstallValues {
        ServerInstallValues {
            license_key: self
                .existing
                .latest_key(&self.license_key, self.key_from_command),
            smtp_password: self.args.smtp_password.clone(),
            database_password: self.args.database_password.clone(),
            instance_id: fetched.instance_id,
            local_database_password: self.new_database_password.clone(),
            earlier: self
                .existing
                .settings
                .as_ref()
                .map(|settings| EarlierInstall {
                    installed: self.existing.installed.is_some(),
                    settings: settings.clone(),
                    instance_ids: self.existing.instance_ids.clone(),
                    stack: self.existing.stack.clone(),
                    read_from_files: self.existing.read_from_files.clone(),
                    backup_suffix: chrono::Local::now().format("%Y%m%d-%H%M%S").to_string(),
                }),
            cli: std::env::current_exe().map_or_else(
                |_| "scanopy".to_string(),
                |exe| quote_bash(&exe.to_string_lossy()),
            ),
        }
    }

    /// The values for the fetched setup, and what the install does with the host's settings file.
    fn new_settings(&self) -> Option<(ServerInstallValues, NewSettings)> {
        let fetched = self.fetched.as_ref()?;
        let values = self.values(fetched);
        let new = values.new_settings(
            &fetched.settings,
            self.args.license_server_url.as_deref(),
            self.method(),
        );
        Some((values, new))
    }

    /// Says what happens to a settings file the host already has. It names settings, never their
    /// values.
    fn print_settings_change(&self) {
        let Some((_, new)) = self.new_settings() else {
            return;
        };
        let file = self.existing.file.display();
        let names = new.differs.join(", ");
        if new.file.is_none() {
            println!(
                "    {file} was edited, or written by an earlier release, so the install leaves it as it is."
            );
            if !names.is_empty() {
                println!("    The setup has other values for {names}. To use them, edit {file}.");
            }
        } else if let Some(suffix) = &new.backup_suffix {
            println!("    The earlier settings are saved as {file}.{suffix}.");
            if !names.is_empty() {
                println!("    The new file leaves out {names}. Add the ones you still need.");
            }
        }
    }

    /// The install script for the fetched setup and the chosen method, with the real values.
    /// `None` before the setup is fetched, or when the server's OS doesn't offer the method.
    fn script(&self) -> Option<String> {
        let fetched = self.fetched.as_ref()?;
        let source = if self.args.no_download_gateway || fetched.settings.disable_download_gateway {
            DownloadSource::Github
        } else {
            DownloadSource::Scarf
        };
        let script = render_server_install(
            &fetched.settings,
            source,
            self.args.license_server_url.as_deref(),
            &self.values(fetched),
        )
        .command(self.method())
        .map(|command| command.install.clone())?;
        // An air-gapped script reads the copied folder's files and downloads nothing.
        if fetched.settings.air_gapped {
            return Some(script);
        }
        Some(
            match crate::installer::download::release_dir(self.args.release_dir.as_deref()) {
                Some(dir) => crate::installer::download::localize_downloads(&script, &dir),
                None => script,
            },
        )
    }

    fn steps(&self) -> Install<Self> {
        let mut steps: Vec<Box<dyn InstallStep<Self>>> = vec![
            Box::new(Elevated),
            Box::new(SupportedHost),
            Box::new(OsVersionSupported {
                target: InstallTarget::Server,
            }),
            // Before the method's own needs, so nobody installs Docker for a command that then stops.
            Box::new(FindExistingServer),
        ];
        if self.args.docker {
            steps.push(Box::new(DockerReady));
        } else {
            steps.push(Box::new(ServiceManagerPresent));
        }
        steps.push(Box::new(ServerPortFree));
        if self.offline_folder().is_some() {
            steps.push(Box::new(LoadSettings));
            steps.push(Box::new(FolderMatchesHost));
        } else {
            steps.push(Box::new(FetchSettings));
        }
        steps.push(Box::new(CheckSecrets));
        steps.push(Box::new(DatabaseKept));
        steps.push(Box::new(ComposeFileFits));
        steps.push(Box::new(RunInstall));
        steps.push(Box::new(WaitHealthy));
        steps.push(Box::new(RunsThisRelease));
        Install {
            target: InstallTarget::Server,
            steps,
        }
    }
}

/// Install a server on this host: `scanopy server install`.
pub async fn run_install(mut args: ServerInstallArgs) -> Result<()> {
    // First, so a key read from the file counts as the command's own everywhere below.
    if let Some(file) = args.license_key_file.take() {
        args.license_key = Some(read_key(&file)?);
    }
    // The script runs from the copied folder, where a relative path names another one.
    if let Some(dir) = &mut args.release_dir {
        *dir = std::path::absolute(&*dir)?;
    }
    let folder = offline_folder(&args);
    // A copied folder holds the key and, for a Compose install, the compose file, so its install command
    // carries neither.
    let key_from_command = args.license_key.is_some();
    let license_key = match (args.license_key.take(), &folder) {
        (Some(key), _) => key,
        (None, Some(folder)) => download::read_license_key(folder)?,
        (None, None) => anyhow::bail!(
            "Add --license-key with the key from Settings > License in Scanopy Cloud."
        ),
    };
    if let Some(folder) = &folder {
        args.docker |= folder.join(COMPOSE_FILE).is_file();
    }
    let settings = ServerInstall {
        args,
        license_key,
        key_from_command,
        new_database_password: hex::encode(rand::random::<[u8; 24]>()),
        fetched: None,
        existing: ExistingServer::default(),
        instance_id: InstanceId::default(),
    };
    let install = settings.steps();
    let mut ctx = InstallContext {
        platform: Platform::current(),
        // Install reports paused: the install reports no progress until the Terms of Service
        // update that allows install reports. To bring them back, restore this match and every
        // other block marked "Install reports paused".
        reporter: None,
        // An air-gapped server makes no outbound connections, reports included.
        // reporter: match settings.offline_folder() {
        //     Some(_) => None,
        //     None => install_reporter(
        //         (!settings.args.disable_install_reports).then(|| ReportTo {
        //             cloud_url: settings.args.license_server_url.as_deref(),
        //             license_key: &settings.license_key,
        //             non_production: settings.args.non_production,
        //         }),
        //         settings.instance_id.clone(),
        //     ),
        // },
        settings,
    };
    install.run(&mut ctx).await.map_err(|err| {
        save_diagnostics(&ctx.settings, &err);
        anyhow::anyhow!("The install stopped: {}.", {
            use crate::server::shared::types::metadata::TypeMetadataProvider;
            err.failure.name()
        })
    })?;
    println!("Scanopy server installed. It answers at http://localhost:{SERVER_PORT}.");
    Ok(())
}

/// The copied folder an air-gapped server installs from, when it holds the setup `scanopy server
/// download` wrote: `--release-dir`, else the folder this CLI runs from, so the install runs from
/// wherever the folder was copied to.
fn offline_folder(args: &ServerInstallArgs) -> Option<std::path::PathBuf> {
    copied_folder(args.release_dir.as_deref())
}

/// The copied folder `scanopy server download` filled: `release_dir`, else the folder this CLI runs
/// from, when it holds the setup.
fn copied_folder(release_dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    crate::installer::download::release_dir(release_dir)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
        })
        .filter(|dir| dir.join(download::SETTINGS_FILE).is_file())
}

/// Save what this host recorded about the failed install for a bug report, with the key and
/// passwords the command carried removed. The service and containers exist only once the install
/// got as far as running its script.
fn save_diagnostics(settings: &ServerInstall, err: &StepError) {
    let args = &settings.args;
    let mut diagnostics = Diagnostics::new(InstallTarget::Server);
    diagnostics.failure(err);
    if err.failure.stage() >= InstallStage::Service {
        diagnose::add_server(&mut diagnostics);
    }
    let secrets = [
        Some(settings.license_key.as_str()),
        args.smtp_password.as_deref(),
        args.database_password.as_deref(),
    ];
    diagnostics.save_and_print(&secrets.into_iter().flatten().collect::<Vec<_>>());
}

// Install reports paused until the Terms of Service update that allows install reports. Restore
// this block with the `InstallReport` outbound connection in `server/shared/outbound.rs`.
//
// /// Where a server install or download reports: the Scanopy Cloud it fetched the setup from, with
// /// the key it fetched it with.
// pub(super) struct ReportTo<'a> {
//     cloud_url: Option<&'a str>,
//     license_key: &'a str,
//     non_production: bool,
// }
//
// /// Posts each stage to Scanopy Cloud, which stores it on the server the setup created. None when
// /// the command turns reports off.
// pub(super) fn install_reporter(
//     to: Option<ReportTo<'_>>,
//     instance_id: InstanceId,
// ) -> Option<Box<dyn Reporter>> {
//     let to = to?;
//     let base = to
//         .cloud_url
//         .unwrap_or(CLOUD_BASE_URL)
//         .trim_end_matches('/')
//         .to_string();
//     let mut builder = outbound::client(OutboundConnection::InstallReport)
//         .with(|b| b.timeout(Duration::from_secs(15)));
//     if let Some(host) = reqwest::Url::parse(&base)
//         .ok()
//         .and_then(|url| url.host_str().map(str::to_owned))
//     {
//         builder = builder.allow_host(host);
//     }
//     Some(Box::new(CloudReporter {
//         client: builder.build().ok()?,
//         url: format!("{base}/api/v1/servers/install-report"),
//         key: to.license_key.trim().to_string(),
//         non_production: to.non_production,
//         gate: Default::default(),
//         instance_id,
//     }))
// }
//
// struct CloudReporter {
//     client: outbound::Client,
//     url: String,
//     key: String,
//     non_production: bool,
//     gate: crate::installer::runner::ReportGate,
//     instance_id: InstanceId,
// }
//
// #[async_trait]
// impl Reporter for CloudReporter {
//     async fn report(&self, report: InstallReportRequest) {
//         if self.gate.closed() {
//             return;
//         }
//         let body = ServerInstallReportRequest {
//             instance_id: self.instance_id.get().copied(),
//             non_production: self.non_production,
//             report,
//         };
//         let sent = self
//             .client
//             .post(&self.url)
//             .bearer_auth(&self.key)
//             .json(&body)
//             .send()
//             .await;
//         self.gate
//             .record(sent.ok().map(|r| r.status()), "Scanopy Cloud");
//     }
// }

/// The server runs on Linux (Compose or Debian and Ubuntu with systemd) and Windows (as a
/// service). Compose isn't offered on Windows.
struct SupportedHost;

#[async_trait]
impl InstallStep<ServerInstall> for SupportedHost {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking this host can run the server"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let docker = ctx.settings.args.docker;
        let supported = match std::env::consts::OS {
            "linux" => true,
            "windows" => !docker,
            _ => false,
        };
        if supported {
            return Ok(());
        }
        Err(StepError::new(
            InstallFailure::UnsupportedPlatform,
            if docker {
                "Docker Compose installs run on Linux"
            } else {
                "the server runs on Linux or Windows"
            },
        ))
    }
}

/// No other process listens on the server's port. A server already installed here does, and running
/// its install again repairs it.
struct ServerPortFree;

#[async_trait]
impl InstallStep<ServerInstall> for ServerPortFree {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the port is free"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        if !port_in_use(SERVER_PORT) {
            return Ok(());
        }
        if ctx.settings.existing.installed.is_some() && upgrade::running_release().await.is_some() {
            println!("    A Scanopy server already runs here.");
            return Ok(());
        }
        Err(StepError::new(
            InstallFailure::PortInUse,
            format!("another process listens on port {SERVER_PORT}"),
        ))
    }
}

/// The server a host has before the install: the one installed, running or stopped, or the settings
/// an uninstall kept.
#[derive(Debug, Default)]
pub(super) struct ExistingServer {
    /// None after an uninstall, and when an install stopped before it wrote the settings.
    installed: Option<InstalledServer>,
    /// The ids in the settings file, the latest first. Reinstalled on its own data, a server is
    /// listed in Scanopy Cloud by the id it was first installed with, not the latest.
    instance_ids: Vec<uuid::Uuid>,
    /// The settings file. None when there is none.
    settings: Option<SettingsFile>,
    /// The Compose stack in the folder that holds the settings file.
    stack: Option<ComposeStack>,
    /// The settings its compose files read from a file, such as a Docker secret.
    read_from_files: Vec<String>,
    /// Where the settings file is.
    file: std::path::PathBuf,
}

impl ExistingServer {
    /// The folder the installed Compose stack runs from.
    fn compose_folder(&self) -> Option<std::path::PathBuf> {
        match &self.installed {
            Some(InstalledServer::Compose { files, .. }) => {
                files.first()?.parent().map(std::path::Path::to_path_buf)
            }
            _ => None,
        }
    }

    /// Reads the settings file and, for Compose, the stack it belongs to. An unreadable file stops
    /// the install, which would otherwise replace it.
    fn read_settings(
        &mut self,
        file: &std::path::Path,
        method: InstallMethod,
    ) -> Result<(), StepError> {
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(StepError::new(
                    InstallFailure::WriteFailed,
                    format!("couldn't read {}: {e}. Nothing was changed", file.display()),
                ));
            }
        };
        let settings = SettingsFile::parse(&text);
        self.instance_ids = instance_ids(&settings);
        if method == InstallMethod::Compose {
            let stack = match &self.installed {
                Some(InstalledServer::Compose { project, files }) => compose_stack(project, files),
                _ => ComposeStack::from_settings(
                    file.parent().unwrap_or(file).to_string_lossy().into_owned(),
                    &settings,
                ),
            };
            self.read_from_files = read_from_files(&compose_text(&stack));
            self.stack = Some(stack);
        }
        self.file = file.to_path_buf();
        self.settings = Some(settings);
        Ok(())
    }

    /// The key to install: `key`, unless it came from a copied folder and the settings file has a
    /// better one: valid where the folder's is damaged, or for the same organization and expiring
    /// later. An air-gapped server's key is renewed in its settings file, and its folder keeps the
    /// first one.
    fn latest_key(&self, key: &str, from_command: bool) -> String {
        use crate::server::license::key::LicenseKey;
        use crate::server::license::types::LicenseStatus;
        let claims = |key: &str| match LicenseKey::normalized(key)?.validate() {
            LicenseStatus::Valid(claims) | LicenseStatus::Expired(claims) => Some(claims),
            _ => None,
        };
        let own = self
            .settings
            .as_ref()
            .and_then(|file| file.get(&env_var("license_key")))
            .filter(|_| !from_command);
        let keep = match (own.and_then(claims), claims(key)) {
            (Some(own), Some(new)) => own.org_id == new.org_id && own.exp > new.exp,
            (own, _) => own.is_some(),
        };
        own.filter(|_| keep).unwrap_or(key).to_string()
    }

    /// Stops an install by a method other than the installed server's. Both would run: two
    /// servers, two databases, one port.
    fn check_method(&self, method: InstallMethod) -> Result<(), StepError> {
        let Some(installed) = self.installed.as_ref().filter(|s| s.method() != method) else {
            return Ok(());
        };
        let (installed, wanted) = match installed.method() {
            InstallMethod::Compose => ("with Docker Compose", "as a service"),
            InstallMethod::Binary => ("as a service", "with Docker Compose"),
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "a Scanopy server is installed here {installed}, and this command installs one \
                 {wanted}. Nothing was changed. To repair the server, run its own install command. \
                 To replace it with an empty one, run `scanopy server uninstall` first"
            ),
        ))
    }
}

/// The stack's compose files, without their comments. A file that is gone adds nothing.
fn compose_text(stack: &ComposeStack) -> String {
    let folder = std::path::Path::new(&stack.folder);
    stack
        .files
        .iter()
        .filter_map(|file| std::fs::read_to_string(folder.join(file)).ok())
        .flat_map(|text| {
            text.lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .map(|line| format!("{line}\n"))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The server settings a compose file gives as `SCANOPY_<NAME>_FILE`.
fn read_from_files(compose: &str) -> Vec<String> {
    compose
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| word.starts_with("SCANOPY_"))
        .filter_map(|word| word.strip_suffix("_FILE"))
        .map(str::to_string)
        .collect()
}

/// The instance ids in a settings file, the latest first.
fn instance_ids(settings: &SettingsFile) -> Vec<uuid::Uuid> {
    let current = settings.get(&env_var("instance_id"));
    let previous = settings.note(PREVIOUS_INSTANCE_IDS).unwrap_or_default();
    current
        .into_iter()
        .chain(previous.split_whitespace())
        .filter_map(|id| id.trim().parse().ok())
        .collect()
}

/// The stack Docker lists as `project`, its files named from its folder where they are in it.
pub(super) fn compose_stack(project: &str, files: &[std::path::PathBuf]) -> ComposeStack {
    let folder = files.first().and_then(|f| f.parent());
    ComposeStack {
        folder: folder.map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
        project: project.to_string(),
        files: files
            .iter()
            .map(|file| {
                folder
                    .and_then(|folder| file.strip_prefix(folder).ok())
                    .unwrap_or(file)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
    }
}

impl ServerInstall {
    /// The folder this install's Compose files go in: the installed server's, else the copied
    /// folder, else a new `scanopy` folder. Absolute, since the script runs from the copied folder.
    fn compose_folder(&self) -> std::path::PathBuf {
        let folder = self
            .existing
            .compose_folder()
            .or_else(|| self.offline_folder())
            .unwrap_or_else(|| "scanopy".into());
        std::path::absolute(&folder).unwrap_or(folder)
    }

    /// The setup for this host. An installed server gets its own, by one of the ids it was
    /// installed with, so a setup waiting for another host stays there. A host without one gets
    /// the setup waiting to be installed, else the one of the server whose data it kept.
    async fn fetch_for_host(&self) -> Result<FetchedInstall, StepError> {
        let installed = self.existing.installed.is_some();
        if installed && self.existing.instance_ids.is_empty() {
            return Err(self.existing.refuse("the setup saved in Scanopy Cloud"));
        }
        let ids = self.existing.instance_ids.iter().copied().map(Some);
        let ask: Vec<_> = if installed {
            ids.collect()
        } else {
            std::iter::once(None).chain(ids).collect()
        };
        let mut missing = None;
        for id in ask {
            let fetched = fetch_setup(
                self.cloud_url(),
                &self.license_key,
                self.args.non_production,
                id,
            )
            .await;
            match fetched {
                Ok(fetched) if self.existing.accepts(&fetched) => return Ok(fetched),
                Ok(_) => missing = Some(self.existing.refuse("the setup saved in Scanopy Cloud")),
                Err(e) if e.failure == InstallFailure::SettingsMissing => {
                    missing.get_or_insert(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(missing.unwrap_or_else(|| {
            StepError::new(InstallFailure::SettingsMissing, "no setup was fetched")
        }))
    }
}

impl ExistingServer {
    /// Stops an install whose `setup` isn't known to be the installed server's.
    fn refuse(&self, setup: &str) -> StepError {
        let why = if self.instance_ids.is_empty() {
            // Installed by hand, or air-gapped by v0.20.6 or earlier.
            format!(
                "a Scanopy server is installed here whose settings don't say which one it is, so \
                 {setup} could be for another. Nothing was changed. To upgrade the server, run \
                 `scanopy server upgrade`"
            )
        } else {
            format!(
                "a Scanopy server is installed here, and {setup} is for another one. Nothing was \
                 changed. Install that one on its own host"
            )
        };
        StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "{why}. To give the server here the new settings, run `scanopy server uninstall`, \
                 which keeps its data, then run this again"
            ),
        )
    }

    /// Whether `fetched` can be installed here: on an installed server, only its own setup.
    fn accepts(&self, fetched: &FetchedInstall) -> bool {
        self.installed.is_none()
            || fetched
                .instance_id
                .is_some_and(|id| self.instance_ids.contains(&id))
    }
}

/// Finds the server this host already has, and stops when it was installed by the other method.
struct FindExistingServer;

#[async_trait]
impl InstallStep<ServerInstall> for FindExistingServer {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking for a server on this host"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        // An install that stopped before it wrote the settings left nothing to protect.
        settings.existing.installed = upgrade::find_installed()
            .filter(|server| server.env_file().is_some_and(|file| file.is_file()));
        settings.existing.check_method(settings.method())?;
        if settings.existing.installed.is_none() && compose_data_behind_stopped_docker() {
            return Err(StepError::new(
                InstallFailure::ServerInstalled,
                "Docker isn't running, and it holds the database of a Scanopy server installed with \
                 Docker Compose. Nothing was changed. Start Docker, then run this again",
            ));
        }
        let env_file = match &settings.existing.installed {
            Some(server) => server.env_file(),
            None if settings.args.docker => Some(settings.compose_folder().join(".env")),
            None => server_env_file(),
        };
        let method = settings.method();
        env_file.map_or(Ok(()), |file| {
            settings.existing.read_settings(&file, method)
        })
    }
}

/// The server keeps its database: a repeat doesn't move it to another one, and a Compose install
/// has the password of the one an earlier install left. A new password would lock the server
/// out, because PostgreSQL reads it only when it creates the volume.
struct DatabaseKept;

#[async_trait]
impl InstallStep<ServerInstall> for DatabaseKept {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking for an earlier install's database"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let Some(fetched) = &settings.fetched else {
            return Ok(());
        };
        let method = settings.method();
        let values = settings.values(fetched);
        if values.moves_database(&fetched.settings, method) {
            let (from, to) = match &fetched.settings.external_database {
                Some(_) => ("its own PostgreSQL database", "an existing one"),
                None => ("an existing PostgreSQL database", "its own"),
            };
            return Err(StepError::new(
                InstallFailure::ServerInstalled,
                format!(
                    "the server here runs on {from}, and the setup puts it on {to}, which would leave \
                     its data behind. Nothing was changed. Move the data first, then set {} in {}",
                    env_var("database_url"),
                    settings.existing.file.display(),
                ),
            ));
        }
        let writes = settings
            .new_settings()
            .is_some_and(|(_, new)| new.file.is_some());
        let has = |key: &str| {
            let file = settings.existing.settings.as_ref();
            file.is_some_and(|file| file.get(key).is_some_and(|value| !value.is_empty()))
        };
        let url = env_var("database_url");
        if method != InstallMethod::Compose
            || !writes
            || fetched.settings.external_database.is_some()
            || settings.existing.read_from_files.contains(&url)
            || has(&url)
            || has(&format!("{url}_FILE"))
            || has(POSTGRES_PASSWORD_VAR)
        {
            return Ok(());
        }
        let volume = database_volume(
            settings
                .existing
                .stack
                .as_ref()
                .map_or(COMPOSE_PROJECT, |stack| &stack.project),
        );
        // A settings file means an earlier install, whose database can be outside that volume.
        if settings.existing.settings.is_none() && !docker_volume_exists(&volume) {
            return Ok(());
        }
        let folder = settings.compose_folder();
        let env_file = folder.join(".env");
        let copy = if settings.existing.settings.is_none() {
            format!(
                "Copy .env and the data folder from the earlier install's folder into {}. If that \
                 .env has no {POSTGRES_PASSWORD_VAR}, add",
                folder.display()
            )
        } else {
            "Add".to_string()
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "an earlier install left its database here, and {} doesn't have its password. \
                 Nothing was changed. {copy} {POSTGRES_PASSWORD_VAR}=<the database's password> to that \
                 file. The compose file's default is `password`. Then run this again",
                env_file.display(),
            ),
        ))
    }
}

/// The compose file an earlier install left can start this server. An install never replaces it, and
/// one from an older release ignores settings the setup needs.
struct ComposeFileFits;

#[async_trait]
impl InstallStep<ServerInstall> for ComposeFileFits {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the compose file"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let (Some(fetched), Some(stack)) = (&settings.fetched, &settings.existing.stack) else {
            return Ok(());
        };
        let compose = compose_text(stack);
        let writes = settings
            .new_settings()
            .is_some_and(|(_, new)| new.file.is_some());
        let Some(lacks) = compose_lacks(&compose, &fetched.settings, writes) else {
            return Ok(());
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "the compose file in {} is from an older release and {lacks}. Nothing was changed. \
                 Rename it, run this again to get the current one, then copy your changes over",
                stack.folder
            ),
        ))
    }
}

/// What `compose` can't do that the install needs, or None. An empty text is a file that is gone,
/// which the install brings back. `writes` is false when the server keeps its settings file, so
/// only what the images need counts.
fn compose_lacks(
    compose: &str,
    settings: &ServerInstallSettings,
    writes: bool,
) -> Option<&'static str> {
    let has = |text: &str| compose.contains(text);
    if compose.is_empty() {
        return None;
    }
    let settings_checks = [
        // v0.17.12
        (
            !has("env_file"),
            "doesn't pass the settings in .env to the server",
        ),
        // v0.20.2
        (
            settings.external_database.is_some() && !has("${SCANOPY_DATABASE_URL"),
            "can't run the server on an existing PostgreSQL database",
        ),
        (
            !settings.integrated_daemon && has("/daemon:") && !has(DAEMON_PROFILE),
            "always starts a daemon, which the setup leaves out",
        ),
    ];
    // v0.18.1. The copied folder's images carry the current name.
    let old_image = settings.air_gapped && has("ghcr.io/scanopy/scanopy/server");
    settings_checks
        .into_iter()
        .filter(|_| writes)
        .chain([(old_image, "names images the copied folder doesn't have")])
        .find_map(|(lacking, why)| lacking.then_some(why))
}

/// The volume of a Compose server's database.
fn database_volume(project: &str) -> String {
    format!("{project}_postgres_data")
}

/// Whether Docker is installed and doesn't answer, and its default data folder holds a Compose server's database.
/// Compose lists its projects only through Docker, so the server would otherwise go unseen.
fn compose_data_behind_stopped_docker() -> bool {
    let volume =
        std::path::Path::new("/var/lib/docker/volumes").join(database_volume(COMPOSE_PROJECT));
    volume.is_dir()
        && !Command::new("docker")
            .arg("info")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_or(true, |status| status.success())
}

fn docker_volume_exists(name: &str) -> bool {
    Command::new("docker")
        .args(["volume", "inspect", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The setup saved in Scanopy Cloud for the key and class.
struct FetchSettings;

#[async_trait]
impl InstallStep<ServerInstall> for FetchSettings {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Fetching the server setup from Scanopy Cloud"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let fetched = settings.fetch_for_host().await?;
        if (fetched.settings.os == ServerOs::Windows) != cfg!(windows) {
            return Err(StepError::new(
                InstallFailure::OsMismatch,
                "the setup in Scanopy Cloud is for another operating system",
            ));
        }
        // The online script installs PostgreSQL with apt.
        if !settings.args.docker
            && cfg!(target_os = "linux")
            && fetched.settings.external_database.is_none()
            && !std::path::Path::new("/etc/debian_version").exists()
        {
            return Err(StepError::new(
                InstallFailure::UnsupportedPlatform,
                "the install sets up PostgreSQL on Debian and Ubuntu only. Open the server's setup in \
                 Scanopy and pick Docker Compose, or an existing PostgreSQL database",
            ));
        }
        if let Some(id) = fetched.instance_id {
            let _ = settings.instance_id.set(id);
        }
        settings.fetched = Some(fetched);
        Ok(())
    }
}

/// The setup saved in Scanopy Cloud at `cloud_url` for `license_key` and the class, which an
/// online key or an air-gapped key can read. `installed` names a server this host has, whose own
/// setup comes back before any other.
pub(super) async fn fetch_setup(
    cloud_url: &str,
    license_key: &str,
    non_production: bool,
    installed: Option<uuid::Uuid>,
) -> Result<FetchedInstall, StepError> {
    let base = cloud_url.trim_end_matches('/');
    let mut builder = outbound::client(OutboundConnection::InstallerSettings)
        .with(|b| b.timeout(Duration::from_secs(30)));
    if let Some(host) = reqwest::Url::parse(base)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
    {
        builder = builder.allow_host(host);
    }
    let client = builder
        .build()
        .map_err(|e| StepError::new(InstallFailure::CommandInvalid, e))?;
    let response = client
        .get(format!("{base}/api/v1/servers/install"))
        .query(&[("non_production", non_production)])
        .query(&[("instance_id", installed)])
        .bearer_auth(license_key)
        .send()
        .await
        .map_err(|e| {
            StepError::new(
                InstallFailure::Unreachable(NetworkProblem::from_transport(&e)),
                error_chain(&e),
            )
        })?;
    let status = response.status();
    let failure = match status.as_u16() {
        200..=299 => None,
        404 => Some(InstallFailure::SettingsMissing),
        400 | 401 | 403 => Some(InstallFailure::KeyRejected),
        _ => Some(InstallFailure::Unreachable(NetworkProblem::from_status(
            status,
        ))),
    };
    if let Some(failure) = failure {
        return Err(StepError::new(
            failure,
            format!("Scanopy Cloud answered {status}"),
        ));
    }
    response
        .json::<Envelope<FetchedInstall>>()
        .await
        .ok()
        .and_then(|envelope| envelope.data)
        .ok_or_else(|| {
            StepError::new(
                InstallFailure::Unreachable(NetworkProblem::ServerError),
                "Scanopy Cloud's answer carried no setup",
            )
        })
}

/// The setup `scanopy server download` wrote into the copied folder of an air-gapped server.
struct LoadSettings;

#[async_trait]
impl InstallStep<ServerInstall> for LoadSettings {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Reading the server setup from the copied folder"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let path = settings
            .offline_folder()
            .map(|dir| dir.join(download::SETTINGS_FILE))
            .ok_or_else(|| {
                StepError::new(InstallFailure::SettingsMissing, "the folder holds no setup")
            })?;
        let setup = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<CopiedSetup>(&bytes).ok())
            .filter(|setup| setup.settings.air_gapped)
            .ok_or_else(|| {
                StepError::new(
                    InstallFailure::SettingsMissing,
                    format!(
                        "{} isn't an air-gapped setup. Run the download command again and copy its folder over.",
                        path.display()
                    ),
                )
            })?;
        if (setup.settings.os == ServerOs::Windows) != cfg!(windows) {
            return Err(StepError::new(
                InstallFailure::OsMismatch,
                "the folder was downloaded for another operating system",
            ));
        }
        // An online server's id is first in the list too, so a folder can't replace that server.
        if settings.existing.installed.is_some()
            && settings.existing.instance_ids.first() != setup.instance_id.as_ref()
        {
            return Err(settings.existing.refuse("the folder"));
        }
        settings.fetched = Some(FetchedInstall {
            instance_id: setup.instance_id,
            settings: setup.settings,
        });
        Ok(())
    }
}

/// The copied folder holds the files this host installs from, and PostgreSQL's packages for this
/// host's release unless PostgreSQL is already installed. Runs before anything outside the folder
/// changes.
struct FolderMatchesHost;

#[async_trait]
impl InstallStep<ServerInstall> for FolderMatchesHost {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the folder has this server's files"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let install = &ctx.settings;
        let (Some(fetched), Some(folder)) = (&install.fetched, install.offline_folder()) else {
            return Ok(());
        };
        let method = install.method();
        require_file(&folder, &server_file(method)?)?;
        if cfg!(windows) || method == InstallMethod::Compose {
            return Ok(());
        }
        if fetched.settings.integrated_daemon {
            require_file(
                &folder,
                &format!("{DAEMON_BUNDLE_FOLDER}/{}", daemon_asset()?),
            )?;
        }
        if fetched.settings.external_database.is_some() {
            return Ok(());
        }
        let release = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| os_release_id(&text));
        let packages = postgresql_file(release.as_deref());
        if !postgresql_installed() {
            return require_file(&folder, &packages?);
        }
        // The packaged releases ship PostgreSQL with all the server needs. Others may not.
        packages.map_or_else(|_| postgresql_ready(), |_| Ok(()))
    }
}

/// The release file this host's server comes from: the Compose images or the server binary.
fn server_file(method: InstallMethod) -> Result<String, StepError> {
    let arch = ServerArch::current().ok_or_else(|| {
        StepError::new(
            InstallFailure::UnsupportedPlatform,
            format!("no server release for {}", std::env::consts::ARCH),
        )
    })?;
    Ok(match method {
        InstallMethod::Compose => arch.compose_images_asset(),
        InstallMethod::Binary if cfg!(windows) => WINDOWS_SERVER_ASSET.to_string(),
        InstallMethod::Binary => arch.server_asset(),
    })
}

/// The archive of PostgreSQL's packages for this host, whose `/etc/os-release` names `release`.
fn postgresql_file(release: Option<&str>) -> Result<String, StepError> {
    use crate::server::shared::types::metadata::TypeMetadataProvider;
    use strum::IntoEnumIterator;
    release
        .and_then(ServerDistro::from_os_release)
        .zip(ServerArch::current())
        .map(|(distro, arch)| distro.postgresql_asset(arch))
        .ok_or_else(|| {
            let packaged: Vec<_> = ServerDistro::iter().map(|d| d.name()).collect();
            StepError::new(
                InstallFailure::PostgresqlMissing,
                format!(
                    "the folder has PostgreSQL for {}, and this server runs {}",
                    packaged.join(", "),
                    release.unwrap_or("another OS")
                ),
            )
        })
}

/// Whether this host has PostgreSQL's service, which the install starts. A host with only the
/// client has `psql` and no service.
fn postgresql_installed() -> bool {
    Command::new("systemctl")
        .args(["cat", "postgresql"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The PostgreSQL the user installed runs, and has the extension the server's migrations create.
/// Rocky, RHEL and Fedora start it only once it is initialized, and package its extensions apart.
fn postgresql_ready() -> Result<(), StepError> {
    let stop = |fix: &str| {
        Err(StepError::new(
            InstallFailure::PostgresqlMissing,
            format!("{fix}, then run this again. Nothing was changed"),
        ))
    };
    let running = Command::new("systemctl")
        .args(["is-active", "--quiet", "postgresql"])
        .status()
        .is_ok_and(|status| status.success());
    if !running {
        return stop(
            "PostgreSQL isn't running. Start it with `sudo systemctl enable --now postgresql` (on \
             Rocky, RHEL and Fedora, run `sudo postgresql-setup --initdb` first)",
        );
    }
    let has_pgcrypto = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-Atc"])
        .arg("SELECT count(*) FROM pg_available_extensions WHERE name = 'pgcrypto'")
        .current_dir("/")
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "1");
    if !has_pgcrypto {
        return stop(
            "PostgreSQL lacks the pgcrypto extension the server needs. Install your distribution's \
             postgresql-contrib package",
        );
    }
    Ok(())
}

/// Stops the install when the copied folder has no `name`.
fn require_file(folder: &std::path::Path, name: &str) -> Result<(), StepError> {
    if folder.join(name).is_file() {
        return Ok(());
    }
    Err(StepError::new(
        InstallFailure::FolderMismatch,
        format!(
            "{} has no {name}. Nothing was changed. Run the download command from the Scanopy \
             setup again, and copy the whole folder over.",
            folder.display()
        ),
    ))
}

/// `$ID $VERSION_ID` from the text of `/etc/os-release`.
fn os_release_id(text: &str) -> Option<String> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(|value| value.trim().trim_matches('"').to_string())
    };
    Some(format!("{} {}", field("ID")?, field("VERSION_ID")?))
}

/// The passwords the setup asks for, which stay off Scanopy Cloud, are on the command.
struct CheckSecrets;

#[async_trait]
impl InstallStep<ServerInstall> for CheckSecrets {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the command carries the passwords the setup needs"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let Some(fetched) = &settings.fetched else {
            return Ok(());
        };
        missing_secret(&fetched.settings, &settings.args).map_or(Ok(()), |flag| {
            Err(StepError::new(
                InstallFailure::CommandInvalid,
                format!("the setup needs {flag}"),
            ))
        })
    }
}

/// The flag the setup needs and the command lacks, if any.
fn missing_secret(
    settings: &ServerInstallSettings,
    args: &ServerInstallArgs,
) -> Option<&'static str> {
    if settings.external_database.is_some() && args.database_password.is_none() {
        return Some("--database-password");
    }
    if settings.smtp_relay.is_some()
        && settings.smtp_username.is_some()
        && args.smtp_password.is_none()
    {
        return Some("--smtp-password");
    }
    None
}

/// The method's script: the compose file and `docker compose up`, or the binary, PostgreSQL and
/// the service.
struct RunInstall;

#[async_trait]
impl InstallStep<ServerInstall> for RunInstall {
    fn stage(&self) -> InstallStage {
        InstallStage::Service
    }
    fn describe(&self) -> &'static str {
        "Installing the server"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let script = ctx.settings.script().ok_or_else(|| {
            StepError::new(
                InstallFailure::UnsupportedPlatform,
                "the setup's operating system offers no install by this method",
            )
        })?;
        // The script holds the key and passwords, and other users can read a running command's
        // arguments. The file is private to this user, and goes when it drops.
        let file = script_file(&script).or_fail(InstallFailure::WriteFailed)?;
        let mut command = if cfg!(windows) {
            let mut command = Command::new("powershell");
            // A policy that allows only signed scripts refuses `-File`, but not a command that reads
            // the text.
            let read = format!(
                "& ([scriptblock]::Create([IO.File]::ReadAllText({})))",
                quote_powershell(&file.path().to_string_lossy())
            );
            command.args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &read,
            ]);
            command
        } else {
            let mut command = Command::new("bash");
            command.arg(file.path());
            command
        };
        if let Some(folder) = ctx.settings.offline_folder() {
            command.current_dir(folder);
        }
        ctx.settings.print_settings_change();
        let script_runner =
            move || -> std::io::Result<(std::process::ExitStatus, Option<String>)> {
                use std::io::{BufRead, BufReader};
                // The script runs unattended and its output goes through this pipe, so it gets no
                // terminal input: a question inside it (the integrated daemon's install asking which
                // daemon it replaces) would sit unseen behind the pipe, and Debian's `sudo use_pty`
                // would leave this terminal in raw mode while it waited.
                let mut child = command
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .spawn()?;
                // The script announces each step as it starts. The last one announced is the one
                // that stopped it, which the failure names.
                let mut last_step = None;
                if let Some(stdout) = child.stdout.take() {
                    for line in BufReader::new(stdout).lines() {
                        let line = line?;
                        println!("{line}");
                        if let Some(step) = line.strip_prefix(STEP_PREFIX) {
                            last_step = Some(step.to_string());
                        }
                    }
                }
                Ok((child.wait()?, last_step))
            };
        let (status, last_step) = tokio::task::spawn_blocking(script_runner)
            .await
            .map_err(|e| StepError::new(InstallFailure::ServiceRegisterFailed, e))?
            .map_err(|e| StepError::new(InstallFailure::ServiceRegisterFailed, e))?;
        if status.success() {
            return Ok(());
        }
        let failure = script_failure(last_step.as_deref(), ctx.settings.args.docker);
        let details = match last_step {
            Some(step) => {
                format!("the install script stopped at \"{step}\" ({status}); its output is above")
            }
            None => format!("the install script stopped ({status}); its output is above"),
        };
        Err(StepError::new(failure, details))
    }
}

/// `script` in a file only this user can read.
fn script_file(script: &str) -> std::io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new()?;
    std::io::Write::write_all(&mut file, format!("{script}\n").as_bytes())?;
    std::io::Write::flush(&mut file)?;
    Ok(file)
}

/// What a script that stopped at `last_step` failed at. A PostgreSQL step failed installing the
/// database. Otherwise the compose script's work after its downloads is starting the containers,
/// and the binary script's is placing and registering services.
fn script_failure(last_step: Option<&str>, docker: bool) -> InstallFailure {
    if last_step.is_some_and(|step| step.contains("PostgreSQL")) {
        InstallFailure::DatabaseInstallFailed
    } else if docker {
        InstallFailure::Crashed
    } else {
        InstallFailure::ServiceRegisterFailed
    }
}

/// The server that answers is this CLI's release or a later one. Docker starts an old image it
/// already has when a compose file names one, and the server then looks installed.
pub(super) struct RunsThisRelease;

#[async_trait]
impl<S: Send> InstallStep<S> for RunsThisRelease {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Checking the server's release"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let expected = env!("CARGO_PKG_VERSION");
        let running = upgrade::running_release().await.unwrap_or_default();
        if !runs_older(&running, expected) {
            return Ok(());
        }
        Err(StepError::warning(
            InstallFailure::Crashed,
            format!(
                "it still runs {running}, and this install is for {expected}. Check the image \
                 your compose file names, then run `scanopy server upgrade`"
            ),
        ))
    }
}

/// Whether the release at the end of `running` (`Scanopy Server 0.20.6`) is older than `expected`.
fn runs_older(running: &str, expected: &str) -> bool {
    let version = |text: &str| semver::Version::parse(text.rsplit(' ').next()?).ok();
    version(running)
        .zip(version(expected))
        .is_some_and(|(running, expected)| running < expected)
}

/// The server answers its health check.
struct WaitHealthy;

#[async_trait]
impl<S: Send> InstallStep<S> for WaitHealthy {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Waiting for the server to start"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let client = outbound::local_client()
            .timeout(HEALTH_POLL)
            .build()
            .map_err(|e| StepError::new(InstallFailure::Crashed, e))?;
        let url = format!("http://127.0.0.1:{SERVER_PORT}/api/health");
        let deadline = tokio::time::Instant::now() + HEALTH_WAIT;
        loop {
            if let Ok(response) = client.get(&url).send().await
                && response.status().is_success()
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(StepError::new(
                    InstallFailure::Crashed,
                    format!(
                        "the server didn't answer on port {SERVER_PORT} within {} minutes; its \
                         log says why",
                        HEALTH_WAIT.as_secs() / 60
                    ),
                ));
            }
            tokio::time::sleep(HEALTH_POLL).await;
        }
    }
}

#[cfg(test)]
mod tests;

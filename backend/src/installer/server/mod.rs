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

mod database;
pub mod diagnose;
pub mod download;
mod existing;
pub mod package_postgresql;
mod run;
mod settings;
pub mod uninstall;
pub mod upgrade;

use database::*;
use existing::*;
use run::*;
use settings::*;

use crate::installer::data_folder::LimitDataFolder;
use crate::installer::diagnostics::Diagnostics;
use crate::installer::key_file::read_key;
use crate::installer::network::{NetworkProblem, error_chain};
use crate::installer::preflight::{
    DockerReady, DockerState, Elevated, OsVersionSupported, ServiceManagerPresent, port_in_use,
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
    NewSettings, POSTGRES_PASSWORD_VAR, PREVIOUS_INSTANCE_IDS, STEP_PREFIX, ScriptStep, ServerArch,
    ServerDistro, ServerInstallSettings, ServerInstallValues, ServerOs, SettingsFile,
    WINDOWS_POSTGRES_SERVICE, WINDOWS_SERVER_ASSET, quote_bash, render_server_install,
};
use crate::server::license::service::CLOUD_BASE_URL;
use crate::server::license::types::{LicenseClaims, LicenseStatus};
// Install reports paused: `ServerInstallReportRequest` comes back with `install_reporter`.
use crate::server::shared::outbound::{self, OutboundConnection};

/// The port the server listens on. The generated install keeps the default.
const SERVER_PORT: u16 = 60072;
/// How long the server gets to answer its health check after the install starts it. A first start
/// runs every migration.
const HEALTH_WAIT: Duration = Duration::from_secs(180);
const HEALTH_POLL: Duration = Duration::from_secs(5);
/// Ends the name of the copy an install saves of a settings file it replaces: when it did.
const BACKUP_SUFFIX: &str = "%Y%m%d-%H%M%S";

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

    /// The setup. An error before it is fetched, so a check that needs it can't pass without it.
    fn fetched(&self) -> Result<&FetchedInstall, StepError> {
        self.fetched
            .as_ref()
            .ok_or_else(|| StepError::new(InstallFailure::SettingsMissing, "no setup was fetched"))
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
                    settings: settings.clone(),
                    instance_ids: self.existing.instance_ids.clone(),
                    stack: self.existing.stack.clone(),
                    read_from_files: self.existing.read_from_files.clone(),
                    backup_suffix: chrono::Local::now().format(BACKUP_SUFFIX).to_string(),
                }),
            cli: std::env::current_exe().map_or_else(
                |_| "scanopy".to_string(),
                |exe| quote_bash(&exe.to_string_lossy()),
            ),
        }
    }

    /// The values for the fetched setup, and what the install does with the host's settings file.
    fn new_settings(&self) -> Result<(ServerInstallValues, NewSettings), StepError> {
        let fetched = self.fetched()?;
        let values = self.values(fetched);
        let new = values.new_settings(
            &fetched.settings,
            self.args.license_server_url.as_deref(),
            self.method(),
        );
        Ok((values, new))
    }

    /// Whether a Compose server gets its database password from the compose file's default, because
    /// its settings file has neither a password nor a database URL.
    fn uses_default_password(&self) -> bool {
        let has = |key: &str| {
            let file = self.existing.settings.as_ref();
            file.is_some_and(|file| file.get(key).is_some_and(|value| !value.is_empty()))
        };
        let url = env_var("database_url");
        self.method() == InstallMethod::Compose
            && !self.existing.read_from_files.contains(&url)
            && ![
                url.clone(),
                format!("{url}_FILE"),
                POSTGRES_PASSWORD_VAR.to_string(),
            ]
            .iter()
            .any(|key| has(key))
    }

    /// The settings file, which the host may not have yet.
    fn settings_path(&self) -> std::path::PathBuf {
        if self.args.docker {
            self.compose_folder().join(".env")
        } else {
            server_env_file().unwrap_or_default()
        }
    }

    /// The lines that make a settings file someone else wrote this setup's: its id, and the
    /// command's license key unless the file has it.
    fn lines_to_add(&self) -> Result<Vec<(String, String)>, StepError> {
        let (values, new) = self.new_settings()?;
        let key = env_var("license_key");
        let has_key = self
            .existing
            .settings
            .as_ref()
            .is_some_and(|file| file.get(&key) == Some(values.license_key.as_str()));
        let id = values
            .instance_id
            .filter(|id| !self.existing.instance_ids.contains(id))
            .map(|id| (env_var("instance_id"), id.to_string()));
        let license =
            (!has_key && !new.from_files.contains(&key)).then(|| (key, values.license_key.clone()));
        Ok(id.into_iter().chain(license).collect())
    }

    /// Stops when a settings file an uninstall left isn't the install's to write and doesn't name
    /// this setup. The server would run, and Scanopy Cloud would never see the setup installed.
    /// Everything to change is in one message, so the next run works.
    fn check_kept_file(&self) -> Result<(), StepError> {
        let (_, new) = self.new_settings()?;
        if new.file.is_some() || self.existing.installed.is_some() {
            return Ok(());
        }
        let add = self.lines_to_add()?;
        if !add.iter().any(|(key, _)| *key == env_var("instance_id")) {
            return Ok(());
        }
        let file = self.existing.file.display();
        let mut keep = self.how_to_add(&add, &file.to_string());
        let key = env_var("license_key");
        if new.from_files.contains(&key) {
            keep.push_str(&format!(
                "\n      The server reads its license key from the file {key}_FILE names. Put this \
                 command's key in that file."
            ));
        }
        if let Some(lacks) = self.compose_problem()? {
            keep.push_str(&format!("\n      {lacks}"));
        }
        let others: Vec<_> = new
            .differs
            .into_iter()
            .filter(|name| *name != key)
            .collect();
        if !others.is_empty() {
            keep.push_str(&format!(
                "\n      The setup also has other values for {}. Change the ones you want.",
                others.join(", ")
            ));
        }
        let organization = if self.existing.other_organization(&self.license_key) {
            " Its license key is for another organization than the one in this command."
        } else {
            ""
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "an uninstalled server left {file}, which was edited or written by an earlier \
                 release, so the install doesn't change it. It isn't set up for the server in this \
                 command.{organization} Nothing was changed.\n    \
                 To keep that server's database, change the file, then run this again:\n      {keep}\n    \
                 To start with an empty database, {}",
                self.fresh_start()
            ),
        ))
    }

    /// Tells the user to add `lines` to `file`. The license key is only named.
    fn how_to_add(&self, lines: &[(String, String)], file: &str) -> String {
        let place = if cfg!(windows) { "start" } else { "end" };
        let license_key = env_var("license_key");
        let shown: String = lines
            .iter()
            .map(|(key, value)| {
                if *key == license_key {
                    format!("\n        {key}=<the license key in this command>")
                } else {
                    format!("\n        {key}={value}")
                }
            })
            .collect();
        format!("Add at the {place} of {file}:{shown}")
    }

    /// How to delete an earlier server's data. The settings file can hold the only copy of its
    /// database's password.
    fn fresh_start(&self) -> String {
        let folder = self.compose_folder();
        let own = "This deletes every host, scan and user the earlier server recorded.";
        if self.args.docker {
            let stack = self.existing.stack.clone().unwrap_or_else(|| {
                ComposeStack::from_settings(
                    folder.to_string_lossy().into_owned(),
                    &SettingsFile::default(),
                )
            });
            format!(
                "delete its volume with `sudo docker volume rm {}` and move {} aside, then run this \
                 again. {own}",
                database_volume(&stack.project),
                folder.display()
            )
        } else {
            format!(
                "run `scanopy server uninstall --purge`, then run this again. {own} Moving the file \
                 aside instead also moves the only copy of the database's password"
            )
        }
    }

    /// Says what happens to a settings file the host already has. It names settings, never their
    /// values.
    fn print_settings_change(&self) -> Result<(), StepError> {
        let (_, new) = self.new_settings()?;
        let file = self.existing.file.display();
        if let Some(suffix) = &new.backup_suffix {
            println!("    The earlier settings are saved as {file}.{suffix}.");
        }
        if new.file.is_none() {
            println!(
                "    {file} was edited, or written by an earlier release, so the install leaves it as it is."
            );
            if !new.differs.is_empty() {
                println!(
                    "    The setup has other values for {}. To use them, edit {file}.",
                    new.differs.join(", ")
                );
            }
        }
        if !new.from_files.is_empty() {
            println!(
                "    The server reads {} from a file of its own, so the install didn't set it. To \
                 change it, edit the file that setting's _FILE variable names.",
                new.from_files.join(", ")
            );
        }
        Ok(())
    }

    /// Why the compose file an earlier install left can't start this server, and what to do.
    fn compose_problem(&self) -> Result<Option<String>, StepError> {
        let fetched = self.fetched()?;
        let Some(stack) = &self.existing.stack else {
            return Ok(None);
        };
        let folder = std::path::Path::new(&stack.folder);
        let own = stack
            .files
            .iter()
            .map(|file| folder.join(file))
            .find(|file| file.file_name().is_some_and(|name| name == COMPOSE_FILE));
        // The install brings back a file that is gone, whatever overrides are still there.
        if own.is_some_and(|file| !file.is_file()) {
            return Ok(None);
        }
        let writes = self.new_settings()?.1.file.is_some();
        let lacks = compose_lacks(&compose_text(stack)?, &fetched.settings, writes);
        Ok(lacks.map(|lacks| {
            format!(
                "The compose file in {} is from an older release and {lacks}. Rename it, and the \
                 install gets the current one. Then copy your changes over.",
                stack.folder
            )
        }))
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
        if cfg!(windows) {
            // Before a step reads the settings file.
            steps.insert(2, Box::new(LimitDataFolder));
        }
        if self.args.docker {
            steps.push(Box::new(DockerReady));
        } else {
            steps.push(Box::new(ServiceManagerPresent));
        }
        steps.push(Box::new(ServerPortFree));
        if self.offline_folder().is_some() {
            steps.push(Box::new(LoadSettings));
        } else {
            steps.push(Box::new(FetchSettings));
        }
        steps.push(Box::new(CheckSecrets));
        steps.push(Box::new(EarlierServerKept));
        steps.push(Box::new(ComposeFileFits));
        if self.offline_folder().is_some() {
            steps.push(Box::new(FolderMatchesHost));
        }
        if !self.args.docker {
            steps.push(Box::new(PostgresqlReady));
        }
        if cfg!(windows) {
            // Again, since the steps before can take minutes. The script writes its first files right after.
            steps.push(Box::new(LimitDataFolder));
        }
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
    let own = settings.existing.settings.as_ref();
    let secrets: Vec<String> = [
        Some(settings.license_key.as_str()),
        args.smtp_password.as_deref(),
        args.database_password.as_deref(),
        Some(settings.new_database_password.as_str()),
        own.and_then(|file| file.get(&env_var("smtp_password"))),
        own.and_then(|file| file.get(POSTGRES_PASSWORD_VAR)),
        own.and_then(|file| file.get(&env_var("database_url"))),
    ]
    .into_iter()
    .flatten()
    // A database URL holds the password percent-encoded.
    .flat_map(|secret| [secret.to_string(), urlencoding::encode(secret).into_owned()])
    .collect();
    diagnostics.save_and_print(&secrets.iter().map(String::as_str).collect::<Vec<_>>());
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
        if ctx.settings.existing.installed.is_some()
            && upgrade::running_release(SERVER_PORT).await.is_some()
        {
            println!("    A Scanopy server already runs here.");
            return Ok(());
        }
        Err(StepError::new(
            InstallFailure::PortInUse,
            format!("another process listens on port {SERVER_PORT}"),
        ))
    }
}

#[cfg(test)]
mod tests;

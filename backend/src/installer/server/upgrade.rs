//! `scanopy server upgrade`: move the installed server to the latest release by the method it was
//! installed with, wait for it to answer, then move its integrated daemon to the same release.
//!
//! Online, the release comes from the network. Air-gapped, `scanopy server download` fills a new
//! folder with the release, and the upgrade runs inside that folder once it is copied over, as the
//! install does.

use std::path::PathBuf;
use std::process::Command;

use anyhow::Result;
use async_trait::async_trait;
use clap::Args;

use super::uninstall::{LINUX_PROGRAM_DIR, compose_projects, server_service};
use super::{WaitHealthy, copied_folder};
use crate::installer::cli::DownloadArgs;
use crate::installer::daemon::install::daemon_asset;
use crate::installer::daemon::integrated_daemon;
use crate::installer::daemon::upgrade as daemon_upgrade;
use crate::installer::data_folder::LimitDataFolder;
use crate::installer::download::ReleaseSource;
use crate::installer::preflight::Elevated;
use crate::installer::report::{InstallFailure, InstallStage, InstallTarget};
use crate::installer::runner::{
    Install, InstallContext, InstallStep, Platform, StepError, StepResultExt, failure_line,
};
use crate::installer::service_manager;
use crate::server::daemons::r#impl::install_artifacts::DaemonBundleFile;
use crate::server::launch::SERVICE_EXE;
use crate::server::license::install_artifacts::{
    IMAGES_ARCHIVE, ServerInstallSettings, WINDOWS_SERVER_ASSET,
};

/// The binary the air-gapped Linux download saves the server and its daemon as.
const LINUX_FOLDER_SERVER: &str = "scanopy-server";
const LINUX_FOLDER_DAEMON: &str = "scanopy-daemon";

#[derive(Args)]
pub struct ServerUpgradeArgs {
    #[command(flatten)]
    pub download: DownloadArgs,
}

/// How the server on this host was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InstalledServer {
    /// A Compose stack, by its project name and the files it was started from.
    Compose {
        project: String,
        files: Vec<PathBuf>,
    },
    /// The binary, run by the service at `binary`.
    Binary { binary: PathBuf },
}

/// What the upgrade's steps read and fill in.
pub(super) struct ServerUpgrade {
    /// Where an online upgrade downloads from.
    source: ReleaseSource,
    /// The copied folder an air-gapped upgrade reads the release from.
    folder: Option<PathBuf>,
    pub(super) installed: Option<InstalledServer>,
    /// The new server binary, once fetched, for a binary install.
    staged: Option<PathBuf>,
    /// Holds a downloaded binary until the upgrade ends.
    download_dir: Option<tempfile::TempDir>,
}

impl ServerUpgrade {
    fn installed(&self) -> Result<&InstalledServer, StepError> {
        self.installed.as_ref().ok_or_else(|| {
            StepError::new(InstallFailure::SettingsMissing, "no installed server found")
        })
    }

    /// The compose command for the installed stack, run from its folder, where its `.env` is.
    fn compose(project: &str, files: &[PathBuf]) -> Command {
        let mut command = Command::new("docker");
        command.args(["compose", "-p", project]);
        for file in files {
            command.arg("-f").arg(file);
        }
        if let Some(dir) = files.first().and_then(|f| f.parent()) {
            command.current_dir(dir);
        }
        command
    }
}

/// Run a command whose output goes to the terminal, failing as `failure` when it stops.
fn run(mut command: Command, failure: InstallFailure, what: &str) -> Result<(), StepError> {
    let status = command
        .status()
        .map_err(|e| StepError::new(failure, format!("couldn't run {what}: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(StepError::new(
            failure,
            format!("{what} stopped ({status}); its output is above"),
        ))
    }
}

/// The server installed on this host: a Compose stack started from the server's compose file, else
/// the binary install's program.
fn find_installed() -> Option<InstalledServer> {
    if let Some((project, files)) = compose_projects().into_iter().next() {
        return Some(InstalledServer::Compose { project, files });
    }
    let binary = if cfg!(windows) {
        PathBuf::from(std::env::var_os("ProgramFiles")?)
            .join("Scanopy")
            .join(SERVICE_EXE)
    } else {
        server_service().bin_path
    };
    binary
        .is_file()
        .then_some(InstalledServer::Binary { binary })
}

/// Stops an air-gapped upgrade whose folder was downloaded for another architecture, before it
/// touches the server. The download takes the architecture the server's setup saved, which the
/// install already checked, so this catches a setup edited after the install.
struct FolderForThisHost;

#[async_trait]
impl InstallStep<ServerUpgrade> for FolderForThisHost {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the folder was downloaded for this server"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let Some(folder) = &ctx.settings.folder else {
            return Ok(());
        };
        let path = folder.join(super::download::SETTINGS_FILE);
        let setup = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ServerInstallSettings>(&bytes).ok())
            .ok_or_else(|| {
                StepError::new(
                    InstallFailure::SettingsMissing,
                    format!(
                        "{} isn't a readable setup. Run the download command again and copy its folder over.",
                        path.display()
                    ),
                )
            })?;
        let host = std::env::consts::ARCH;
        let downloaded = setup.arch.uname();
        if downloaded != host {
            return Err(StepError::new(
                InstallFailure::FolderMismatch,
                format!(
                    "{} was downloaded for {downloaded}, and this server is {host}. Nothing was \
                     changed. Open the server's setup in Scanopy, pick {host}, and download again.",
                    folder.display()
                ),
            ));
        }
        Ok(())
    }
}

/// Finds how the server was installed.
struct FindServer;

#[async_trait]
impl InstallStep<ServerUpgrade> for FindServer {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Finding the installed server"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let installed = find_installed().ok_or_else(|| {
            StepError::new(
                InstallFailure::CommandInvalid,
                format!(
                    "no Scanopy server is installed on this host: no Compose stack from the server's \
                     compose file, and no binary in {LINUX_PROGRAM_DIR} or Program Files. Run \
                     `scanopy server install` instead."
                ),
            )
        })?;
        if let (InstalledServer::Compose { .. }, Some(folder)) = (&installed, &ctx.settings.folder)
            && !folder.join(IMAGES_ARCHIVE).is_file()
        {
            return Err(StepError::new(
                InstallFailure::CommandInvalid,
                format!(
                    "the server runs in Docker, and {} has no {IMAGES_ARCHIVE}. Run the download \
                     again with the Docker Compose install picked in the Scanopy setup.",
                    folder.display()
                ),
            ));
        }
        ctx.settings.installed = Some(installed);
        Ok(())
    }
}

/// Gets the new release: pulls or loads the images, or fetches the server binary.
struct FetchRelease;

#[async_trait]
impl InstallStep<ServerUpgrade> for FetchRelease {
    fn stage(&self) -> InstallStage {
        InstallStage::Download
    }
    fn describe(&self) -> &'static str {
        "Getting the new release"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let upgrade = &mut ctx.settings;
        let download_failed =
            InstallFailure::DownloadFailed(crate::installer::network::NetworkProblem::Connect);
        match (upgrade.installed()?.clone(), upgrade.folder.clone()) {
            (InstalledServer::Compose { .. }, Some(folder)) => {
                let mut load = Command::new("docker");
                load.args(["load", "-i"]).arg(folder.join(IMAGES_ARCHIVE));
                run(load, InstallFailure::WriteFailed, "docker load")
            }
            (InstalledServer::Compose { project, files }, None) => {
                let mut pull = ServerUpgrade::compose(&project, &files);
                pull.arg("pull");
                run(pull, download_failed, "docker compose pull")
            }
            (InstalledServer::Binary { .. }, Some(folder)) => {
                let name = if cfg!(windows) {
                    WINDOWS_SERVER_ASSET
                } else {
                    LINUX_FOLDER_SERVER
                };
                let binary = folder.join(name);
                if !binary.is_file() {
                    return Err(StepError::new(
                        InstallFailure::CommandInvalid,
                        format!(
                            "{} has no {name}. Run the download again with the binary install \
                             picked in the Scanopy setup.",
                            folder.display()
                        ),
                    ));
                }
                upgrade.staged = Some(binary);
                Ok(())
            }
            (InstalledServer::Binary { .. }, None) => {
                let asset = server_asset()?;
                let dir = tempfile::tempdir().or_fail(InstallFailure::WriteFailed)?;
                let binary = upgrade.source.fetch(&asset, dir.path()).await?;
                upgrade.staged = Some(binary);
                upgrade.download_dir = Some(dir);
                Ok(())
            }
        }
    }
}

/// The server binary's release asset for this host.
fn server_asset() -> Result<String, StepError> {
    if cfg!(windows) {
        return Ok(WINDOWS_SERVER_ASSET.to_string());
    }
    // The daemon's asset names the same OS and architecture the server's does.
    let daemon = daemon_asset()?;
    Ok(daemon.replacen("scanopy-daemon", "scanopy-server", 1))
}

/// Starts the server on the new release: recreates the containers, or swaps the binary and
/// restarts the service.
struct Replace;

#[async_trait]
impl InstallStep<ServerUpgrade> for Replace {
    fn stage(&self) -> InstallStage {
        InstallStage::Service
    }
    fn describe(&self) -> &'static str {
        "Starting the server on the new release"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let upgrade = &ctx.settings;
        match upgrade.installed()? {
            InstalledServer::Compose { project, files } => {
                let mut up = ServerUpgrade::compose(project, files);
                up.args(["up", "-d"]);
                if upgrade.folder.is_some() {
                    up.args(["--pull", "never"]);
                }
                run(up, InstallFailure::Crashed, "docker compose up")
            }
            InstalledServer::Binary { binary } => {
                let staged = upgrade.staged.as_deref().ok_or_else(|| {
                    StepError::new(InstallFailure::SettingsMissing, "no new binary fetched")
                })?;
                // Renaming swaps the file the service starts from, which both platforms allow while
                // the old one runs.
                crate::installer::daemon::place_binary_from(staged, binary)
                    .or_fail(InstallFailure::WriteFailed)?;
                service_manager::restart_service(&server_service())
                    .or_fail(InstallFailure::ServiceRegisterFailed)?;
                // The program this upgrade replaced, and any an earlier one left.
                crate::installer::daemon::remove_retired_binaries(binary);
                Ok(())
            }
        }
    }
}

/// Moves a binary install's integrated daemon to the release the server moved to. A Compose
/// install's daemon is a container in the stack, which the server's step recreated. The server
/// already runs the new release, so a daemon that fails to move is a warning.
struct UpgradeIntegratedDaemon;

#[async_trait]
impl InstallStep<ServerUpgrade> for UpgradeIntegratedDaemon {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Upgrading the integrated daemon"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let upgrade = &ctx.settings;
        let daemon = match upgrade.installed()? {
            InstalledServer::Compose { .. } => None,
            InstalledServer::Binary { .. } => integrated_daemon(),
        };
        let Some(daemon) = daemon else {
            println!("    No integrated daemon runs from a binary on this host.");
            return Ok(());
        };
        let slot = daemon.slot;
        let result = match &upgrade.folder {
            Some(folder) => {
                let name = if cfg!(windows) {
                    DaemonBundleFile::WindowsExe.to_string()
                } else {
                    LINUX_FOLDER_DAEMON.to_string()
                };
                daemon_upgrade::upgrade_from(&folder.join(name), Some(&slot))
            }
            None => daemon_upgrade::run_upgrade(Some(slot.clone()), upgrade.source.clone()).await,
        };
        result.map_err(|e| {
            StepError::warning(
                InstallFailure::ServiceRegisterFailed,
                format!("{e:#}. Run `scanopy daemon upgrade --instance {slot}` to retry it."),
            )
        })
    }
}

pub(super) fn steps() -> Install<ServerUpgrade> {
    let mut upgrade = Install {
        target: InstallTarget::Server,
        steps: vec![
            Box::new(Elevated),
            Box::new(FindServer),
            Box::new(FolderForThisHost),
            Box::new(FetchRelease),
            Box::new(Replace),
            Box::new(WaitHealthy),
            Box::new(UpgradeIntegratedDaemon),
        ],
    };
    if cfg!(windows) {
        upgrade.steps.insert(2, Box::new(LimitDataFolder));
    }
    upgrade
}

/// Upgrade the server on this host: `scanopy server upgrade`.
pub async fn run_upgrade(args: ServerUpgradeArgs) -> Result<()> {
    let folder = copied_folder(args.download.release_dir.as_deref());
    let mut ctx = InstallContext {
        settings: ServerUpgrade {
            source: args.download.source(),
            folder,
            installed: None,
            staged: None,
            download_dir: None,
        },
        platform: Platform::current(),
        // The upgraded server reports its version to Scanopy Cloud itself once it starts.
        reporter: None,
    };
    steps()
        .run(&mut ctx)
        .await
        .map_err(|e| anyhow::anyhow!(failure_line(&e, InstallTarget::Server, &[])))?;
    // The Scanopy setup asks an air-gapped server's owner which release this line names.
    match running_release().await {
        Some(release) => println!(
            "Scanopy server upgraded. It runs {release} and answers at http://localhost:{}.",
            super::SERVER_PORT
        ),
        None => println!(
            "Scanopy server upgraded. It answers at http://localhost:{}.",
            super::SERVER_PORT
        ),
    }
    Ok(())
}

/// The release the server names on its health check (`Scanopy Server 0.20.6`).
async fn running_release() -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Health {
        data: String,
    }
    let client = crate::server::shared::outbound::local_client()
        .build()
        .ok()?;
    let url = format!("http://127.0.0.1:{}/api/health", super::SERVER_PORT);
    let health: Health = client.get(url).send().await.ok()?.json().await.ok()?;
    Some(health.data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installer::report::InstallOutcome;
    use crate::installer::report::InstallReportRequest;
    use crate::installer::runner::Reporter;
    use crate::server::license::install_artifacts::ServerArch;
    use std::sync::{Arc, Mutex};

    struct Recorder(Arc<Mutex<Vec<InstallReportRequest>>>);

    #[async_trait]
    impl Reporter for Recorder {
        async fn report(&self, report: InstallReportRequest) {
            self.0.lock().unwrap().push(report);
        }
    }

    fn context(
        reports: &Arc<Mutex<Vec<InstallReportRequest>>>,
        elevated: bool,
    ) -> InstallContext<ServerUpgrade> {
        InstallContext {
            settings: ServerUpgrade {
                source: ReleaseSource::Online { gateway: false },
                folder: None,
                installed: None,
                staged: None,
                download_dir: None,
            },
            platform: Platform {
                elevated,
                interactive: false,
            },
            reporter: Some(Box::new(Recorder(reports.clone()))),
        }
    }

    /// The upgrade checks the host before it touches anything, gets the release before it stops
    /// the server, and waits for the server before it moves the daemon.
    #[test]
    fn the_upgrade_gets_the_release_before_it_replaces_the_server() {
        let stages: Vec<InstallStage> = steps().steps.iter().map(|s| s.stage()).collect();
        let mut sorted = stages.clone();
        sorted.sort();
        assert_eq!(stages, sorted, "steps run in stage order");
        let position = |stage| stages.iter().position(|s| *s == stage).unwrap();
        assert!(position(InstallStage::Download) < position(InstallStage::Service));
    }

    /// Without administrator rights the upgrade stops at its first step and reports why, before it
    /// looks for the server.
    #[tokio::test]
    async fn an_unelevated_upgrade_stops_and_reports_before_touching_the_server() {
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = context(&reports, false);
        let err = steps().run(&mut ctx).await.unwrap_err();
        assert_eq!(err.failure, InstallFailure::NotElevated);
        assert!(ctx.settings.installed.is_none());
        let reports = reports.lock().unwrap();
        assert_eq!(
            reports.last().map(|r| r.outcome),
            Some(InstallOutcome::Failed(InstallFailure::NotElevated))
        );
    }
    /// A folder downloaded for another architecture fails the check, which runs before the
    /// release is loaded or the server replaced.
    #[tokio::test]
    async fn a_folder_for_another_architecture_stops_before_touching_the_server() {
        let folder = tempfile::tempdir().unwrap();
        let other = if std::env::consts::ARCH == ServerArch::Arm64.uname() {
            ServerArch::Amd64
        } else {
            ServerArch::Arm64
        };
        let setup = ServerInstallSettings {
            air_gapped: true,
            arch: other,
            ..Default::default()
        };
        std::fs::write(
            folder
                .path()
                .join(crate::installer::server::download::SETTINGS_FILE),
            serde_json::to_vec(&setup).unwrap(),
        )
        .unwrap();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = context(&reports, true);
        ctx.settings.folder = Some(folder.path().to_path_buf());
        let err = FolderForThisHost.run(&mut ctx).await.unwrap_err();
        assert_eq!(err.failure, InstallFailure::FolderMismatch);
        assert!(err.to_string().contains(other.uname()), "{err}");
        let names: Vec<_> = steps().steps.iter().map(|s| s.describe()).collect();
        let at = |d: &str| names.iter().position(|n| *n == d).unwrap();
        assert!(at(FolderForThisHost.describe()) < at(FetchRelease.describe()));
    }
}

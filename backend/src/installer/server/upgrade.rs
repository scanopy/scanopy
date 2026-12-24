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
use super::{
    RunsThisRelease, WaitHealthy, copied_folder, require_file, server_env_file, server_file,
};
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
use crate::server::daemons::r#impl::install_artifacts::DAEMON_BUNDLE_FOLDER;
use crate::server::launch::SERVICE_EXE;
use crate::server::license::install_artifacts::{COMPOSE_FILE, InstallMethod};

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

impl InstalledServer {
    pub(super) fn method(&self) -> InstallMethod {
        InstallMethod::from_docker(matches!(self, Self::Compose { .. }))
    }

    /// The settings file the install wrote.
    pub(super) fn env_file(&self) -> Option<PathBuf> {
        match self {
            Self::Compose { files, .. } => Some(files.first()?.parent()?.join(".env")),
            Self::Binary { .. } => server_env_file(),
        }
    }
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
/// the binary install's program. An error when Docker can't list its stacks and there is no program.
pub(super) fn find_installed() -> anyhow::Result<Option<InstalledServer>> {
    let stacks = compose_projects();
    if let Ok(stacks) = &stacks
        && let Some(stack) = stacks.first()
    {
        return Ok(Some(InstalledServer::Compose {
            project: stack.project.clone(),
            files: stack.config_files.clone(),
        }));
    }
    let binary = if cfg!(windows) {
        std::env::var_os("ProgramFiles")
            .map(|folder| PathBuf::from(folder).join("Scanopy").join(SERVICE_EXE))
    } else {
        Some(server_service().bin_path)
    };
    match binary.filter(|binary| binary.is_file()) {
        Some(binary) => Ok(Some(InstalledServer::Binary { binary })),
        None => stacks.map(|_| None),
    }
}

/// Stops an upgrade of a stack whose containers don't name their compose file: `docker compose`
/// would take the one in the current folder, or none.
fn check_compose_files(installed: &InstalledServer) -> Result<(), StepError> {
    match installed {
        InstalledServer::Compose { project, files } if files.is_empty() => Err(StepError::new(
            InstallFailure::CommandInvalid,
            format!(
                "the containers of the Compose stack '{project}' don't say which compose file they \
                 were started from. Nothing was changed. Run `docker compose -f {COMPOSE_FILE} \
                 pull` and `docker compose -f {COMPOSE_FILE} up -d` in that file's folder instead"
            ),
        )),
        _ => Ok(()),
    }
}

/// Stops an air-gapped upgrade whose folder lacks the installed server's new release, before it
/// touches the server.
struct FolderHasRelease;

#[async_trait]
impl InstallStep<ServerUpgrade> for FolderHasRelease {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the folder has this server's files"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerUpgrade>) -> Result<(), StepError> {
        let upgrade = &ctx.settings;
        let Some(folder) = &upgrade.folder else {
            return Ok(());
        };
        require_file(folder, &server_file(upgrade.installed()?.method())?)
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
        let found = find_installed().map_err(|e| {
            StepError::new(
                InstallFailure::DockerPermission,
                format!("{e:#}. Nothing was changed"),
            )
        })?;
        let installed = found.ok_or_else(|| {
            StepError::new(
                InstallFailure::CommandInvalid,
                format!(
                    "no Scanopy server is installed on this host: no Compose stack from the server's \
                     compose file, and no binary in {LINUX_PROGRAM_DIR} or Program Files. Run \
                     `scanopy server install` instead."
                ),
            )
        })?;
        check_compose_files(&installed)?;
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
        let installed = upgrade.installed()?.clone();
        let file = server_file(installed.method())?;
        match (installed, upgrade.folder.clone()) {
            (InstalledServer::Compose { .. }, Some(folder)) => {
                let mut load = Command::new("docker");
                load.args(["load", "-i"]).arg(folder.join(file));
                run(load, InstallFailure::WriteFailed, "docker load")
            }
            (InstalledServer::Compose { project, files }, None) => {
                let mut pull = ServerUpgrade::compose(&project, &files);
                pull.arg("pull");
                run(pull, download_failed, "docker compose pull")
            }
            (InstalledServer::Binary { .. }, Some(folder)) => {
                upgrade.staged = Some(folder.join(file));
                Ok(())
            }
            (InstalledServer::Binary { .. }, None) => {
                let dir = tempfile::tempdir().or_fail(InstallFailure::WriteFailed)?;
                let binary = upgrade.source.fetch(&file, dir.path()).await?;
                upgrade.staged = Some(binary);
                upgrade.download_dir = Some(dir);
                Ok(())
            }
        }
    }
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
                run(
                    up,
                    InstallFailure::ServiceRegisterFailed,
                    "docker compose up",
                )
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
            Some(folder) => daemon_asset()
                .map_err(anyhow::Error::from)
                .and_then(|asset| {
                    let daemons = folder.join(DAEMON_BUNDLE_FOLDER);
                    daemon_upgrade::upgrade_from(&daemons.join(asset), Some(&slot))
                }),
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
            Box::new(FolderHasRelease),
            Box::new(FetchRelease),
            Box::new(Replace),
            Box::new(WaitHealthy),
            Box::new(RunsThisRelease),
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
    match running_release(super::SERVER_PORT).await {
        Some(release) => println!(
            "Scanopy server upgraded. It runs Scanopy Server {release} and answers at http://localhost:{}.",
            super::SERVER_PORT
        ),
        None => println!(
            "Scanopy server upgraded. It answers at http://localhost:{}.",
            super::SERVER_PORT
        ),
    }
    Ok(())
}

/// The answer to the health check on this host's `port`. None when nothing answers in time: another
/// program can hold the port and never answer.
pub(super) async fn ask_health(port: u16) -> Option<reqwest::Response> {
    crate::server::shared::outbound::local_client()
        .timeout(super::HEALTH_POLL)
        .build()
        .ok()?
        .get(format!("http://127.0.0.1:{port}/api/health"))
        .send()
        .await
        .ok()
}

/// The release the server on this host's `port` names on its health check, as `Scanopy Server
/// 0.20.6`. None when nothing there does.
pub(super) async fn running_release(port: u16) -> Option<semver::Version> {
    #[derive(serde::Deserialize)]
    struct Health {
        data: String,
    }
    let health: Health = ask_health(port).await?.json().await.ok()?;
    semver::Version::parse(health.data.strip_prefix("Scanopy Server ")?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installer::report::InstallOutcome;
    use crate::installer::report::InstallReportRequest;
    use crate::installer::runner::Reporter;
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

    /// `docker compose` without a file takes the current folder's, which can be another stack's.
    #[test]
    fn a_stack_without_its_compose_file_is_not_upgraded() {
        let stack = |files| InstalledServer::Compose {
            project: "own".to_string(),
            files,
        };
        assert!(check_compose_files(&stack(vec![PathBuf::from(COMPOSE_FILE)])).is_ok());
        let err = check_compose_files(&stack(Vec::new())).unwrap_err();
        assert_eq!(err.failure, InstallFailure::CommandInvalid);
        let text = err.detail;
        assert!(
            text.contains("'own'") && text.contains(COMPOSE_FILE),
            "{text}"
        );
    }

    /// A folder without this host's server file fails the check, which runs before the release is
    /// loaded or the server replaced.
    #[tokio::test]
    async fn a_folder_without_this_servers_files_stops_before_touching_the_server() {
        let folder = tempfile::tempdir().unwrap();
        let mut ctx = context(&Arc::new(Mutex::new(Vec::new())), true);
        ctx.settings.folder = Some(folder.path().to_path_buf());
        for installed in [
            InstalledServer::Compose {
                project: "scanopy".to_string(),
                files: Vec::new(),
            },
            InstalledServer::Binary {
                binary: PathBuf::from("scanopy-server"),
            },
        ] {
            let file = server_file(installed.method()).unwrap();
            ctx.settings.installed = Some(installed);
            let err = FolderHasRelease.run(&mut ctx).await.unwrap_err();
            assert_eq!(err.failure, InstallFailure::FolderMismatch);
            std::fs::write(folder.path().join(&file), b"release").unwrap();
            assert!(FolderHasRelease.run(&mut ctx).await.is_ok(), "{file}");
        }
        let names: Vec<_> = steps().steps.iter().map(|s| s.describe()).collect();
        let at = |d: &str| names.iter().position(|n| *n == d).unwrap();
        assert!(at(FolderHasRelease.describe()) < at(FetchRelease.describe()));
    }
}

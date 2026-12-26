//! The `scanopy` installer CLI: `scanopy daemon install`, `scanopy daemon upgrade` and the rest.
//!
//! It downloads the daemon or server release, checks it against the release's checksums, and
//! installs it with the same engine the daemon's own `install` subcommand runs.

use std::path::Path;

use anyhow::Context;
use async_trait::async_trait;
use clap::{Args, Parser, Subcommand};

use crate::daemon::shared::config::{InstallArgs, RestartArgs, UninstallArgs};
use crate::installer::download::ReleaseSource;
use crate::installer::report::InstallStage;
use crate::installer::runner::{InstallContext, InstallStep, StepError};
use crate::installer::service_manager::default_bin_dir;
use crate::server::daemons::r#impl::install_artifacts::{CliSource, UNIX_CLI, WINDOWS_CLI};
use crate::server::daemons::r#impl::version::own_version;

#[derive(Parser)]
#[command(
    name = "scanopy",
    version,
    about = "Install and manage Scanopy daemons and servers"
)]
pub struct Cli {
    #[command(subcommand)]
    pub target: Target,
}

// `Server` carries the server subcommands and dwarfs `Daemon`; boxing it is incompatible with
// clap's Subcommand derive, and the enum is built once at parse time.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
pub enum Target {
    /// Install, upgrade and manage the Scanopy daemons on this host.
    #[command(subcommand)]
    Daemon(DaemonCommand),
    /// Install a licensed Scanopy server on this host.
    #[command(subcommand)]
    Server(ServerCommand),
    /// Give your AI agent access to Scanopy. AI clients start this themselves: run `scanopy mcp
    /// install` to add it to them.
    // Hidden while `Feature::McpServer` is Coming soon. Unhide it in the same change.
    #[command(hide = true)]
    Mcp(crate::installer::mcp::McpArgs),
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Fetch the setup saved in Scanopy Cloud for the license key, install the server with it,
    /// and wait for it to start.
    Install(crate::installer::server::ServerInstallArgs),
    /// Download what an air-gapped server installs from into a scanopy folder, on a machine with
    /// internet access.
    Download(crate::installer::server::download::ServerDownloadArgs),
    /// Stop and remove the server and its integrated daemon. Its data stays unless --purge is given.
    Uninstall(crate::installer::server::uninstall::ServerUninstallArgs),
    /// Move the installed server and its integrated daemon to the latest release, and wait for it to
    /// start. Air-gapped, run it inside a folder `scanopy server download` filled.
    Upgrade(crate::installer::server::upgrade::ServerUpgradeArgs),
    /// Save the server's service record, logs and containers' logs into one file for a bug report.
    Diagnose,
    /// Save PostgreSQL's packages for every release and architecture an air-gapped server installs
    /// on, for the release job to attach. Needs Docker.
    #[command(hide = true)]
    PackagePostgresql(crate::installer::server::package_postgresql::PackagePostgresqlArgs),
}

/// `DaemonCommand::Install` flattens every daemon flag; it is parsed once, so its size is harmless.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
pub enum DaemonCommand {
    /// Download the daemon, install it as a system service and connect it to its server.
    Install(CliInstallArgs),
    /// Download the daemon for every platform into a `daemon-bundle` folder, for a host with no
    /// outbound access to install from.
    Download(crate::installer::daemon::download::DaemonDownloadArgs),
    /// Download the latest daemon and restart the daemons on this host onto it.
    Upgrade(UpgradeArgs),
    /// Stop and remove a daemon's system service and delete its configuration.
    Uninstall(UninstallArgs),
    /// Restart an installed daemon's system service.
    Restart(RestartArgs),
    /// List the Scanopy daemons installed on this host.
    List,
    /// Save a daemon's log and its service manager's record into one file for a bug report.
    Diagnose(DiagnoseArgs),
}

#[derive(Args)]
pub struct DiagnoseArgs {
    /// Which installed daemon: its daemon id, name, slot or service id (see `scanopy daemon
    /// list`). Every daemon on this host when left out.
    #[arg(long)]
    pub instance: Option<String>,
}

#[derive(Args)]
pub struct DownloadArgs {
    /// Download from GitHub only, skipping get.scanopy.net.
    #[arg(long)]
    pub no_download_gateway: bool,
    /// Install from a folder holding release assets and their `SHA256SUMS` instead of
    /// downloading. A local build is tested this way before it is released. Defaults to
    /// `SCANOPY_RELEASE_DIR`.
    #[arg(long, hide = true)]
    pub release_dir: Option<std::path::PathBuf>,
}

impl DownloadArgs {
    pub(crate) fn source(&self) -> ReleaseSource {
        match crate::installer::download::release_dir(self.release_dir.as_deref()) {
            Some(dir) => ReleaseSource::Dir(dir),
            None => ReleaseSource::Online {
                gateway: !self.no_download_gateway,
            },
        }
    }
}

#[derive(Args)]
pub struct CliInstallArgs {
    #[command(flatten)]
    pub install: InstallArgs,
    #[command(flatten)]
    pub download: DownloadArgs,
}

#[derive(Args)]
pub struct UpgradeArgs {
    /// Which installed daemon to restart: its daemon id, name, slot, or service id. Without it,
    /// every daemon on this host restarts, since they share one binary.
    #[arg(long)]
    pub instance: Option<String>,
    #[command(flatten)]
    pub download: DownloadArgs,
}

/// Whether npx runs this copy: npm clears the cache it's in.
pub(crate) fn is_npx_copy(exe: &Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "_npx")
}

/// Whether npx runs this process.
pub(crate) fn runs_through_npx() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_npx_copy(&exe))
}

/// Puts the copy npx runs where the install script puts the CLI, so the host has the `scanopy`
/// command that restarts and diagnoses what this install sets up. It runs before the checks that
/// can stop the install, as the script does. Never stops the install itself.
pub(crate) struct KeepCli;

#[async_trait]
impl<S: Send> InstallStep<S> for KeepCli {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Adding the scanopy command"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        keep_npx_copy().await;
        Ok(())
    }
}

/// Puts the copy npx runs where the install script puts the CLI, and prints what it kept instead.
pub(crate) async fn keep_npx_copy() {
    let dest = default_bin_dir().join(format!("scanopy{}", std::env::consts::EXE_SUFFIX));
    let kept = match std::env::current_exe() {
        Ok(exe) => {
            let trusted = crate::installer::data_folder::only_administrators_change;
            keep_cli(&exe, &dest, &own_version(), trusted).await
        }
        Err(e) => Err(e.into()),
    };
    if let Some(message) = kept_message(&dest, kept) {
        println!("{message}");
    }
}

/// What the terminal says about `dest`, unless the copy was placed, which prints its own line.
fn kept_message(dest: &Path, kept: anyhow::Result<Kept>) -> Option<String> {
    let dest = dest.display();
    let problem = match kept {
        Ok(Kept::Placed) => return None,
        Ok(Kept::Installed(version)) => {
            return Some(format!("    Kept scanopy {version} at {dest}."));
        }
        Ok(Kept::ChangeableByOthers) => format!(
            "Kept {dest}: it's a link, or an account that isn't an administrator can change it."
        ),
        Ok(Kept::NotScanopy(reason)) => {
            format!("Kept {dest}: it didn't answer with a Scanopy version. {reason}")
        }
        Err(e) => format!("Couldn't add {dest}: {e:#}."),
    };
    let npx = CliSource::Npm.cli();
    let (shown, instead) = if cfg!(windows) {
        (WINDOWS_CLI, npx.windows)
    } else {
        (UNIX_CLI, npx.unix)
    };
    Some(format!(
        "    {problem}\n    Where a command from Scanopy starts with `{shown}`, use `{instead}` instead."
    ))
}

/// What [`keep_cli`] left in the CLI's place.
#[derive(Debug, PartialEq)]
enum Kept {
    Placed,
    /// This release or a newer one was there already.
    Installed(semver::Version),
    /// Not run, since another account could have put it there.
    ChangeableByOthers,
    /// It ran and isn't a Scanopy CLI, for this reason.
    NotScanopy(String),
}

/// Copy `src`, of `version`, to `dest`, unless `dest` holds this release, a newer one, or a file
/// Scanopy didn't put there. An install runs this as an administrator, so it asks a file for its
/// version only once `trusted` says that no other account can change it.
async fn keep_cli(
    src: &Path,
    dest: &Path,
    version: &semver::Version,
    trusted: impl Fn(&Path) -> bool,
) -> anyhow::Result<Kept> {
    if std::fs::symlink_metadata(dest).is_ok() {
        if !trusted(dest) {
            return Ok(Kept::ChangeableByOthers);
        }
        let installed = match cli_version(dest).await {
            Ok(installed) => installed,
            Err(e) => return Ok(Kept::NotScanopy(format!("{e:#}."))),
        };
        if installed >= *version {
            return Ok(Kept::Installed(installed));
        }
    }
    crate::installer::daemon::place_binary_from(src, dest)?;
    Ok(Kept::Placed)
}

/// The release of the Scanopy CLI at `path`.
async fn cli_version(path: &Path) -> anyhow::Result<semver::Version> {
    // A program that isn't ours can wait forever.
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);
    let output = tokio::process::Command::new(path)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(LIMIT, output)
        .await
        .with_context(|| format!("It gave no answer in {} seconds", LIMIT.as_secs()))?
        .context("It didn't start")?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .strip_prefix("scanopy ")
        .and_then(|version| semver::Version::parse(version).ok())
        .context("Another program is there, or the file is damaged")
}

/// Where the copy at `exe` came from. The one `scanopy mcp install` keeps in `kept` for an AI agent
/// came from npx too.
fn source_of(exe: &Path, kept: Option<&Path>) -> CliSource {
    if is_npx_copy(exe) || kept.is_some_and(|folder| exe.starts_with(folder)) {
        CliSource::Npm
    } else {
        CliSource::Script
    }
}

/// `scanopy <args>` as the user of this copy runs it, for a message that names a command.
pub(crate) fn command(args: &str) -> String {
    let kept = crate::installer::mcp::Connection::folder().ok();
    let source = std::env::current_exe()
        .map(|exe| source_of(&exe, kept.as_deref()))
        .unwrap_or_default();
    let cli = source.cli();
    let cli = if cfg!(windows) { cli.windows } else { cli.unix };
    format!("{cli} {args}")
}

pub async fn run(cli: Cli) -> anyhow::Result<()> {
    use crate::daemon::shared::config::DaemonCommand as Engine;
    use crate::installer::daemon;

    #[cfg(unix)]
    crate::installer::sudo::rerun_if_needed(&cli.target);
    match cli.target {
        Target::Mcp(args) => crate::installer::mcp::run(args).await,
        Target::Daemon(command) => match command {
            DaemonCommand::Install(args) => {
                let source = args.download.source();
                daemon::install::run_install(args.install, Some(source)).await
            }
            DaemonCommand::Download(args) => daemon::download::run_download(args).await,
            DaemonCommand::Upgrade(args) => {
                daemon::upgrade::run_upgrade(args.instance, args.download.source()).await
            }
            DaemonCommand::Uninstall(args) => daemon::run_command(Engine::Uninstall(args)).await,
            DaemonCommand::Restart(args) => daemon::run_command(Engine::Restart(args)).await,
            DaemonCommand::List => daemon::run_command(Engine::List).await,
            DaemonCommand::Diagnose(args) => daemon::diagnose::run_diagnose(args.instance).await,
        },
        Target::Server(ServerCommand::Install(args)) => {
            crate::installer::server::run_install(args).await
        }
        Target::Server(ServerCommand::Download(args)) => {
            crate::installer::server::download::run_download(args).await
        }
        Target::Server(ServerCommand::Uninstall(args)) => {
            crate::installer::server::uninstall::run_uninstall(args).await
        }
        Target::Server(ServerCommand::Upgrade(args)) => {
            crate::installer::server::upgrade::run_upgrade(args).await
        }
        Target::Server(ServerCommand::Diagnose) => {
            crate::installer::server::diagnose::run_diagnose().await
        }
        Target::Server(ServerCommand::PackagePostgresql(args)) => {
            crate::installer::server::package_postgresql::run_package_postgresql(args)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_copy_npx_runs_or_an_agent_starts_came_from_npm() {
        let kept = Path::new("/home/ana/.config/scanopy");
        let source = |exe: &str| source_of(exe.as_ref(), Some(kept));
        let cached = "/home/ana/.npm/_npx/84ab/node_modules/@scanopy/cli-linux-x64/bin/scanopy";
        assert_eq!(source(cached), CliSource::Npm);
        assert_eq!(source("/home/ana/.config/scanopy/scanopy"), CliSource::Npm);
        assert_eq!(source("/usr/local/bin/scanopy"), CliSource::Script);
    }

    /// A program that runs `body`. A shell writes it: a write handle this process still holds
    /// would stop the file from running.
    #[cfg(unix)]
    fn program(path: &Path, body: &str) {
        let script = r##"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod 755 "$0""##;
        let made = std::process::Command::new("sh")
            .args(["-c", script])
            .args([path.as_os_str(), body.as_ref()])
            .status();
        assert!(made.unwrap().success());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn npx_replaces_only_an_older_scanopy_of_ours() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let own = std::fs::metadata(dir.path()).unwrap().uid();
        let trusted = |path: &Path| crate::installer::data_folder::only_owner_changes(path, own);
        let src = dir.path().join("from-npx");
        program(&src, "echo scanopy 0.21.0");
        let ours = std::fs::read(&src).unwrap();
        let installed = |version: &str| Kept::Installed(version.parse().unwrap());
        let not_scanopy = |reason: &str| Kept::NotScanopy(reason.into());
        let version = semver::Version::new(0, 21, 0);

        let dest = dir.path().join("scanopy");
        for (there, expected) in [
            (None, Kept::Placed),
            (Some("echo scanopy 0.20.8"), Kept::Placed),
            (Some("echo scanopy 0.21.0 # theirs"), installed("0.21.0")),
            (Some("echo scanopy 0.22.0"), installed("0.22.0")),
            (
                Some("echo another tool 1.0.0"),
                not_scanopy("Another program is there, or the file is damaged."),
            ),
            (
                Some("exec sleep 60"),
                not_scanopy("It gave no answer in 5 seconds: deadline has elapsed."),
            ),
        ] {
            let _ = std::fs::remove_file(&dest);
            if let Some(body) = there {
                program(&dest, body);
            }
            let kept = keep_cli(&src, &dest, &version, trusted).await.unwrap();
            assert_eq!(kept, expected, "{there:?}");
            let replaced = std::fs::read(&dest).unwrap() == ours;
            assert_eq!(replaced, expected == Kept::Placed, "{there:?}");
        }

        // Another account could have written these, so they never run.
        let ran = dir.path().join("ran");
        let spy = format!("touch '{}'; echo scanopy 0.20.8", ran.display());
        program(&dest, &spy);
        let mode = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap()
        };
        mode(&dest, 0o775);
        assert_eq!(
            keep_cli(&src, &dest, &version, trusted).await.unwrap(),
            Kept::ChangeableByOthers
        );
        mode(&dest, 0o755);
        mode(dir.path(), 0o777);
        assert_eq!(
            keep_cli(&src, &dest, &version, trusted).await.unwrap(),
            Kept::ChangeableByOthers
        );
        mode(dir.path(), 0o700);
        let another =
            |path: &Path| crate::installer::data_folder::only_owner_changes(path, own + 1);
        assert_eq!(
            keep_cli(&src, &dest, &version, another).await.unwrap(),
            Kept::ChangeableByOthers
        );
        // `npm install -g scanopy` leaves a link.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&dest, &link).unwrap();
        assert_eq!(
            keep_cli(&src, &link, &version, trusted).await.unwrap(),
            Kept::ChangeableByOthers
        );
        assert!(link.is_symlink() && !ran.exists());
    }

    #[tokio::test]
    async fn a_failed_copy_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("cleared-by-npm");
        let dest = dir.path().join("scanopy");
        let kept = keep_cli(&missing, &dest, &own_version(), |_| true).await;
        assert!(kept.is_err() && !dest.exists());
    }

    /// Each way to end up without this CLI says so and names the command that works instead.
    #[test]
    fn a_kept_file_or_failed_copy_names_the_npx_command() {
        let message = |kept| kept_message(Path::new("/usr/local/bin/scanopy"), kept);
        let npx = CliSource::Npm.cli();
        let npx = if cfg!(windows) { npx.windows } else { npx.unix };
        for kept in [
            Ok(Kept::ChangeableByOthers),
            Ok(Kept::NotScanopy("It didn't start.".into())),
            Err(anyhow::anyhow!("No space left on device")),
        ] {
            let text = message(kept).unwrap();
            assert!(text.contains(&npx), "{text}");
        }
        let current = message(Ok(Kept::Installed(own_version()))).unwrap();
        assert!(!current.contains(&npx), "{current}");
        assert_eq!(message(Ok(Kept::Placed)), None);
    }

    /// The command the setup page generates parses into the daemon's own flags.
    #[test]
    fn an_install_command_parses_into_daemon_args() {
        let cli = Cli::try_parse_from([
            "scanopy",
            "daemon",
            "install",
            "--server-url",
            "https://scanopy.example",
            "--daemon-api-key",
            "key",
        ])
        .unwrap();
        let Target::Daemon(DaemonCommand::Install(args)) = cli.target else {
            panic!("expected daemon install");
        };
        assert_eq!(
            args.install.args.server_url.as_deref(),
            Some("https://scanopy.example")
        );
        assert_eq!(args.install.args.daemon_api_key.as_deref(), Some("key"));
        assert!(!args.download.no_download_gateway);
    }

    /// A local folder replaces the online download, so a build is installed with its checksums
    /// checked before it is released.
    #[test]
    fn a_release_dir_installs_from_the_folder() {
        let cli = Cli::try_parse_from([
            "scanopy",
            "daemon",
            "install",
            "--release-dir",
            "/opt/scanopy-local",
        ])
        .unwrap();
        let Target::Daemon(DaemonCommand::Install(args)) = cli.target else {
            panic!("expected daemon install");
        };
        assert!(matches!(
            args.download.source(),
            ReleaseSource::Dir(dir) if dir == Path::new("/opt/scanopy-local")
        ));
    }
}

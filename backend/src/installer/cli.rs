//! The `scanopy` installer CLI: `scanopy daemon install`, `scanopy daemon upgrade` and the rest.
//!
//! It downloads the daemon or server release, checks it against the release's checksums, and
//! installs it with the same engine the daemon's own `install` subcommand runs.

use clap::{Args, Parser, Subcommand};

use crate::daemon::shared::config::{InstallArgs, RestartArgs, UninstallArgs};
use crate::installer::download::ReleaseSource;
use crate::server::daemons::r#impl::install_artifacts::CliSource;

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

/// Whether npx runs this copy: npm clears the cache it's in, and leaves no `scanopy` on the host.
pub(crate) fn is_npx_copy(exe: &std::path::Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "_npx")
}

/// Where the copy at `exe` came from. The one `scanopy mcp install` keeps in `kept` for an AI agent
/// came from npx too.
fn source_of(exe: &std::path::Path, kept: Option<&std::path::Path>) -> CliSource {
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
        let kept = std::path::Path::new("/home/ana/.config/scanopy");
        let source = |exe: &str| source_of(exe.as_ref(), Some(kept));
        let cached = "/home/ana/.npm/_npx/84ab/node_modules/@scanopy/cli-linux-x64/bin/scanopy";
        assert_eq!(source(cached), CliSource::Npm);
        assert_eq!(source("/home/ana/.config/scanopy/scanopy"), CliSource::Npm);
        assert_eq!(source("/usr/local/bin/scanopy"), CliSource::Script);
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
            ReleaseSource::Dir(dir) if dir == std::path::Path::new("/opt/scanopy-local")
        ));
    }
}

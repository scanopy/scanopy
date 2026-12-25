//! `scanopy server uninstall`: reverse whichever install this host holds (the Compose stack, the
//! systemd service, or the Windows service), and the integrated daemon with it.
//!
//! The server's data stays unless `--purge` is given: the database, the settings file that holds
//! the license key and the database password, and a Compose install's files and volumes.
//!
//! A [`Plan`] finds everything first. `--purge` shows it, and deletes what it showed.

mod compose;
mod linux;
mod own_files;
mod stacks;
#[cfg(test)]
mod tests;
mod windows;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Args;

use self::compose::ComposeServer;
use self::linux::LinuxInstall;
use self::own_files::{OwnFiles, delete_files_command, download_files};
use self::windows::WindowsInstall;
use super::existing::compose_data_behind_stopped_docker;
use crate::installer::daemon::uninstall::{remove_matching, remove_shared_binary};
use crate::installer::daemon::{Installed, integrated_daemon};
use crate::installer::data_folder;
use crate::installer::service_manager::{self, ServiceSpec};
use crate::server::launch::SERVICE_ID;
use crate::server::license::install_artifacts::{
    CREATED_DATABASE, InstallerSetting, SettingsFile, local_database_password,
};

pub(super) use self::stacks::compose_projects;
pub(super) use self::windows::windows_service_exists;

/// The binary install's program folder and settings folder on Linux.
pub(super) const LINUX_PROGRAM_DIR: &str = "/opt/scanopy";
pub(super) const LINUX_SETTINGS_DIR: &str = "/etc/scanopy";
/// The database and role a local database install creates, on both Linux and Windows, and the
/// account the service runs as on Linux.
const DATABASE: &str = "scanopy";

#[derive(Args)]
pub struct ServerUninstallArgs {
    /// Also delete the server's data: its database, the settings file with the license key, and on
    /// Windows the PostgreSQL the install added.
    #[arg(long)]
    pub purge: bool,
    /// Delete the data with --purge without asking first.
    #[arg(long)]
    pub yes: bool,
}

/// What one uninstall found, removed and couldn't remove, for the closing line.
#[derive(Default)]
struct Tally {
    found: bool,
    removed: bool,
    left: Vec<Left>,
}

/// Something the uninstall should have removed and didn't.
struct Left {
    problem: String,
    /// Removes it.
    command: String,
}

impl Tally {
    /// An item that was here and is gone.
    fn deleted(&mut self, label: &str) {
        self.found = true;
        self.removed = true;
        println!("{label}: Deleted");
    }

    /// An item that stays until `--purge`.
    fn kept(&mut self, label: &str) {
        self.found = true;
        println!("{label}: Kept (re-run with --purge to delete)");
    }

    /// An item that is still here because removing it failed. The uninstall goes on with the rest.
    fn left(&mut self, problem: String, command: String) {
        self.found = true;
        self.left.push(Left { problem, command });
    }

    /// The closing line, or the error that lists what is left with the commands that remove it.
    fn finish(self) -> Result<()> {
        if !self.left.is_empty() {
            let problems: Vec<_> = self.left.iter().map(|l| l.problem.as_str()).collect();
            let commands: Vec<_> = self.left.iter().map(|l| l.command.as_str()).collect();
            anyhow::bail!(
                "The uninstall didn't finish.\n  {}\nFix the cause and run it again, or run:\n  {}",
                problems.join("\n  "),
                commands.join("\n  ")
            );
        }
        if self.removed {
            println!("Scanopy server uninstalled.");
        } else if self.found {
            println!("Nothing removed. Re-run with --purge to delete the kept data.");
        } else {
            println!("Nothing to remove. No Scanopy server install found on this host.");
        }
        Ok(())
    }
}

/// The binary install of this host's system.
enum HostInstall {
    Linux(LinuxInstall),
    Windows(WindowsInstall),
}

/// Everything the uninstall removes.
struct Plan {
    daemon: Option<Installed>,
    stacks: Vec<ComposeServer>,
    host: HostInstall,
    /// With `--purge`, what else is in the folders an install uses.
    searched: Searched,
}

/// What a server may have left, found only by looking in folders. No container, service or settings
/// file in use says that a server ran there, so it goes only after the user read the list and said
/// yes.
#[derive(Default)]
struct Searched {
    /// Compose servers without containers.
    stacks: Vec<ComposeServer>,
    /// Air-gapped downloads.
    downloads: Vec<OwnFiles>,
}

impl Searched {
    /// What is in `folders`, without the ones the `running` servers are in. `volumes_left`
    /// gives a project's volumes that are still there.
    fn find(
        folders: &[PathBuf],
        running: &[ComposeServer],
        volumes_left: impl Fn(&str) -> Result<Vec<String>>,
    ) -> Result<Self> {
        let mut searched = Self::default();
        for folder in folders {
            if running.iter().any(|stack| &stack.own.folder == folder) {
                continue;
            }
            if let Some(stack) = ComposeServer::left_in(folder, &volumes_left)? {
                searched.stacks.push(stack);
                continue;
            }
            let own = download_files(folder)?;
            if !own.paths.is_empty() {
                searched.downloads.push(own);
            }
        }
        Ok(searched)
    }

    fn purge_list(&self) -> Vec<String> {
        let downloaded = self.downloads.iter().flat_map(|own| &own.paths);
        self.stacks
            .iter()
            .flat_map(ComposeServer::purge_list)
            .chain(downloaded.map(|path| path.display().to_string()))
            .collect()
    }

    /// Each folder, with the command that deletes what was found in it.
    fn commands(&self) -> Vec<(&Path, String)> {
        let stacks = self.stacks.iter();
        stacks
            .map(|stack| (stack.own.folder.as_path(), stack.delete_command()))
            .chain(
                self.downloads
                    .iter()
                    .map(|own| (own.folder.as_path(), delete_files_command(&own.paths))),
            )
            .collect()
    }
}

impl Plan {
    fn find(purge: bool) -> Result<Self> {
        let (stacks, unlisted) = match compose_projects() {
            Ok(stacks) => (stacks, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let stacks = stacks
            .into_iter()
            .map(ComposeServer::find)
            .collect::<Result<Vec<_>>>()?;
        let host = match data_folder::data_folder() {
            Some(data) => HostInstall::Windows(WindowsInstall::find(&data)?),
            None => HostInstall::Linux(LinuxInstall::find(
                Path::new(LINUX_PROGRAM_DIR),
                Path::new(LINUX_SETTINGS_DIR),
                &stacks,
            )?),
        };
        if let Some(e) = unlisted {
            let here = match &host {
                HostInstall::Linux(install) => install.is_here(),
                HostInstall::Windows(install) => install.is_here(),
            };
            if !here {
                return Err(e.context("A server can run in Docker here. Nothing was changed"));
            }
            println!("{e:#}. A server that runs in Docker stays.");
        }
        let searched = if purge {
            Searched::find(&install_folders(), &stacks, stacks::volumes_left)?
        } else {
            Searched::default()
        };
        Ok(Self {
            // Before the server's settings go: they say which daemon is the integrated one.
            daemon: integrated_daemon(),
            searched,
            stacks,
            host,
        })
    }

    /// What `--purge` deletes besides what it only [`Searched`] for, a line for each item.
    fn purge_list(&self) -> Vec<String> {
        let mut list = Vec::new();
        if let Some(daemon) = &self.daemon {
            list.push(format!(
                "Integrated daemon '{}': its service, config and log, and its program if no other daemon uses it",
                daemon.service_id()
            ));
        }
        list.extend(self.stacks.iter().flat_map(ComposeServer::purge_list));
        list.extend(match &self.host {
            HostInstall::Linux(install) => install.purge_list(),
            HostInstall::Windows(install) => install.purge_list(),
        });
        list
    }

    /// Stops when a container that stays uses a volume `--purge` deletes, such as another Scanopy
    /// server's with the same project name.
    fn check_volumes_unused(&self) -> Result<()> {
        let mut used = self.stacks.iter().flat_map(|stack| &stack.used_by);
        if let Some((container, volume)) = used.next() {
            anyhow::bail!(
                "The container '{container}' isn't this server's and uses the Docker volume '{volume}', which --purge deletes. Nothing was changed. Remove that container first, or run this without --purge to keep the volume."
            );
        }
        Ok(())
    }

    /// The data `--purge` finds and keeps, a line for each item.
    fn keep_list(&self) -> Vec<String> {
        let shared = self.stacks.iter().filter_map(|s| s.shared_env.as_ref());
        shared
            .map(|env| format!("{} (another project's settings are in it)", env.display()))
            .chain(match &self.host {
                HostInstall::Linux(install) => install.kept_database(),
                HostInstall::Windows(install) => install.kept_database(),
            })
            .collect()
    }

    /// Removes what the plan holds, going on past what fails, and with `confirmed` what was only
    /// searched for.
    fn run(&self, purge: bool, confirmed: bool) -> Result<Tally> {
        let nothing = Searched::default();
        let searched = if confirmed { &self.searched } else { &nothing };
        let mut tally = Tally::default();
        if let Some(daemon) = &self.daemon {
            remove_daemon(&mut tally, daemon, purge)?;
        }
        compose::remove(&mut tally, purge, &self.stacks, ComposeServer::down);
        match &self.host {
            HostInstall::Linux(install) => install.remove(&mut tally, purge),
            HostInstall::Windows(install) => install.remove(&mut tally, purge),
        }
        compose::remove(&mut tally, purge, &searched.stacks, ComposeServer::down);
        for own in &searched.downloads {
            own.delete(&mut tally);
        }
        self.delete_empty_folders(purge, searched);
        Ok(tally)
    }

    /// The folders the deleted files were in, each once.
    fn delete_empty_folders(&self, purge: bool, searched: &Searched) {
        let host = match &self.host {
            HostInstall::Linux(install) => {
                let [program, settings] = install.files();
                [Some(program), purge.then_some(settings)]
            }
            HostInstall::Windows(install) => [purge.then_some(&install.data), None],
        };
        let stacks = self.stacks.iter().chain(&searched.stacks);
        let stacks = stacks.filter(|_| purge).map(|s| &s.own);
        let mut done: Vec<&Path> = Vec::new();
        for own in stacks
            .chain(host.into_iter().flatten())
            .chain(&searched.downloads)
            .filter(|own| !own.paths.is_empty())
        {
            if !done.contains(&own.folder.as_path()) {
                own.delete_empty_folders();
                done.push(&own.folder);
            }
        }
    }

    /// Whether the binary install is here and none of the folders searched is its air-gapped
    /// download.
    fn download_may_be_elsewhere(&self) -> bool {
        let here = match &self.host {
            HostInstall::Linux(install) => install.is_here(),
            HostInstall::Windows(install) => install.is_here(),
        };
        here && self.searched.downloads.is_empty()
    }
}

/// The folders a server was installed from or into, where an uninstall finds what an earlier one
/// left: this program's, the current one and the `scanopy` folder in it, and the program folder.
fn install_folders() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    let current = std::env::current_dir().ok();
    let folders = [
        exe.and_then(|exe| exe.parent().map(Path::to_path_buf)),
        current.clone(),
        current.map(|folder| folder.join("scanopy")),
        (!cfg!(windows)).then(|| PathBuf::from(LINUX_PROGRAM_DIR)),
    ];
    let mut found: Vec<PathBuf> = Vec::new();
    for folder in folders.into_iter().flatten() {
        if !found.contains(&folder) {
            found.push(folder);
        }
    }
    found
}

/// The integrated daemon. A plain uninstall keeps its program and log, and deletes the config that
/// ties it to the server, so only the daemon's own uninstall finds them later.
fn remove_daemon(tally: &mut Tally, daemon: &Installed, purge: bool) -> Result<()> {
    println!("Integrated daemon '{}':", daemon.service_id());
    if remove_matching(&daemon.slot, purge)? {
        tally.found = true;
        tally.removed = true;
    }
    let (removed, found) = remove_shared_binary(purge)?;
    tally.removed |= removed;
    tally.found |= found;
    if !purge {
        println!(
            "To delete the daemon's program and log too, run: {}scanopy-daemon uninstall --purge --name {}",
            if cfg!(windows) { "" } else { "sudo " },
            daemon.slot
        );
    }
    Ok(())
}

pub async fn run_uninstall(args: ServerUninstallArgs) -> Result<()> {
    if !service_manager::is_elevated() {
        eprintln!("{}", service_manager::elevation_hint());
        anyhow::bail!("Re-run the uninstall as an administrator.");
    }
    if compose_data_behind_stopped_docker() {
        anyhow::bail!(
            "Docker isn't running, and it holds the database of a Scanopy server installed with Docker Compose. Nothing was changed. Start Docker, then run this again"
        );
    }
    let plan = Plan::find(args.purge)?;
    if args.purge {
        plan.check_volumes_unused()?;
        show_purge(&plan, args.yes)?;
    }
    let tally = plan.run(args.purge, args.purge && !args.yes)?;
    if args.yes {
        let kept = plan.searched.commands();
        let only_kept = !kept.is_empty() && !tally.found;
        for (folder, command) in kept {
            println!(
                "Kept in {}: files of a server, found in this folder without its containers or service. To delete them, run:\n  {command}",
                folder.display()
            );
        }
        if only_kept {
            println!("Nothing else to remove.");
            return Ok(());
        }
    }
    if args.purge && plan.download_may_be_elsewhere() {
        println!(
            "If you installed the server from a folder you copied here, delete that folder too. It holds the license key."
        );
    }
    tally.finish()
}

/// Lists what `--purge` deletes and keeps, and asks first unless `yes`.
fn show_purge(plan: &Plan, yes: bool) -> Result<()> {
    let list = plan.purge_list();
    let searched = plan.searched.purge_list();
    if list.is_empty() && (yes || searched.is_empty()) {
        return Ok(());
    }
    if !list.is_empty() {
        println!("--purge deletes:");
    }
    for item in &list {
        println!("  {item}");
    }
    if !yes && !searched.is_empty() {
        println!(
            "--purge deletes, found in their folder without a server's containers or service:"
        );
        for item in &searched {
            println!("  {item}");
        }
    }
    let kept = plan.keep_list();
    if !kept.is_empty() {
        println!("It keeps:");
        for item in &kept {
            println!("  {item}");
        }
    }
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        anyhow::bail!("Nothing was removed. Add --yes to run --purge without a terminal.");
    }
    print!("Type yes to continue: ");
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .context("Failed to read your answer")?;
    if answer.trim() != "yes" {
        anyhow::bail!("Uninstall cancelled. Nothing was removed.");
    }
    Ok(())
}

/// The system service the binary install registers.
pub(super) fn server_service() -> ServiceSpec {
    ServiceSpec {
        service_id: SERVICE_ID.to_string(),
        display_name: "Scanopy Server".to_string(),
        launchd_label: SERVICE_ID.to_string(),
        bin_path: PathBuf::from(LINUX_PROGRAM_DIR).join("scanopy-server"),
        config_dir: PathBuf::from(LINUX_SETTINGS_DIR),
        log_file: PathBuf::new(),
    }
}

/// The text of the binary install's settings: `server.env`, or after an install or uninstall that
/// stopped partway, the newest of its other copies.
fn settings_text(own: &OwnFiles) -> Result<Option<String>> {
    let is_main = |path: &&PathBuf| path.file_name().is_some_and(|name| name == "server.env");
    if let Some(file) = own.paths.iter().find(is_main) {
        return std::fs::read_to_string(file)
            .map(Some)
            .with_context(|| format!("Failed to read {}", file.display()));
    }
    let copies = own.paths.iter().filter(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("server.env"))
    });
    let newest = copies.max_by_key(|path| path.metadata().and_then(|m| m.modified()).ok());
    Ok(newest.and_then(|file| std::fs::read_to_string(file).ok()))
}

/// Whether the install created the env file's database, which `--purge` may drop. The file says so. A
/// database the user named stays theirs, even one called scanopy on this host.
fn created_by_install(env: &str) -> bool {
    let file = SettingsFile::parse(env);
    file.note(CREATED_DATABASE).is_some()
        && file
            .get(&InstallerSetting::DatabaseUrl.env_var())
            .is_some_and(|url| local_database_password(url).is_some())
}

/// Says the database stays, and how to `delete` one that looks like an earlier release's install
/// made it.
fn kept_database(env: &str, delete: &str) -> String {
    let local = SettingsFile::parse(env)
        .get(&InstallerSetting::DatabaseUrl.env_var())
        .is_some_and(|url| local_database_password(url).is_some());
    if local {
        format!(
            "Database '{DATABASE}' in the local PostgreSQL. The settings don't say that the install created it. If nothing else uses it, delete it with: {delete}"
        )
    } else {
        "The database, which this install didn't create".to_string()
    }
}

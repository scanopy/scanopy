//! Uninstalls a server that runs with Docker Compose.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use super::super::download::{Download, replace_private};
use super::super::existing::{compose_stack, database_volume};
use super::Tally;
use super::own_files::{OwnFiles, delete_files_command, is_settings_file};
use super::stacks::{self, ComposeStackHere};
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, COMPOSE_PROJECT, SettingsFile, quote_bash,
};

/// The folder the compose file mounts for the server, which Docker makes. The server writes nothing
/// in it.
const SERVER_DATA_FOLDER: &str = "data";

/// A Compose server, and what `--purge` deletes of it.
pub(super) struct ComposeServer {
    pub(super) project: String,
    config_files: Vec<PathBuf>,
    /// The names of its containers.
    containers: Vec<String>,
    /// The names of its volumes.
    volumes: Vec<String>,
    /// The containers outside the stack that mount one of its volumes, with that volume.
    pub(super) used_by: Vec<(String, String)>,
    /// The compose file, the settings with their copies, the daemon files, and what an air-gapped
    /// download put beside them.
    pub(super) own: OwnFiles,
    /// The settings file, when another project's settings are in it too. It stays.
    pub(super) shared_env: Option<PathBuf>,
}

impl ComposeServer {
    pub(super) fn find(stack: ComposeStackHere) -> Result<Self> {
        Self::in_folder(stack)
    }

    /// What an earlier uninstall left of a server in `folder`, whose containers are gone. Its
    /// settings file says that a server was there, and `volumes_left` which of its volumes still are.
    pub(super) fn left_in(
        folder: &Path,
        volumes_left: impl Fn(&str) -> Result<Vec<String>>,
    ) -> Result<Option<Self>> {
        let Some(env) = read_env(&folder.join(".env"))? else {
            return Ok(None);
        };
        if !is_installs_own(&env) || env.get("SCANOPY_LICENSE_KEY").is_none() {
            return Ok(None);
        }
        let project = env.get("COMPOSE_PROJECT_NAME").unwrap_or(COMPOSE_PROJECT);
        let files = [folder.join(COMPOSE_FILE)]
            .into_iter()
            .filter(|file| file.is_file())
            .collect();
        let stack = ComposeStackHere {
            project: project.to_string(),
            config_files: files,
            folder: Some(folder.to_path_buf()),
            volumes: volumes_left(project)?,
            ..Default::default()
        };
        Self::in_folder(stack).map(Some)
    }

    /// Without a folder, only what Docker has of it goes.
    fn in_folder(stack: ComposeStackHere) -> Result<Self> {
        let Some(folder) = stack.folder.clone() else {
            return Ok(Self::with_files(stack, OwnFiles::default(), None));
        };
        let env_file = folder.join(".env");
        let shared_env = read_env(&env_file)?
            .is_some_and(|env| !is_installs_own(&env))
            .then_some(env_file);
        let download = Download::in_folder(&folder);
        let compose_new = format!("{COMPOSE_FILE}.new");
        let mut own = OwnFiles::find(&folder, |name| {
            (is_settings_file(name, ".env") && !(name == ".env" && shared_env.is_some()))
                || name == COMPOSE_FILE
                || name == compose_new
                || download.has(name)
        })?
        .with_bundle()?;
        let data = folder.join(SERVER_DATA_FOLDER);
        if data.is_dir() && !data.is_symlink() {
            own.inner.push(data);
        }
        // Compose can run it from another folder than the settings'.
        for file in &stack.config_files {
            if file.file_name().is_some_and(|name| name == COMPOSE_FILE)
                && file.symlink_metadata().is_ok()
                && !own.paths.contains(file)
            {
                own.add(file.clone());
            }
        }
        Ok(Self::with_files(stack, own, shared_env))
    }

    fn with_files(stack: ComposeStackHere, own: OwnFiles, shared_env: Option<PathBuf>) -> Self {
        Self {
            project: stack.project,
            config_files: stack.config_files,
            containers: stack.containers,
            volumes: stack.volumes,
            used_by: stack.used_by,
            own,
            shared_env,
        }
    }

    /// Whether the files that describe the stack are still there. Without them, `docker compose
    /// down` takes every container and volume of the project name, another stack's too.
    fn has_config_files(&self) -> bool {
        !self.config_files.is_empty() && self.config_files.iter().all(|file| file.is_file())
    }

    /// Stops the stack and removes its containers, and with `volumes` its volumes. Those go by name:
    /// `down --volumes` also takes ones the list doesn't show.
    pub(super) fn down(&self, volumes: bool) -> Result<()> {
        if self.containers.is_empty() {
            // Only its volumes are left.
        } else if self.has_config_files() {
            let mut args = vec!["compose".into(), "-p".into(), self.project.clone()];
            for file in &self.config_files {
                args.extend(["-f".into(), file.to_string_lossy().into_owned()]);
            }
            args.push("down".into());
            docker(&args)?;
        } else {
            docker(&[&["stop".to_string()], &self.containers[..]].concat())?;
            docker(&[&["rm".to_string()], &self.containers[..]].concat())?;
        }
        if volumes && !self.volumes.is_empty() {
            docker(&[&["volume".to_string(), "rm".to_string()], &self.volumes[..]].concat())?;
        }
        if volumes {
            for (volume, _) in stacks::volumes(Some(&self.project)).unwrap_or_default() {
                println!("Docker volume '{volume}': Kept (nothing shows that this server used it)");
            }
        }
        Ok(())
    }

    /// The commands that do what [`Self::down`] does, while its `containers` are there.
    fn down_commands(&self, volumes: bool, containers: &[String]) -> Vec<String> {
        let mut commands = Vec::new();
        if containers.is_empty() {
            // Only its volumes are left.
        } else if self.has_config_files() {
            let config: String = self
                .config_files
                .iter()
                .map(|file| format!(" -f {}", quote_bash(&file.to_string_lossy())))
                .collect();
            commands.push(format!(
                "sudo docker compose -p {}{config} down",
                quote_bash(&self.project)
            ));
        } else {
            let names = containers.join(" ");
            commands.push(format!("sudo docker stop {names}"));
            commands.push(format!("sudo docker rm {names}"));
        }
        if volumes && !self.volumes.is_empty() {
            commands.push(format!("sudo docker volume rm {}", self.volumes.join(" ")));
        }
        commands
    }

    /// The command that removes the server with its data: its containers, its volumes, then the same
    /// files a purge deletes.
    pub(super) fn delete_command(&self) -> String {
        self.delete_with(&self.containers)
    }

    /// The same once `containers` are the only ones left of it.
    fn delete_with(&self, containers: &[String]) -> String {
        let mut commands = self.down_commands(true, containers);
        if !self.own.paths.is_empty() {
            commands.push(delete_files_command(&self.own.paths));
        }
        let folders: String = self
            .own
            .inner
            .iter()
            .chain([&self.own.folder])
            .filter(|folder| !folder.as_os_str().is_empty() && !folder.is_symlink())
            .map(|folder| format!(" {}", quote_bash(&folder.to_string_lossy())))
            .collect();
        if !folders.is_empty() {
            commands.push(format!("sudo rmdir --ignore-fail-on-non-empty{folders}"));
        }
        commands.join(" && ")
    }

    fn volume_label(&self, volume: &str) -> String {
        if volume == database_volume(&self.project) {
            format!("Docker volume '{volume}' (the database, with every host, scan and user)")
        } else {
            format!("Docker volume '{volume}'")
        }
    }

    fn in_docker(&self) -> bool {
        !self.containers.is_empty() || !self.volumes.is_empty()
    }

    /// What `--purge` deletes, for the user to read first.
    pub(super) fn purge_list(&self) -> Vec<String> {
        let volumes = self.volumes.iter().map(|volume| self.volume_label(volume));
        volumes
            .chain(self.own.paths.iter().map(|path| path.display().to_string()))
            .collect()
    }
}

/// Brings every stack down, then with `purge` deletes their files. Two stacks can run from one
/// folder, so no file goes before the last of them is down.
pub(super) fn remove(
    tally: &mut Tally,
    purge: bool,
    stacks: &[ComposeServer],
    down: impl Fn(&ComposeServer, bool) -> Result<()>,
) {
    let mut still_up: Vec<&Path> = Vec::new();
    for stack in stacks.iter().filter(|stack| stack.in_docker()) {
        match down(stack, purge) {
            Ok(()) => tally.deleted(&format!("Compose stack '{}'", stack.project)),
            Err(e) => {
                still_up.push(&stack.own.folder);
                let command = if purge {
                    stack.delete_command()
                } else {
                    stack.down_commands(false, &stack.containers).join(" && ")
                };
                tally.left(format!("{e:#}"), command);
            }
        }
    }
    for stack in stacks {
        if still_up.contains(&stack.own.folder.as_path()) {
            continue;
        }
        if !purge {
            keep(tally, stack);
            continue;
        }
        for volume in &stack.volumes {
            tally.deleted(&format!("Docker volume '{volume}'"));
        }
        stack.own.delete(tally);
        if let Some(env) = &stack.shared_env {
            println!(
                "{}: Kept (another project's settings are in it). It holds the license key and the database password",
                env.display()
            );
        }
    }
}

/// Says what a plain uninstall keeps of `stack` and how to delete it.
fn keep(tally: &mut Tally, stack: &ComposeServer) {
    let env_file = stack.own.folder.join(".env");
    if env_file.is_absolute()
        && let Err(e) = save_stack(&stack.project, &stack.config_files, &env_file)
    {
        tally.left(format!("{e:#}"), stack.delete_with(&[]));
    }
    println!(
        "Its database volume and files: Kept. To delete them, with every host, scan and user:"
    );
    println!("  {}", stack.delete_with(&[]));
}

/// The settings in `file`, or None when there is no such file.
fn read_env(file: &Path) -> Result<Option<SettingsFile>> {
    match std::fs::read(file) {
        Ok(text) => Ok(Some(SettingsFile::parse(&String::from_utf8_lossy(&text)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed to read {}", file.display())),
    }
}

/// Whether the settings file is the server's alone. Another project's compose file in the same
/// folder reads the same `.env`.
fn is_installs_own(env: &SettingsFile) -> bool {
    env.written_by_install()
        || env.keys().iter().all(|key| {
            ["SCANOPY_", "POSTGRES_", "COMPOSE_"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
        })
}

/// Keeps a project name and compose files that aren't the default in `env_file`, so a reinstall
/// starts the same stack on the same volumes.
fn save_stack(project: &str, config_files: &[PathBuf], env_file: &Path) -> Result<()> {
    let text = match std::fs::read_to_string(env_file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("Failed to read {}", env_file.display())),
    };
    let file = SettingsFile::parse(&text);
    let own = compose_stack(project, config_files).to_settings(&file);
    if own.is_empty() {
        return Ok(());
    }
    let permissions = std::fs::metadata(env_file)?.permissions();
    replace_private(
        env_file,
        file.with(&own).text().as_bytes(),
        Some(permissions),
    )
    .with_context(|| format!("Failed to write {}", env_file.display()))
}

/// Runs `docker` from `/`, so that no compose file or settings of the current folder count.
fn docker(args: &[String]) -> Result<()> {
    let command = format!("docker {}", args.join(" "));
    let status = Command::new("docker")
        .args(args)
        .current_dir("/")
        // The names of what it stopped or deleted, which the uninstall says itself.
        .stdout(Stdio::null())
        .status()
        .with_context(|| format!("Failed to run `{command}`"))?;
    if !status.success() {
        anyhow::bail!("`{command}` failed ({status})");
    }
    Ok(())
}

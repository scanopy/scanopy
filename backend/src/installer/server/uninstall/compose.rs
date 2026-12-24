//! Uninstalls a server that runs with Docker Compose.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use super::super::download::{Download, replace_private};
use super::super::existing::{compose_stack, database_volume, docker_volume_exists};
use super::Tally;
use super::own_files::{OwnFiles, is_settings_file};
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, COMPOSE_PROJECT, SettingsFile, quote_bash,
};

/// The folder the compose file mounts for the server, which Docker makes. The server writes nothing
/// in it.
const SERVER_DATA_FOLDER: &str = "data";

/// A Compose server, and what `--purge` deletes of it besides its volumes.
pub(super) struct ComposeServer {
    pub(super) project: String,
    config_files: Vec<PathBuf>,
    /// The compose file, the settings with their copies, the daemon files, and what an air-gapped
    /// download put beside them.
    pub(super) own: OwnFiles,
    /// Whether Docker has its containers or volumes.
    in_docker: bool,
    /// The settings file, when another project's settings are in it too. It stays.
    pub(super) shared_env: Option<PathBuf>,
}

impl ComposeServer {
    pub(super) fn find(project: String, config_files: Vec<PathBuf>) -> Result<Self> {
        let folder = config_files
            .first()
            .and_then(|file| file.parent())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        Self::in_folder(project, folder, config_files, true)
    }

    /// What an earlier uninstall left of a server in `folder`, whose containers are gone. Its
    /// settings file says that a server was there, and `in_docker` whether its volumes still are.
    pub(super) fn left_in(folder: &Path, in_docker: impl Fn(&str) -> bool) -> Result<Option<Self>> {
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
        Self::in_folder(
            project.to_string(),
            folder.to_path_buf(),
            files,
            in_docker(project),
        )
        .map(Some)
    }

    fn in_folder(
        project: String,
        folder: PathBuf,
        config_files: Vec<PathBuf>,
        in_docker: bool,
    ) -> Result<Self> {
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
        for file in &config_files {
            if file.file_name().is_some_and(|name| name == COMPOSE_FILE)
                && file.symlink_metadata().is_ok()
                && !own.paths.contains(file)
            {
                own.add(file.clone());
            }
        }
        Ok(Self {
            project,
            config_files,
            own,
            in_docker,
            shared_env,
        })
    }

    /// `docker compose` for the stack. Without its compose file, Docker still knows its containers
    /// by the project, and runs from `/` so that no other compose file is taken for it.
    fn command(&self) -> Command {
        let mut command = Command::new("docker");
        command.args(["compose", "-p", &self.project]);
        if self.config_files.iter().all(|file| file.is_file()) {
            for file in &self.config_files {
                command.arg("-f").arg(file);
            }
        }
        command.current_dir("/");
        command
    }

    /// Stops the stack and removes its containers, and with `volumes` its database.
    pub(super) fn down(&self, volumes: bool) -> Result<()> {
        let mut down = self.command();
        down.arg("down");
        if volumes {
            down.arg("--volumes");
        }
        let status = down.status().context("Failed to run docker compose down")?;
        if !status.success() {
            anyhow::bail!(
                "`docker compose down` for '{}' failed ({status})",
                self.project
            );
        }
        if !volumes {
            return Ok(());
        }
        // The ones Compose leaves when it runs without the compose file.
        let left = Command::new("docker")
            .args(["volume", "ls", "--quiet", "--filter"])
            .arg(format!("label=com.docker.compose.project={}", self.project))
            .output()
            .context("Failed to run docker volume ls")?;
        for volume in String::from_utf8_lossy(&left.stdout).lines() {
            let status = Command::new("docker")
                .args(["volume", "rm", volume])
                .stdout(Stdio::null())
                .status()
                .context("Failed to run docker volume rm")?;
            if !status.success() {
                anyhow::bail!("`docker volume rm {volume}` failed ({status})");
            }
        }
        Ok(())
    }

    /// The command that does what [`Self::down`] does.
    fn down_command(&self, volumes: bool) -> String {
        let config: String = self
            .config_files
            .iter()
            .map(|file| format!(" -f {}", quote_bash(&file.to_string_lossy())))
            .collect();
        let volumes = if volumes { " --volumes" } else { "" };
        format!(
            "sudo docker compose -p {}{config} down{volumes}",
            quote_bash(&self.project)
        )
    }

    /// The command that deletes what a plain uninstall keeps: the volumes, then the same files a
    /// purge deletes.
    pub(super) fn delete_command(&self) -> String {
        let mut command = self.down_command(true);
        if !self.own.paths.is_empty() {
            command.push_str(" && ");
            command.push_str(&super::own_files::delete_files_command(&self.own.paths));
        }
        let folders: String = self
            .own
            .inner
            .iter()
            .chain([&self.own.folder])
            .filter(|folder| !folder.is_symlink())
            .map(|folder| format!(" {}", quote_bash(&folder.to_string_lossy())))
            .collect();
        if !folders.is_empty() {
            command.push_str(&format!(
                " && sudo rmdir --ignore-fail-on-non-empty{folders}"
            ));
        }
        command
    }

    /// What `--purge` deletes, for the user to read first.
    pub(super) fn purge_list(&self) -> Vec<String> {
        let volumes = self.in_docker.then(|| {
            format!(
                "Docker volumes of '{}' (the database, with every host, scan and user)",
                self.project
            )
        });
        volumes
            .into_iter()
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
    for stack in stacks.iter().filter(|stack| stack.in_docker) {
        match down(stack, purge) {
            Ok(()) => tally.deleted(&format!("Compose stack '{}'", stack.project)),
            Err(e) => {
                still_up.push(&stack.own.folder);
                let command = if purge {
                    stack.delete_command()
                } else {
                    stack.down_command(false)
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
        if stack.in_docker {
            tally.deleted(&format!("Volumes of '{}' (the database)", stack.project));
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

/// Whether Docker has the volumes of `project` and no containers of that name, which would be
/// another server's.
pub(super) fn only_volumes_left(project: &str) -> bool {
    let containers = Command::new("docker")
        .args(["ps", "--all", "--quiet", "--filter"])
        .arg(format!("label=com.docker.compose.project={project}"))
        .output();
    containers.is_ok_and(|out| out.status.success() && out.stdout.is_empty())
        && docker_volume_exists(&database_volume(project))
}

/// Says what a plain uninstall keeps of `stack` and how to delete it.
fn keep(tally: &mut Tally, stack: &ComposeServer) {
    let env_file = stack.own.folder.join(".env");
    if let Err(e) = save_stack(&stack.project, &stack.config_files, &env_file) {
        tally.left(format!("{e:#}"), stack.delete_command());
    }
    println!(
        "Its database volume and files: Kept. To delete them, with every host, scan and user:"
    );
    println!("  {}", stack.delete_command());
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
    let Ok(text) = std::fs::read_to_string(env_file) else {
        return Ok(());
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

/// The Compose projects on this host started from the server's compose file, with their files.
/// None when Docker isn't here.
pub(in crate::installer::server) fn compose_projects() -> Vec<(String, Vec<PathBuf>)> {
    #[derive(serde::Deserialize)]
    struct Project {
        #[serde(rename = "Name")]
        name: String,
        #[serde(rename = "ConfigFiles")]
        config_files: String,
    }
    let Ok(out) = Command::new("docker")
        .args(["compose", "ls", "--all", "--format", "json"])
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let projects: Vec<Project> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    servers_among(projects.into_iter().map(|p| (p.name, p.config_files)))
}

/// The projects whose files include the server's compose file. Compose lists a project's files
/// comma-separated.
pub(super) fn servers_among(
    projects: impl Iterator<Item = (String, String)>,
) -> Vec<(String, Vec<PathBuf>)> {
    projects
        .map(|(name, files)| {
            (
                name,
                files.split(',').map(PathBuf::from).collect::<Vec<_>>(),
            )
        })
        .filter(|(_, files)| {
            files
                .iter()
                .any(|f| f.file_name().is_some_and(|n| n == COMPOSE_FILE))
        })
        .collect()
}

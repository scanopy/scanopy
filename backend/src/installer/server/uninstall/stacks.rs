//! Finds the server's Compose stacks among everything Docker has on this host.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use super::super::existing::database_volume;
use crate::server::license::install_artifacts::{COMPOSE_FILE, ComposeStack};

const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
const CONFIG_FILES: &str = "com.docker.compose.project.config_files";
const WORKING_DIR: &str = "com.docker.compose.project.working_dir";
const FAILED: &str = "Docker couldn't list its containers and volumes";
/// The services of the server's compose file.
const SERVICES: [&str; 3] = ["server", "postgres", "daemon"];

/// A Compose stack of the server on this host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::installer::server) struct ComposeStackHere {
    pub(super) project: String,
    /// The files it was started from, in the order they were given. None when its containers don't
    /// name them. `docker compose` passes such containers over, so they go by name.
    pub(super) config_files: Vec<PathBuf>,
    /// The folder it was started in, where its settings are.
    pub(super) folder: Option<PathBuf>,
    /// The names of its containers.
    pub(super) containers: Vec<String>,
    /// Its volumes, by name.
    pub(super) volumes: Vec<String>,
    /// The containers outside the stack that mount one of its volumes, with that volume.
    pub(super) used_by: Vec<(String, String)>,
}

impl ComposeStackHere {
    /// The stack as `docker compose` takes it.
    pub(in crate::installer::server) fn compose(&self) -> ComposeStack {
        ComposeStack::from_docker(&self.project, &self.config_files)
    }
}

/// A container, running or stopped.
#[derive(Debug, Clone, Default)]
pub(super) struct Container {
    pub(super) name: String,
    pub(super) labels: HashMap<String, String>,
    /// Whether its environment has a license key, which only a self-hosted plan's server gets.
    pub(super) licensed: bool,
    /// The volumes it mounts, by name.
    pub(super) volumes: Vec<String>,
}

impl Container {
    fn label(&self, name: &str) -> &str {
        self.labels.get(name).map_or("", String::as_str)
    }

    fn config_files(&self) -> Vec<PathBuf> {
        let files = self.label(CONFIG_FILES).split(',');
        files
            .filter(|file| !file.is_empty())
            .map(PathBuf::from)
            .collect()
    }

    /// Whether the server's stack `project` has it. Another stack can have the same project name, so
    /// the files it was started from say it. Without them, its service does, in a project whose
    /// server is `licensed`.
    fn is_in(&self, project: &str, licensed: bool) -> bool {
        let files = self.config_files();
        self.label(PROJECT) == project
            && if files.is_empty() {
                licensed && SERVICES.contains(&self.label(SERVICE))
            } else {
                files.iter().any(|file| is_compose_file(file))
            }
    }

    fn is_licensed_server(&self) -> bool {
        self.licensed && self.label(SERVICE) == "server" && self.config_files().is_empty()
    }
}

fn is_compose_file(file: &Path) -> bool {
    file.file_name().is_some_and(|name| name == COMPOSE_FILE)
}

/// The volumes the server's compose file declares.
fn declared_volumes(project: &str) -> [String; 2] {
    [database_volume(project), format!("{project}_daemon-config")]
}

/// The server's Compose stacks on this host. None when Docker isn't installed, and an error when it
/// can't say.
///
/// They come from the containers, not from `docker compose ls`: two stacks can have one project
/// name, and `ls` then gives the files of both as if they were one stack's.
pub(in crate::installer::server) fn compose_projects() -> Result<Vec<ComposeStackHere>> {
    Ok(servers_among(&containers()?, &volumes(None)?))
}

/// The server's stacks among `containers`. `volumes` are the names of all volumes, each with the
/// project Compose made it for.
pub(super) fn servers_among(
    containers: &[Container],
    volumes: &[(String, String)],
) -> Vec<ComposeStackHere> {
    let mut projects: Vec<&str> = Vec::new();
    for container in containers {
        let project = container.label(PROJECT);
        if !projects.contains(&project) && !project.is_empty() {
            projects.push(project);
        }
    }
    let stacks = projects.into_iter().map(|project| {
        let in_project = |c: &&Container| c.label(PROJECT) == project;
        let licensed = containers
            .iter()
            .filter(in_project)
            .any(Container::is_licensed_server);
        let (own, others): (Vec<&Container>, Vec<&Container>) = containers
            .iter()
            .partition(|container| container.is_in(project, licensed));
        let declared = declared_volumes(project);
        // Of the volumes it mounts, one made outside Compose is the user's.
        let volumes: Vec<String> = volumes
            .iter()
            .filter(|(name, of)| {
                declared.contains(name)
                    || (of == project && own.iter().any(|c| c.volumes.contains(name)))
            })
            .map(|(name, _)| name.clone())
            .collect();
        let used_by = others
            .iter()
            .flat_map(|c| {
                c.volumes
                    .iter()
                    .map(|volume| (c.name.clone(), volume.clone()))
            })
            .filter(|(_, volume)| volumes.contains(volume))
            .collect();
        let config_files = config_files(&own);
        let folder = match config_files.first() {
            Some(file) => file.parent().map(Path::to_path_buf),
            None => own
                .iter()
                .map(|container| PathBuf::from(container.label(WORKING_DIR)))
                .find(|folder| folder.is_absolute()),
        };
        ComposeStackHere {
            project: project.to_string(),
            config_files,
            folder,
            containers: own.iter().map(|container| container.name.clone()).collect(),
            volumes,
            used_by,
        }
    });
    stacks
        .filter(|stack| !stack.containers.is_empty())
        .collect()
}

/// The files a stack was started from. A file added after the first start is only on the containers
/// it changed, so the longest list goes first and keeps its order.
fn config_files(own: &[&Container]) -> Vec<PathBuf> {
    let mut lists: Vec<Vec<PathBuf>> = own.iter().map(|c| c.config_files()).collect();
    lists.sort_by_key(|list| std::cmp::Reverse(list.len()));
    let mut files: Vec<PathBuf> = Vec::new();
    for file in lists.into_iter().flatten() {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// The server's volumes under the name `project`, when no container is left that uses them or has
/// that project name.
pub(super) fn volumes_left(project: &str) -> Result<Vec<String>> {
    let declared = declared_volumes(project);
    let used = containers()?.iter().any(|container| {
        container.label(PROJECT) == project
            || container.volumes.iter().any(|v| declared.contains(v))
    });
    if used {
        return Ok(Vec::new());
    }
    let names = volumes(None)?.into_iter().map(|(name, _)| name);
    Ok(names.filter(|name| declared.contains(name)).collect())
}

/// Every volume Docker has, or those Compose made for `project`, each with its project.
pub(super) fn volumes(project: Option<&str>) -> Result<Vec<(String, String)>> {
    let format = format!("{{{{.Name}}}}\t{{{{.Label \"{PROJECT}\"}}}}");
    let listed = docker(&["volume", "ls", "--format", &format])?;
    let volumes = listed.lines().map(|line| {
        let (name, of) = line.split_once('\t').unwrap_or((line, ""));
        (name.to_string(), of.to_string())
    });
    Ok(volumes
        .filter(|(_, of)| project.is_none_or(|project| of == project))
        .collect())
}

/// Every container Docker has, stopped ones too.
fn containers() -> Result<Vec<Container>> {
    let ids = docker(&["ps", "--all", "--quiet"])?;
    let ids: Vec<&str> = ids.lines().collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let out = Command::new("docker")
        .args(["container", "inspect"])
        .args(ids)
        .output()
        .context(FAILED)?;
    inspected(
        out.status.success(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

/// The containers `docker container inspect` printed. One that ended since it was listed makes the
/// command fail, and Docker still prints the others.
pub(super) fn inspected(success: bool, stdout: &str, stderr: &str) -> Result<Vec<Container>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Inspected {
        name: String,
        config: Config,
        #[serde(default)]
        mounts: Vec<Mount>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Config {
        labels: Option<HashMap<String, String>>,
        env: Option<Vec<String>>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Mount {
        #[serde(rename = "Type")]
        mount_type: String,
        name: Option<String>,
    }
    let mut problems = stderr.lines().filter(|line| !line.trim().is_empty());
    let only_gone = problems.all(|line| line.to_lowercase().contains("no such container"));
    if !success && (stderr.trim().is_empty() || !only_gone) {
        anyhow::bail!("{FAILED}: {}", stderr.trim());
    }
    let found: Vec<Inspected> = serde_json::from_str(stdout).context(FAILED)?;
    let containers = found.into_iter().map(|container| Container {
        name: container.name.trim_start_matches('/').to_string(),
        labels: container.config.labels.unwrap_or_default(),
        licensed: container.config.env.unwrap_or_default().iter().any(|var| {
            var.split_once('=').is_some_and(|(name, value)| {
                name.starts_with("SCANOPY_LICENSE_KEY") && !value.is_empty()
            })
        }),
        volumes: container
            .mounts
            .into_iter()
            .filter(|mount| mount.mount_type == "volume")
            .filter_map(|mount| mount.name)
            .collect(),
    });
    Ok(containers.collect())
}

/// What `docker` printed. Nothing when it isn't installed.
fn docker(args: &[&str]) -> Result<String> {
    let out = match Command::new("docker").args(args).output() {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e).context(FAILED),
    };
    if !out.status.success() {
        let problem = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("{FAILED}: {}", problem.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

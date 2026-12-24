//! The files a server's install made, which its uninstall deletes, told from the user's own beside
//! them.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::BACKUP_SUFFIX;
use super::download::{LICENSE_KEY_FILE, SETTINGS_FILE, compose_download_files};
use crate::server::daemons::r#impl::install_artifacts::DAEMON_BUNDLE_FOLDER;
use crate::server::launch::SERVICE_LOG_FILE;
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, NEW_SUFFIX, POSTGRES_SETUP_FILE, quote_bash,
};

/// What a server install put in a folder, which an uninstall deletes. The user can keep other files
/// there, and a daemon its config, so the folder goes only when nothing else is in it.
#[derive(Default)]
pub(super) struct OwnFiles {
    pub(super) paths: Vec<PathBuf>,
    /// The folders that go once they are empty, a folder inside another first.
    pub(super) folders: Vec<PathBuf>,
}

impl OwnFiles {
    /// The entries of `folder` whose name is the install's by `is_own`, which also gets whether the
    /// entry is a folder. A link isn't one: it goes, and what it points at stays.
    pub(super) fn find(folder: &Path, is_own: impl Fn(&str, bool) -> bool) -> Result<Self> {
        let failed = || format!("Failed to read {}", folder.display());
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(failed),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.with_context(failed)?;
            let is_folder = entry.file_type().with_context(failed)?.is_dir();
            if is_own(&entry.file_name().to_string_lossy(), is_folder) {
                paths.push(entry.path());
            }
        }
        paths.sort();
        Ok(Self {
            paths,
            folders: vec![folder.to_path_buf()],
        })
    }

    /// Deletes what [`Self::find`] listed, and says what stays: the file a link points at, and other
    /// files in the folder.
    pub(super) fn delete(&self) -> Result<()> {
        for path in &self.paths {
            let kept = path
                .is_symlink()
                .then(|| path.canonicalize().ok())
                .flatten();
            if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            }
            .with_context(|| format!("Failed to delete {}", path.display()))?;
            if let Some(kept) = kept {
                println!(
                    "{}: Kept ({} was a link to it)",
                    kept.display(),
                    path.display()
                );
            }
        }
        let mut stays = false;
        for folder in &self.folders {
            stays = match std::fs::remove_dir(folder) {
                Ok(()) => false,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => true,
                Err(e) => {
                    return Err(e)
                        .with_context(|| format!("Failed to delete {}", folder.display()));
                }
            };
        }
        match self.folders.last() {
            Some(folder) if stays => print_kept(folder),
            _ => Ok(()),
        }
    }
}

/// Names what an uninstall leaves in `folder`.
fn print_kept(folder: &Path) -> Result<()> {
    let mut kept = std::fs::read_dir(folder)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.path()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .with_context(|| format!("Failed to read {}", folder.display()))?;
    kept.sort();
    println!("Kept, since the server's install didn't make them:");
    for path in kept.iter().take(KEPT_SHOWN) {
        println!("  {}", path.display());
    }
    if kept.len() > KEPT_SHOWN {
        println!("  and {} more", kept.len() - KEPT_SHOWN);
    }
    Ok(())
}

const KEPT_SHOWN: usize = 20;

/// Whether an install wrote the file `name` for the settings file `settings`: the file, a dated copy
/// of an earlier one, or a new one an interrupted install left. A copy the user made has another
/// name.
fn is_settings_file(name: &str, settings: &str) -> bool {
    name.strip_prefix(settings).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with(NEW_SUFFIX)
            || rest.strip_prefix('.').is_some_and(|suffix| {
                chrono::NaiveDateTime::parse_from_str(suffix, BACKUP_SUFFIX).is_ok()
            })
    })
}

/// The Linux binary install's files in its program `folder`. A Compose server kept there has a folder
/// of daemon files too, which is that server's, and the Proxmox helper script's install has its `.env`.
pub(super) fn program_files(folder: &Path) -> Result<OwnFiles> {
    let compose = folder.join(COMPOSE_FILE).exists();
    OwnFiles::find(folder, |name, is_folder| {
        if is_folder {
            name == DAEMON_BUNDLE_FOLDER && !compose
        } else {
            name == "scanopy-server"
                || name == "scanopy-server.new"
                || (name.starts_with("scanopy-server.") && name.ends_with(".old"))
        }
    })
}

/// The binary install's files in its settings `folder` on Linux, which can also hold a daemon's
/// config and the files credentials are read from.
pub(super) fn settings_files(folder: &Path) -> Result<OwnFiles> {
    OwnFiles::find(folder, |name, is_folder| {
        !is_folder && is_settings_file(name, "server.env")
    })
}

/// The binary install's files in the Windows data `folder`, which can also hold a daemon's config
/// and log and the files credentials are read from.
pub(super) fn windows_data_files(folder: &Path) -> Result<OwnFiles> {
    OwnFiles::find(folder, |name, is_folder| {
        if is_folder {
            name == DAEMON_BUNDLE_FOLDER
        } else {
            is_settings_file(name, "server.env")
                || ["server.env.new", SERVICE_LOG_FILE, POSTGRES_SETUP_FILE].contains(&name)
        }
    })
}

/// A Compose server, and what `--purge` deletes of it besides its volumes.
pub(super) struct ComposeServer {
    pub(super) project: String,
    pub(super) config_files: Vec<PathBuf>,
    /// The compose file, the settings with their copies, the daemon files, and what an air-gapped
    /// download put beside them.
    pub(super) own: OwnFiles,
}

impl ComposeServer {
    pub(super) fn find(project: String, config_files: Vec<PathBuf>) -> Result<Self> {
        let mut own = OwnFiles::default();
        if let Some(folder) = config_files.first().and_then(|file| file.parent()) {
            let downloaded = if folder.join(SETTINGS_FILE).is_file()
                && folder.join(LICENSE_KEY_FILE).is_file()
            {
                compose_download_files()
            } else {
                Vec::new()
            };
            own = OwnFiles::find(folder, |name, is_folder| {
                if is_folder {
                    name == DAEMON_BUNDLE_FOLDER
                } else {
                    is_settings_file(name, ".env") || downloaded.iter().any(|file| file == name)
                }
            })?;
            let data = folder.join(SERVER_DATA_FOLDER);
            if data.is_dir() && !data.is_symlink() {
                own.folders.insert(0, data);
            }
        }
        // Compose can run it from another folder than the settings'.
        own.paths.extend(
            config_files
                .iter()
                .filter(|file| file.file_name().is_some_and(|name| name == COMPOSE_FILE))
                .filter(|file| file.symlink_metadata().is_ok())
                .cloned(),
        );
        Ok(Self {
            project,
            config_files,
            own,
        })
    }

    /// The command that deletes what a plain uninstall keeps: the volumes, then the same files a
    /// purge deletes.
    pub(super) fn delete_command(&self) -> String {
        let quote = |path: &PathBuf| format!(" {}", quote_bash(&path.to_string_lossy()));
        let config: String = self
            .config_files
            .iter()
            .map(|file| format!(" -f{}", quote(file)))
            .collect();
        let mut command = format!(
            "sudo docker compose -p {}{config} down --volumes",
            quote_bash(&self.project)
        );
        let paths: String = self.own.paths.iter().map(quote).collect();
        if !paths.is_empty() {
            command.push_str(&format!(" && sudo rm -r{paths}"));
        }
        let folders: String = self.own.folders.iter().map(quote).collect();
        if !folders.is_empty() {
            command.push_str(&format!(
                " && sudo rmdir --ignore-fail-on-non-empty{folders}"
            ));
        }
        command
    }
}

/// The folder the compose file mounts for the server, which Docker makes. The server writes nothing
/// in it.
const SERVER_DATA_FOLDER: &str = "data";

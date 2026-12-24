//! The files a server's install made, which its uninstall deletes, told from the user's own beside
//! them.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::super::BACKUP_SUFFIX;
use super::super::download::{Download, LICENSE_KEY_FILE, SETTINGS_FILE};
use super::Tally;
use crate::server::daemons::r#impl::install_artifacts::{
    DAEMON_BUNDLE_FOLDER, DAEMON_BUNDLE_VERSION_FILE, DaemonBundleFile,
};
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, NEW_SUFFIX, quote_bash, quote_powershell,
};

/// What a server install put in a folder, which an uninstall deletes. The user can keep other files
/// there, and a daemon its config, so the folder goes only when nothing else is in it.
#[derive(Default)]
pub(super) struct OwnFiles {
    /// The settings and keys last: a deletion that stops partway leaves those, and the next run
    /// finds the install by them.
    pub(super) paths: Vec<PathBuf>,
    /// The folders inside `folder` that go once they are empty.
    pub(super) inner: Vec<PathBuf>,
    pub(super) folder: PathBuf,
}

impl OwnFiles {
    /// The files of `folder` whose name is the install's by `is_own`. A link is one: it goes, and
    /// what it points at stays.
    pub(super) fn find(folder: &Path, is_own: impl Fn(&str) -> bool) -> Result<Self> {
        let failed = || format!("Failed to read {}", folder.display());
        let mut own = Self {
            folder: folder.to_path_buf(),
            ..Self::default()
        };
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(own),
            Err(e) => return Err(e).with_context(failed),
        };
        for entry in entries {
            let entry = entry.with_context(failed)?;
            let is_folder = entry.file_type().with_context(failed)?.is_dir();
            if !is_folder && is_own(&entry.file_name().to_string_lossy()) {
                own.add(entry.path());
            }
        }
        Ok(own)
    }

    /// Adds the daemon files a server hands out, and their folder.
    pub(super) fn with_bundle(mut self) -> Result<Self> {
        let bundle = Self::find(&self.folder.join(DAEMON_BUNDLE_FOLDER), is_bundle_file)?;
        if bundle.folder.is_symlink() {
            self.add(bundle.folder);
        } else if bundle.folder.is_dir() {
            self.inner.push(bundle.folder);
            bundle.paths.into_iter().for_each(|path| self.add(path));
        }
        Ok(self)
    }

    pub(super) fn add(&mut self, path: PathBuf) {
        self.paths.push(path);
        self.paths.sort_by_key(|path| (rank(path), path.clone()));
    }

    /// Deletes the files, going on past one that fails.
    pub(super) fn delete(&self, tally: &mut Tally) {
        for path in &self.paths {
            let target = path
                .is_symlink()
                .then(|| path.canonicalize().ok())
                .flatten();
            match std::fs::remove_file(path) {
                Ok(()) => tally.deleted(&path.display().to_string()),
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => {
                    tally.left(
                        format!("{} wasn't deleted: {e}", path.display()),
                        delete_files_command([path]),
                    );
                    continue;
                }
            }
            if let Some(target) = target {
                println!(
                    "{}: Kept ({} was a link to it)",
                    target.display(),
                    path.display()
                );
            }
        }
    }

    /// Deletes the folders once nothing else is in them, and names what stays. A folder that is a
    /// link or a mount stays: an administrator set that up.
    pub(super) fn delete_empty_folders(&self) {
        for folder in &self.inner {
            let _ = std::fs::remove_dir(folder);
        }
        if !self.folder.is_symlink() {
            let _ = std::fs::remove_dir(&self.folder);
        }
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        let mut kept: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        kept.retain(|path| !self.paths.contains(path));
        kept.sort();
        if kept.is_empty() {
            println!("Folder at {}: Kept", self.folder.display());
            return;
        }
        println!("Kept in {}:", self.folder.display());
        for path in kept.iter().take(KEPT_SHOWN) {
            println!("  {}", path.display());
        }
        if kept.len() > KEPT_SHOWN {
            println!("  and {} more", kept.len() - KEPT_SHOWN);
        }
    }
}

const KEPT_SHOWN: usize = 20;

/// Where a file comes in the deletion.
fn rank(path: &Path) -> u8 {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    match name.as_ref() {
        ".env" | "server.env" => 3,
        SETTINGS_FILE | LICENSE_KEY_FILE => 2,
        name if is_settings_file(name, ".env") || is_settings_file(name, "server.env") => 2,
        COMPOSE_FILE => 1,
        _ => 0,
    }
}

/// The command that deletes `paths`, for the user to run.
pub(super) fn delete_files_command<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> String {
    let paths = paths.into_iter().map(|path| path.to_string_lossy());
    if cfg!(windows) {
        let paths: Vec<_> = paths.map(|path| quote_powershell(&path)).collect();
        format!("Remove-Item -Force -LiteralPath {}", paths.join(", "))
    } else {
        let paths: Vec<_> = paths.map(|path| quote_bash(&path)).collect();
        format!("sudo rm -f {}", paths.join(" "))
    }
}

/// Whether an install wrote the file `name` for the settings file `settings`: the file, a dated copy
/// of an earlier one, or a new one an interrupted install left. A copy the user made has another
/// name.
pub(super) fn is_settings_file(name: &str, settings: &str) -> bool {
    name.strip_prefix(settings).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with(NEW_SUFFIX)
            || rest.strip_prefix('.').is_some_and(|suffix| {
                chrono::NaiveDateTime::parse_from_str(suffix, BACKUP_SUFFIX).is_ok()
            })
    })
}

/// Whether `name` is a file of the daemon bundle, or one whose download stopped partway.
fn is_bundle_file(name: &str) -> bool {
    name == DAEMON_BUNDLE_VERSION_FILE
        || name
            .strip_suffix(".part")
            .unwrap_or(name)
            .parse::<DaemonBundleFile>()
            .is_ok()
}

/// The files `scanopy server download` put in `folder`. The program that is running stays on
/// Windows, which can't delete it.
pub(super) fn download_files(folder: &Path) -> Result<OwnFiles> {
    let download = Download::in_folder(folder);
    let running = std::env::current_exe()
        .ok()
        .filter(|_| cfg!(windows))
        .filter(|exe| exe.parent() == Some(folder))
        .and_then(|exe| exe.file_name().map(|name| name.to_os_string()));
    let own = OwnFiles::find(folder, |name| {
        download.has(name) && running.as_ref().is_none_or(|exe| exe != name)
    })?;
    if download.is_here() {
        own.with_bundle()
    } else {
        Ok(own)
    }
}

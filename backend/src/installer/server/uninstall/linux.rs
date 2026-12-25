//! Uninstalls the server the Linux install set up as a systemd service.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use super::compose::ComposeServer;
use super::own_files::{OwnFiles, delete_files_command, is_settings_file};
use super::{
    DATABASE, LINUX_PROGRAM_DIR, Tally, created_by_install, kept_database, server_service,
    settings_text,
};
use crate::installer::service_manager;
use crate::server::launch::SERVICE_ID;
use crate::server::license::install_artifacts::{COMPOSE_FILE, PG_HBA_MARK};

const DROP_DATABASE: &str =
    "cd / && sudo -u postgres dropdb scanopy && sudo -u postgres dropuser scanopy";
/// Where the Proxmox helper script puts the server's program.
const HELPER_SCRIPT_PROGRAM: &str = "/usr/bin/scanopy-server";

/// What the install put on this host.
pub(super) struct LinuxInstall {
    service: bool,
    pub(super) program: OwnFiles,
    settings: OwnFiles,
    /// The text of the settings.
    env: Option<String>,
    /// The account the service runs as.
    account: bool,
}

impl LinuxInstall {
    /// Stops when the server's service is someone else's, and then says how to remove the `stacks`.
    pub(super) fn find(program: &Path, settings: &Path, stacks: &[ComposeServer]) -> Result<Self> {
        let unit = Path::new("/etc/systemd/system").join(format!("{SERVICE_ID}.service"));
        let service = match std::fs::read_to_string(&unit) {
            Ok(text) => {
                if let Some(problem) = other_owner(&text, &unit) {
                    anyhow::bail!("{problem}{}", remove_yourself(stacks));
                }
                true
            }
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => {
                return Err(e).with_context(|| format!("Failed to read {}", unit.display()));
            }
        };
        let mut install = Self::in_folders(program, settings)?;
        install.service = service;
        install.account = install.is_here() && has_account();
        Ok(install)
    }

    fn in_folders(program: &Path, settings: &Path) -> Result<Self> {
        let mut program_files = OwnFiles::find(program, |name| {
            name == "scanopy-server" || name == "scanopy-server.new"
        })?;
        // A Compose server kept there has daemon files too, which are that server's.
        if !program.join(COMPOSE_FILE).exists() {
            program_files = program_files.with_bundle()?;
        }
        let settings = OwnFiles::find(settings, |name| is_settings_file(name, "server.env"))?;
        Ok(Self {
            service: false,
            env: settings_text(&settings)?,
            program: program_files,
            settings,
            account: false,
        })
    }

    pub(super) fn is_here(&self) -> bool {
        self.service || !self.program.paths.is_empty() || !self.settings.paths.is_empty()
    }

    fn created_database(&self) -> bool {
        self.env.as_deref().is_some_and(created_by_install)
    }

    /// What `--purge` deletes, for the user to read first.
    pub(super) fn purge_list(&self) -> Vec<String> {
        let mut list = Vec::new();
        if self.service {
            list.push(format!("Service '{SERVICE_ID}'"));
        }
        if self.created_database() {
            list.push(format!(
                "Database '{DATABASE}' in the local PostgreSQL, with every host, scan and user"
            ));
        }
        if self.account {
            list.push(format!("Account '{DATABASE}'"));
        }
        let files = self.program.paths.iter().chain(&self.settings.paths);
        list.extend(files.map(|path| path.display().to_string()));
        list
    }

    /// The database, when `--purge` keeps it.
    pub(super) fn kept_database(&self) -> Option<String> {
        let env = self.env.as_deref()?;
        (!created_by_install(env)).then(|| kept_database(env, DROP_DATABASE))
    }

    /// The service and the program, and with `purge` the database, the account and the settings.
    pub(super) fn remove(&self, tally: &mut Tally, purge: bool) {
        if self.service {
            match service_manager::deregister_service(&server_service()) {
                Ok(_) => tally.deleted(&format!("Service '{SERVICE_ID}'")),
                Err(e) => tally.left(
                    format!("{e:#}"),
                    format!("sudo systemctl disable --now {SERVICE_ID}"),
                ),
            }
        }
        self.program.delete(tally);
        if purge && self.account {
            match delete_account() {
                Ok(()) => tally.deleted(&format!("Account '{DATABASE}'")),
                Err(e) => tally.left(format!("{e:#}"), format!("sudo userdel {DATABASE}")),
            }
        }
        self.remove_data(tally, purge, drop_database);
    }

    /// The database, then the settings: they say that the install created the database, so they
    /// stay when dropping it fails.
    pub(super) fn remove_data(
        &self,
        tally: &mut Tally,
        purge: bool,
        drop_database: impl FnOnce() -> Result<()>,
    ) {
        if self.settings.paths.is_empty() {
            return;
        }
        let database = format!("Database '{DATABASE}' in the local PostgreSQL");
        if !purge {
            if self.created_database() {
                tally.kept(&database);
            }
            tally.kept(&format!(
                "Settings at {} (license key, database password)",
                self.settings.folder.display()
            ));
            return;
        }
        if self.created_database() {
            if let Err(e) = drop_database() {
                tally.left(
                    format!(
                        "The database wasn't deleted, and the settings in {} were kept: {e:#}. If PostgreSQL is no longer on this host, run only the command that deletes the settings",
                        self.settings.folder.display()
                    ),
                    format!(
                        "{DROP_DATABASE}\n  {}",
                        delete_files_command(&self.settings.paths)
                    ),
                );
                return;
            }
            tally.deleted(&database);
        }
        self.settings.delete(tally);
    }

    pub(super) fn files(&self) -> [&OwnFiles; 2] {
        [&self.program, &self.settings]
    }
}

/// Why the uninstall can't go on, when the service that `text`, its `unit` file, describes runs a
/// program the install didn't put there.
pub(super) fn other_owner(text: &str, unit: &Path) -> Option<String> {
    let program = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("ExecStart="))
        .and_then(|command| command.split_whitespace().next())
        .unwrap_or("no program");
    if Path::new(program) == server_service().bin_path {
        return None;
    }
    let service = format!(
        "The service {SERVICE_ID} ({}) runs {program}",
        unit.display()
    );
    Some(if program == HELPER_SCRIPT_PROGRAM {
        format!(
            "{service}, which the Proxmox helper script installed. Nothing was changed. To remove that server with all its data, delete its container in Proxmox."
        )
    } else {
        format!(
            "{service}. Scanopy didn't set this service up. Nothing was changed. Rename or remove {}, then run this again.",
            unit.display()
        )
    })
}

/// The commands that remove the Compose servers on a host where the uninstall can't.
fn remove_yourself(stacks: &[ComposeServer]) -> String {
    stacks
        .iter()
        .map(|stack| {
            format!(
                "\nTo remove the Compose server '{}' on this host with its data, run:\n  {}",
                stack.compose.project,
                stack.delete_command()
            )
        })
        .collect()
}

/// Whether the account the install creates is here. A login account of the same name has another
/// home.
fn has_account() -> bool {
    Command::new("getent")
        .args(["passwd", DATABASE])
        .output()
        .is_ok_and(|out| is_service_account(&String::from_utf8_lossy(&out.stdout)))
}

/// Whether a line of the account list is the account the install creates, by its home.
pub(super) fn is_service_account(entry: &str) -> bool {
    entry.trim().split(':').nth(5) == Some(LINUX_PROGRAM_DIR)
}

fn delete_account() -> Result<()> {
    let status = Command::new("userdel")
        .arg(DATABASE)
        .status()
        .context("Failed to run userdel")?;
    if !status.success() {
        anyhow::bail!("Deleting the account '{DATABASE}' failed ({status})");
    }
    Ok(())
}

fn drop_database() -> Result<()> {
    let hba = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-XAtc", "SHOW hba_file"])
        .current_dir("/")
        .output()
        .context("Failed to run psql")?;
    if !hba.status.success() {
        anyhow::bail!(
            "PostgreSQL didn't answer: {}",
            String::from_utf8_lossy(&hba.stderr).trim()
        );
    }
    let hba = PathBuf::from(String::from_utf8_lossy(&hba.stdout).trim());
    let text = std::fs::read_to_string(&hba)
        .with_context(|| format!("Failed to read {}", hba.display()))?;
    if text.lines().any(|line| line.ends_with(PG_HBA_MARK)) {
        let kept: String = text
            .split_inclusive('\n')
            .filter(|line| !line.trim_end().ends_with(PG_HBA_MARK))
            .collect();
        std::fs::write(&hba, kept).with_context(|| format!("Failed to write {}", hba.display()))?;
        println!("Login lines for 'scanopy' in {}: Removed", hba.display());
    }
    for (program, what) in [("dropdb", "database"), ("dropuser", "role")] {
        let status = Command::new("sudo")
            .args(["-u", "postgres", program, "--if-exists", DATABASE])
            .current_dir("/")
            .status()
            .with_context(|| format!("Failed to run {program}"))?;
        if !status.success() {
            anyhow::bail!("Dropping the {what} '{DATABASE}' failed ({status})");
        }
    }
    Ok(())
}

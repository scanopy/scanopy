//! Uninstalls the server the Windows install set up as a service.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use super::own_files::{OwnFiles, delete_files_command, is_settings_file};
use super::{DATABASE, Tally, created_by_install, kept_database, server_service, settings_text};
use crate::installer::{data_folder, service_manager};
use crate::server::launch::{SERVICE_EXE, SERVICE_ID, SERVICE_LOG_FILE};
use crate::server::license::install_artifacts::{
    InstallerSetting, POSTGRES_SETUP_FILE, SettingsFile, WINDOWS_POSTGRES_SERVICE,
    local_database_password,
};

const DELETE_POSTGRES: &str = "Windows Settings > Apps, by uninstalling PostgreSQL 17";

/// What the install put on this host.
pub(super) struct WindowsInstall {
    /// The settings, the log and the daemon files.
    pub(super) data: OwnFiles,
    /// The text of the settings.
    env: Option<String>,
}

impl WindowsInstall {
    /// Reads the settings in `data` once only administrators can change them.
    pub(super) fn find(data: &Path) -> Result<Self> {
        data_folder::limit_for_uninstall(data)?;
        Self::in_folder(data)
    }

    pub(super) fn in_folder(data: &Path) -> Result<Self> {
        let data = OwnFiles::find(data, |name| {
            is_settings_file(name, "server.env")
                || ["server.env.new", SERVICE_LOG_FILE, POSTGRES_SETUP_FILE].contains(&name)
        })?
        .with_bundle()?;
        Ok(Self {
            env: settings_text(&data)?,
            data,
        })
    }

    pub(super) fn is_here(&self) -> bool {
        !self.data.paths.is_empty() || program().is_some_and(|exe| exe.exists())
    }

    fn created_database(&self) -> bool {
        self.env.as_deref().is_some_and(created_by_install)
    }

    /// What `--purge` deletes, for the user to read first.
    pub(super) fn purge_list(&self) -> Vec<String> {
        let mut list = Vec::new();
        if let Some(exe) = program().filter(|exe| exe.exists()) {
            list.push(format!("Service '{SERVICE_ID}'"));
            list.push(exe.display().to_string());
        }
        if has_firewall_rule() {
            list.push(format!("Firewall rule '{SERVICE_ID}'"));
        }
        if self.created_database() && postgres_uninstaller().exists() {
            list.push(format!(
                "Database '{DATABASE}' in the local PostgreSQL, with every host, scan and user"
            ));
            list.push(format!(
                "PostgreSQL 17 at {}, unless it holds other databases",
                postgres_dir().display()
            ));
        }
        list.extend(
            self.data
                .paths
                .iter()
                .map(|path| path.display().to_string()),
        );
        list
    }

    /// The database, when `--purge` keeps it.
    pub(super) fn kept_database(&self) -> Option<String> {
        let env = self.env.as_deref()?;
        (!created_by_install(env)).then(|| kept_database(env, DELETE_POSTGRES))
    }

    /// The service, its firewall rule and program, and with `purge` the database and the data.
    pub(super) fn remove(&self, tally: &mut Tally, purge: bool) {
        match service_manager::deregister_service(&server_service()) {
            Ok(true) => tally.deleted(&format!("Service '{SERVICE_ID}'")),
            Ok(false) => {}
            Err(e) => tally.left(format!("{e:#}"), format!("sc.exe delete {SERVICE_ID}")),
        }
        if has_firewall_rule() {
            let rule = format!("Firewall rule '{SERVICE_ID}'");
            let delete = format!("Remove-NetFirewallRule -Name {SERVICE_ID}");
            if powershell_succeeds(&format!("{delete} -ErrorAction Stop")) {
                tally.deleted(&rule);
            } else {
                tally.left(format!("{rule} wasn't deleted"), delete);
            }
        }
        if let Some(exe) = program() {
            if exe.exists() {
                match crate::installer::daemon::remove_file_when_released(&exe) {
                    Ok(()) => tally.deleted(&exe.display().to_string()),
                    Err(e) => tally.left(
                        format!("{} wasn't deleted: {e}", exe.display()),
                        delete_files_command([&exe]),
                    ),
                }
            }
            // Upgrades leave the program they replaced beside the new one.
            for retired in crate::installer::daemon::remove_retired_binaries(&exe) {
                println!(
                    "Old program at {}: still in use. Delete it once that process exits.",
                    retired.display()
                );
            }
            // The daemon's program is in this folder too, and keeps it.
            if let Some(folder) = exe.parent() {
                let _ = std::fs::remove_dir(folder);
            }
        }
        self.remove_data(tally, purge, remove_database);
    }

    /// The database, then the data folder's files: the settings hold the password that drops the
    /// database, so they stay when that fails.
    pub(super) fn remove_data(
        &self,
        tally: &mut Tally,
        purge: bool,
        remove_database: impl FnOnce(&mut Tally, bool, &str, bool) -> Result<()>,
    ) {
        if self.data.paths.is_empty() {
            return;
        }
        if let Some(env) = self.env.as_deref().filter(|env| created_by_install(env)) {
            // An install that stopped before the database was there left nothing to ask PostgreSQL
            // for.
            let set_up = !self.data.folder.join(POSTGRES_SETUP_FILE).exists();
            if let Err(e) = remove_database(tally, purge, env, set_up) {
                tally.left(
                    format!(
                        "The database wasn't deleted, and the files in {} were kept: {e:#}. Uninstall PostgreSQL 17 in Windows Settings > Apps if nothing else uses it, then delete the files",
                        self.data.folder.display()
                    ),
                    delete_files_command(&self.data.paths),
                );
                return;
            }
        }
        if purge {
            self.data.delete(tally);
        } else {
            tally.kept(&format!(
                "Server data at {} (settings with the license key, log)",
                self.data.folder.display()
            ));
        }
    }
}

/// Whether the firewall rule the install script adds is here. An install from a settings file adds
/// none.
fn has_firewall_rule() -> bool {
    powershell_succeeds(&format!(
        "Get-NetFirewallRule -Name {SERVICE_ID} -ErrorAction Stop"
    ))
}

fn powershell_succeeds(command: &str) -> bool {
    Command::new("powershell")
        .args(["-NoProfile", "-Command", command])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The server's program.
fn program() -> Option<PathBuf> {
    #[allow(clippy::disallowed_methods, reason = "A variable of the host")]
    let program_files = std::env::var_os("ProgramFiles")?;
    Some(Path::new(&program_files).join("Scanopy").join(SERVICE_EXE))
}

/// The database, and PostgreSQL with it: the install adds PostgreSQL only where none is installed,
/// so a database it created means it put PostgreSQL here. Purge removes it unless it has gained
/// other databases.
fn remove_database(tally: &mut Tally, purge: bool, env: &str, set_up: bool) -> Result<()> {
    let postgres = postgres_dir();
    if !postgres.exists() {
        return Ok(());
    }
    let database = format!("Database '{DATABASE}' in the local PostgreSQL");
    let label = format!("PostgreSQL 17 at {}", postgres.display());
    if !purge {
        if set_up {
            tally.kept(&database);
        }
        tally.kept(&label);
        return Ok(());
    }
    if !postgres_uninstaller().exists() {
        println!(
            "Folder at {}: Kept (PostgreSQL was uninstalled from it). Delete it if nothing else uses it",
            postgres.display()
        );
        return Ok(());
    }
    if set_up {
        let others = other_databases(env)?;
        drop_database(env)?;
        tally.deleted(&database);
        if !others.is_empty() {
            println!(
                "{label}: Kept (it holds other databases: {})",
                others.join(", ")
            );
            return Ok(());
        }
    } else {
        check_new_cluster(&postgres.join("data"))?;
    }
    remove_postgres(&postgres)?;
    tally.deleted(&label);
    Ok(())
}

/// Stops when the PostgreSQL data in `data` holds more than a new cluster does. Without the scanopy
/// database there is no password to ask PostgreSQL with, and the PostgreSQL here can be the user's own.
/// PostgreSQL numbers the databases and tables that users add from 16384, and names their folders and
/// files by those numbers.
pub(super) fn check_new_cluster(data: &Path) -> Result<()> {
    let base = data.join("base");
    let failed = || format!("Failed to read {}", base.display());
    let databases = match std::fs::read_dir(&base) {
        Ok(databases) => databases,
        // The setup stopped before there was a cluster.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(failed),
    };
    let added = |name: &std::ffi::OsStr| {
        let name = name.to_string_lossy();
        let number = name.split(|c: char| !c.is_ascii_digit()).next();
        number
            .and_then(|number| number.parse::<u32>().ok())
            .is_some_and(|number| number >= 16384)
    };
    for database in databases {
        let database = database.with_context(failed)?;
        let mut holds_more = added(&database.file_name());
        if !holds_more && database.file_type().with_context(failed)?.is_dir() {
            for file in std::fs::read_dir(database.path()).with_context(failed)? {
                holds_more |= added(&file.with_context(failed)?.file_name());
            }
        }
        if holds_more {
            anyhow::bail!(
                "PostgreSQL 17 was kept, since {} holds databases or tables added after it was installed",
                data.display()
            );
        }
    }
    Ok(())
}

/// Drop the database as its owner, the scanopy role, with the password the env file holds. The
/// role stays: dropping it takes the PostgreSQL superuser, whose password the install never kept.
fn drop_database(env: &str) -> Result<()> {
    let status = psql(env, &format!("DROP DATABASE IF EXISTS {DATABASE}"))?
        .status()
        .context("Failed to run psql")?;
    if !status.success() {
        anyhow::bail!("Dropping the database '{DATABASE}' failed ({status})");
    }
    Ok(())
}

/// The databases in the local PostgreSQL besides scanopy and PostgreSQL's own.
fn other_databases(env: &str) -> Result<Vec<String>> {
    let out = psql(
        env,
        &format!(
            "SELECT datname FROM pg_database WHERE datname NOT IN ('postgres', 'template0', 'template1', '{DATABASE}')"
        ),
    )?
    .arg("-At")
    .output()
    .context("Failed to run psql")?;
    if !out.status.success() {
        anyhow::bail!(
            "Listing the local PostgreSQL's databases failed ({})",
            out.status
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect())
}

/// psql on the local PostgreSQL as the scanopy role, with the password the env file holds.
fn psql(env: &str, sql: &str) -> Result<Command> {
    let file = SettingsFile::parse(env);
    let password = file
        .get(&InstallerSetting::DatabaseUrl.env_var())
        .and_then(local_database_password)
        .context("The settings file has no password for the local database")?;
    let mut psql = Command::new(postgres_dir().join(r"bin\psql.exe"));
    psql.args([
        "-X",
        "-U",
        DATABASE,
        "-h",
        "localhost",
        "-d",
        "postgres",
        "-c",
        sql,
    ])
    .env("PGPASSWORD", password);
    Ok(psql)
}

/// Where the install's EnterpriseDB PostgreSQL 17 lives.
#[allow(clippy::disallowed_methods, reason = "A variable of the host")]
fn postgres_dir() -> PathBuf {
    Path::new(&std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"PostgreSQL\17")
}

fn postgres_uninstaller() -> PathBuf {
    postgres_dir().join("uninstall-postgresql.exe")
}

/// Whether Windows has a service called `name`.
pub(in crate::installer::server) fn windows_service_exists(name: &str) -> bool {
    Command::new("sc")
        .args(["query", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Run PostgreSQL's own uninstaller, then delete the folder it keeps. The uninstaller leaves the
/// data folder, whose superuser password the install never kept, and a later install would find
/// that cluster and fail to create its role in it.
fn remove_postgres(dir: &Path) -> Result<()> {
    // Its output says the data folder stays, which the deletion below makes untrue, so it shows
    // only when it fails.
    let out = Command::new(postgres_uninstaller())
        .args(["--mode", "unattended"])
        .output()
        .context("Failed to run the PostgreSQL uninstaller")?;
    if !out.status.success() {
        anyhow::bail!(
            "The PostgreSQL uninstaller failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stdout).trim()
        );
    }
    // It can return before its service is gone, and the folder stays locked until then.
    for _ in 0..60 {
        if !windows_service_exists(WINDOWS_POSTGRES_SERVICE) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    std::fs::remove_dir_all(dir).with_context(|| format!("Failed to delete {}", dir.display()))?;
    // The PostgreSQL folder above it, once nothing else is in it.
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}

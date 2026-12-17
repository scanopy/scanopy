//! `scanopy server uninstall`: reverse whichever install this host holds (the Compose stack, the
//! systemd service, or the Windows service), and the integrated daemon with it.
//!
//! The server's data stays unless `--purge` is given: the database, the settings file that holds
//! the license key and the database password, and a Compose install's folder and volumes.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use clap::Args;

use crate::installer::daemon::integrated_daemon;
use crate::installer::daemon::uninstall::{
    remove_matching, remove_shared_binary, report_disposition,
};
use crate::installer::service_manager::{self, ServiceSpec};
use crate::server::launch::{SERVICE_EXE, SERVICE_ID};

/// The compose file every Compose install starts the stack from.
const COMPOSE_FILE: &str = "docker-compose.commercial.yml";
/// The binary install's program folder and settings folder on Linux.
pub(super) const LINUX_PROGRAM_DIR: &str = "/opt/scanopy";
pub(super) const LINUX_SETTINGS_DIR: &str = "/etc/scanopy";
/// The database and role a local database install creates, on both Linux and Windows.
const DATABASE: &str = "scanopy";

#[derive(Args)]
pub struct ServerUninstallArgs {
    /// Also delete the server's data: its database, and the settings file with the license key.
    #[arg(long)]
    pub purge: bool,
    /// Delete the data with --purge without asking first.
    #[arg(long)]
    pub yes: bool,
}

/// What one uninstall found and removed, for the closing line.
#[derive(Default)]
struct Tally {
    found: bool,
    removed: bool,
}

impl Tally {
    /// An item that was here: removed, or kept until `--purge`.
    fn item(&mut self, label: &str, removed: bool) {
        self.found = true;
        self.removed |= removed;
        report_disposition(label, removed);
    }

    /// An item that was here and goes in every uninstall.
    fn removed(&mut self, label: &str) {
        self.found = true;
        self.removed = true;
        println!("{label}: Removed");
    }
}

pub async fn run_uninstall(args: ServerUninstallArgs) -> Result<()> {
    if !service_manager::is_elevated() {
        eprintln!("{}", service_manager::elevation_hint());
        anyhow::bail!("Re-run the uninstall as an administrator.");
    }
    if args.purge && !args.yes {
        confirm_purge()?;
    }

    let mut tally = Tally::default();
    // Before the server's settings go: they say which daemon is the integrated one.
    if let Some(daemon) = integrated_daemon() {
        println!("Integrated daemon '{}':", daemon.label());
        if remove_matching(&daemon.slot, args.purge)? {
            tally.found = true;
            tally.removed = true;
        }
        let (removed, found) = remove_shared_binary(args.purge)?;
        tally.removed |= removed;
        tally.found |= found;
    }
    remove_compose(&mut tally, args.purge)?;
    if cfg!(windows) {
        remove_windows(&mut tally, args.purge)?;
    } else {
        remove_linux(&mut tally, args.purge)?;
    }

    if tally.removed {
        println!("Scanopy server uninstalled.");
    } else if tally.found {
        println!("Nothing removed. Re-run with --purge to delete the kept data.");
    } else {
        println!("Nothing to remove. No Scanopy server install found on this host.");
    }
    Ok(())
}

/// Ask before deleting the data, which holds every host, scan and user the server recorded.
fn confirm_purge() -> Result<()> {
    if !std::io::stdin().is_terminal() {
        anyhow::bail!(
            "--purge deletes the server's database and settings. Add --yes to run it without a terminal."
        );
    }
    print!(
        "--purge deletes the server's database, with every host, scan and user it holds, and its settings file with the license key. Type yes to continue: "
    );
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

/// Stop every Compose stack started from the server's compose file, and with `--purge` delete its
/// volumes and its folder, which holds `.env` with the license key.
fn remove_compose(tally: &mut Tally, purge: bool) -> Result<()> {
    for (project, config_files) in compose_projects() {
        let mut down = Command::new("docker");
        down.args(["compose", "-p", &project]);
        for file in &config_files {
            down.arg("-f").arg(file);
        }
        down.arg("down");
        if purge {
            down.arg("--volumes");
        }
        let status = down.status().context("Failed to run docker compose down")?;
        if !status.success() {
            anyhow::bail!("`docker compose down` for '{project}' failed ({status})");
        }
        tally.removed(&format!("Compose stack '{project}'"));
        tally.item(&format!("Volumes of '{project}' (the database)"), purge);
        if let Some(folder) = config_files.first().and_then(|f| f.parent()) {
            if purge {
                std::fs::remove_dir_all(folder)
                    .with_context(|| format!("Failed to delete {}", folder.display()))?;
            }
            tally.item(
                &format!("Folder at {} (.env with the license key)", folder.display()),
                purge,
            );
        }
    }
    Ok(())
}

/// The Compose projects on this host started from the server's compose file, with their files.
/// None when Docker isn't here.
pub(super) fn compose_projects() -> Vec<(String, Vec<PathBuf>)> {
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
fn servers_among(projects: impl Iterator<Item = (String, String)>) -> Vec<(String, Vec<PathBuf>)> {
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

/// The systemd service, the program folder, and with `--purge` the settings, the database and the
/// scanopy user.
fn remove_linux(tally: &mut Tally, purge: bool) -> Result<()> {
    if service_manager::deregister_service(&server_service())? {
        tally.removed(&format!("Service '{SERVICE_ID}'"));
    }
    let program = Path::new(LINUX_PROGRAM_DIR);
    if program.exists() {
        std::fs::remove_dir_all(program)
            .with_context(|| format!("Failed to delete {}", program.display()))?;
        tally.removed(&format!("Program at {}", program.display()));
    }
    let settings = Path::new(LINUX_SETTINGS_DIR);
    let env_file = settings.join("server.env");
    if env_file.exists() {
        // Read before the file goes: it says which database the server used.
        let created = std::fs::read_to_string(&env_file).is_ok_and(|env| created_by_install(&env));
        if purge {
            std::fs::remove_dir_all(settings)
                .with_context(|| format!("Failed to delete {}", settings.display()))?;
        }
        tally.item(
            &format!(
                "Settings at {} (license key, database password)",
                env_file.display()
            ),
            purge,
        );
        if created {
            if purge {
                drop_linux_database()?;
            }
            tally.item(
                &format!("Database '{DATABASE}' in the local PostgreSQL"),
                purge,
            );
        } else {
            println!(
                "Database: Kept (the server used a database this install didn't create; remove it there)"
            );
        }
    }
    if purge
        && Command::new("id")
            .arg(DATABASE)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        Command::new("userdel")
            .arg(DATABASE)
            .status()
            .context("Failed to run userdel")?;
        tally.removed("User 'scanopy'");
    }
    Ok(())
}

/// Whether the env file's database is the local `scanopy` database a local install creates,
/// which `--purge` may drop. A database the user named stays theirs.
fn created_by_install(env: &str) -> bool {
    let Some(url) = env
        .lines()
        .find_map(|l| l.strip_prefix("SCANOPY_DATABASE_URL="))
        .and_then(|url| url::Url::parse(url.trim().trim_matches('"')).ok())
    else {
        return false;
    };
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    local && url.username() == DATABASE && url.path() == format!("/{DATABASE}")
}

/// Drop the database and its role as the postgres superuser, from `/` since postgres can't open
/// root's home.
fn drop_linux_database() -> Result<()> {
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

/// The Windows service, its firewall rule and program, and with `--purge` the data folder (the env
/// file, log and daemon bundle) and the database.
fn remove_windows(tally: &mut Tally, purge: bool) -> Result<()> {
    if service_manager::deregister_service(&server_service())? {
        tally.removed(&format!("Service '{SERVICE_ID}'"));
    }
    let rule = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "if (Get-NetFirewallRule -Name {SERVICE_ID} -ErrorAction SilentlyContinue) {{ Remove-NetFirewallRule -Name {SERVICE_ID}; 'removed' }}"
            ),
        ])
        .output();
    if rule.is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("removed")) {
        tally.removed(&format!("Firewall rule '{SERVICE_ID}'"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let exe = Path::new(&program_files).join("Scanopy").join(SERVICE_EXE);
        if exe.exists() {
            crate::installer::daemon::remove_file_when_released(&exe)
                .with_context(|| format!("Failed to delete {}", exe.display()))?;
            tally.removed(&format!("Program at {}", exe.display()));
        }
    }
    let Some(program_data) = std::env::var_os("ProgramData") else {
        return Ok(());
    };
    let data = Path::new(&program_data).join("Scanopy");
    let env_file = data.join("server.env");
    if !env_file.exists() {
        return Ok(());
    }
    let env = std::fs::read_to_string(&env_file).unwrap_or_default();
    if created_by_install(&env) {
        if purge {
            drop_windows_database(&env)?;
        }
        tally.item(
            &format!("Database '{DATABASE}' in the local PostgreSQL"),
            purge,
        );
    }
    if purge {
        std::fs::remove_dir_all(&data)
            .with_context(|| format!("Failed to delete {}", data.display()))?;
    }
    tally.item(
        &format!(
            "Data at {} (settings with the license key, log)",
            data.display()
        ),
        purge,
    );
    Ok(())
}

/// Drop the database as its owner, the scanopy role, with the password the env file holds. The
/// role stays: dropping it takes the PostgreSQL superuser, whose password the install never kept.
fn drop_windows_database(env: &str) -> Result<()> {
    let url = env
        .lines()
        .find_map(|l| l.strip_prefix("SCANOPY_DATABASE_URL="))
        .and_then(|u| url::Url::parse(u.trim()).ok())
        .context("The settings file has no database URL")?;
    let psql = Path::new(&std::env::var_os("ProgramFiles").unwrap_or_default())
        .join(r"PostgreSQL\17\bin\psql.exe");
    let status = Command::new(psql)
        .args([
            "-U",
            DATABASE,
            "-h",
            "localhost",
            "-d",
            "postgres",
            "-c",
            &format!("DROP DATABASE IF EXISTS {DATABASE}"),
        ])
        .env("PGPASSWORD", url.password().unwrap_or_default())
        .status()
        .context("Failed to run psql")?;
    if !status.success() {
        anyhow::bail!("Dropping the database '{DATABASE}' failed ({status})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a stack started from the server's compose file comes down: the host's other Compose
    /// projects, including one with a file of a similar name, stay up.
    #[test]
    fn only_the_servers_compose_stack_is_taken_down() {
        let projects = [
            (
                "scanopy".to_string(),
                "/root/scanopy/docker-compose.commercial.yml".to_string(),
            ),
            (
                "media".to_string(),
                "/srv/media/compose.yml,/srv/media/docker-compose.commercial.yml.bak".to_string(),
            ),
        ];
        let found = servers_among(projects.into_iter());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "scanopy");
    }

    /// `--purge` drops only the database a local install created. A database the setup named on
    /// another host, or under another name, belongs to the user.
    #[test]
    fn purge_drops_only_the_database_the_install_created() {
        let created = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@localhost:5432/scanopy\n";
        let named = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@db.internal:5432/scanopy\n";
        let other_name = "SCANOPY_DATABASE_URL=postgresql://app:abc123@localhost:5432/inventory\n";
        assert!(created_by_install(created));
        assert!(!created_by_install(named));
        assert!(!created_by_install(other_name));
    }
}

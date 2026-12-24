//! `scanopy server uninstall`: reverse whichever install this host holds (the Compose stack, the
//! systemd service, or the Windows service), and the integrated daemon with it.
//!
//! The server's data stays unless `--purge` is given: the database, the settings file that holds
//! the license key and the database password, and a Compose install's files and volumes.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use clap::Args;

use crate::installer::daemon::integrated_daemon;
use crate::installer::daemon::uninstall::{
    remove_matching, remove_shared_binary, report_disposition,
};
use crate::installer::data_folder;
use crate::installer::server::own_files::{
    ComposeServer, program_files, settings_files, windows_data_files,
};
use crate::installer::service_manager::{self, ServiceSpec};
use crate::server::launch::{SERVICE_EXE, SERVICE_ID};
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, CREATED_DATABASE, PG_HBA_MARK, POSTGRES_SETUP_FILE, SettingsFile,
    WINDOWS_POSTGRES_SERVICE, local_database_password,
};

/// The binary install's program folder and settings folder on Linux.
pub(super) const LINUX_PROGRAM_DIR: &str = "/opt/scanopy";
pub(super) const LINUX_SETTINGS_DIR: &str = "/etc/scanopy";
/// The database and role a local database install creates, on both Linux and Windows.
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
    let stacks = compose_projects()
        .into_iter()
        .map(|(project, config_files)| ComposeServer::find(project, config_files))
        .collect::<Result<Vec<_>>>()?;
    if args.purge && !args.yes {
        confirm_purge(&stacks)?;
    }

    let windows = match data_folder::data_folder() {
        Some(folder) => windows_settings(&folder)?,
        None => None,
    };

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
    remove_compose(&mut tally, args.purge, &stacks)?;
    if cfg!(windows) {
        remove_windows(&mut tally, args.purge, windows)?;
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
fn confirm_purge(stacks: &[ComposeServer]) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        anyhow::bail!(
            "--purge deletes the server's database and settings. Add --yes to run it without a terminal."
        );
    }
    println!(
        "--purge deletes the server's database, with every host, scan and user it holds, and its settings file with the license key. On Windows it also removes the PostgreSQL the install added."
    );
    for stack in stacks {
        println!(
            "For the Compose stack '{}' it deletes its volumes and these, and keeps every other file beside them:",
            stack.project
        );
        for path in &stack.own.paths {
            println!("  {}", path.display());
        }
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

/// Stop every Compose stack started from the server's compose file, and with `--purge` delete its
/// volumes and the files an install put beside it, which hold the license key.
fn remove_compose(tally: &mut Tally, purge: bool, stacks: &[ComposeServer]) -> Result<()> {
    for stack in stacks {
        let mut down = Command::new("docker");
        down.args(["compose", "-p", &stack.project]);
        for file in &stack.config_files {
            down.arg("-f").arg(file);
        }
        down.arg("down");
        if purge {
            down.arg("--volumes");
        }
        let status = down.status().context("Failed to run docker compose down")?;
        if !status.success() {
            anyhow::bail!(
                "`docker compose down` for '{}' failed ({status})",
                stack.project
            );
        }
        tally.removed(&format!("Compose stack '{}'", stack.project));
        remove_compose_files(tally, stack, purge)?;
    }
    Ok(())
}

/// With `--purge`, reports the stack's volumes gone and deletes the files an install put beside it.
/// Otherwise says how to.
fn remove_compose_files(tally: &mut Tally, stack: &ComposeServer, purge: bool) -> Result<()> {
    if !purge {
        if let Some(folder) = stack.own.folders.last() {
            save_stack(&stack.project, &stack.config_files, &folder.join(".env"))?;
        }
        // --purge finds a stack by its containers, which are gone now, so a second run can't.
        println!(
            "Its database volume and files: Kept. To delete them, with every host, scan and user:"
        );
        println!("  {}", stack.delete_command());
        return Ok(());
    }
    tally.item(
        &format!("Volumes of '{}' (the database)", stack.project),
        true,
    );
    stack.own.delete()?;
    for path in &stack.own.paths {
        tally.item(&path.display().to_string(), true);
    }
    Ok(())
}

/// Keeps a project name and compose files that aren't the default in `env_file`, so a reinstall
/// starts the same stack on the same volumes.
fn save_stack(project: &str, config_files: &[PathBuf], env_file: &Path) -> Result<()> {
    let Ok(text) = std::fs::read_to_string(env_file) else {
        return Ok(());
    };
    let file = SettingsFile::parse(&text);
    let own = super::compose_stack(project, config_files).to_settings(&file);
    if own.is_empty() {
        return Ok(());
    }
    let permissions = std::fs::metadata(env_file)?.permissions();
    super::download::replace_private(
        env_file,
        file.with(&own).text().as_bytes(),
        Some(permissions),
    )
    .with_context(|| format!("Failed to write {}", env_file.display()))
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
    remove_program(tally, Path::new(LINUX_PROGRAM_DIR))?;
    let settings = Path::new(LINUX_SETTINGS_DIR);
    let env_file = settings.join("server.env");
    if env_file.exists() {
        // Before the settings: a database that stays, because PostgreSQL is stopped, still needs them.
        let env = std::fs::read_to_string(&env_file)
            .with_context(|| format!("Failed to read {}", env_file.display()))?;
        if created_by_install(&env) {
            if purge {
                drop_linux_database().context(
                    "The settings were kept. Check that PostgreSQL runs, then run this again",
                )?;
            }
            tally.item(
                &format!("Database '{DATABASE}' in the local PostgreSQL"),
                purge,
            );
        } else {
            print_kept_database(
                &env,
                "cd / && sudo -u postgres dropdb scanopy && sudo -u postgres dropuser scanopy",
            );
        }
        remove_settings(tally, settings, purge)?;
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

/// The program in every uninstall. The settings of a server someone else set up in the same folder
/// stay, with `--purge` too: the Proxmox helper script's hold its database's only password.
fn remove_program(tally: &mut Tally, folder: &Path) -> Result<()> {
    let own = program_files(folder)?;
    if !own.paths.is_empty() {
        own.delete()?;
        tally.removed(&format!("Program at {}", folder.display()));
    }
    let others = folder.join(".env");
    if others.exists() {
        tally.found = true;
        println!(
            "Settings at {}: Kept (this uninstall deletes only what `scanopy server install` made)",
            others.display()
        );
    }
    Ok(())
}

/// The binary install's settings, with `--purge`.
fn remove_settings(tally: &mut Tally, folder: &Path, purge: bool) -> Result<()> {
    if purge {
        settings_files(folder)?.delete()?;
    }
    tally.item(
        &format!(
            "Settings at {} (license key, database password)",
            folder.join("server.env").display()
        ),
        purge,
    );
    Ok(())
}

/// Whether the install created the env file's database, which `--purge` may drop. The file says so. A
/// database the user named stays theirs, even one called scanopy on this host.
fn created_by_install(env: &str) -> bool {
    let file = SettingsFile::parse(env);
    file.note(CREATED_DATABASE).is_some()
        && file
            .get(&crate::server::config::env_var("database_url"))
            .is_some_and(|url| local_database_password(url).is_some())
}

/// Says the database stays, and how to delete one that looks like an earlier release's install made
/// it.
fn print_kept_database(env: &str, delete: &str) {
    let local = SettingsFile::parse(env)
        .get(&crate::server::config::env_var("database_url"))
        .is_some_and(|url| local_database_password(url).is_some());
    if local {
        println!(
            "Database '{DATABASE}' in the local PostgreSQL: Kept. The settings don't say that the install created it. If nothing else uses it, delete it with:\n  {delete}"
        );
    } else {
        println!(
            "Database: Kept (the server used a database this install didn't create; remove it there)"
        );
    }
}

fn drop_linux_database() -> Result<()> {
    let hba = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-XAtc", "SHOW hba_file"])
        .current_dir("/")
        .output()
        .context("Failed to run psql")?;
    let hba = PathBuf::from(String::from_utf8_lossy(&hba.stdout).trim());
    if let Ok(text) = std::fs::read_to_string(&hba)
        && text.lines().any(|line| line.ends_with(PG_HBA_MARK))
    {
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

/// The data folder and the settings file in it, read once only administrators can change them. `None`
/// without a settings file.
fn windows_settings(data: &Path) -> Result<Option<(PathBuf, String)>> {
    data_folder::limit_for_uninstall(data)?;
    let env_file = data.join("server.env");
    if !env_file.exists() {
        return Ok(None);
    }
    let env = std::fs::read_to_string(&env_file)
        .with_context(|| format!("Failed to read {}", env_file.display()))?;
    Ok(Some((data.to_path_buf(), env)))
}

/// The Windows service, its firewall rule and program, and with `--purge` the data folder (the env
/// file, log and daemon bundle) and the database.
fn remove_windows(
    tally: &mut Tally,
    purge: bool,
    settings: Option<(PathBuf, String)>,
) -> Result<()> {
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
        // Upgrades leave the program they replaced beside the new one.
        for retired in crate::installer::daemon::remove_retired_binaries(&exe) {
            println!(
                "Old program at {}: still in use. Delete it once that process exits.",
                retired.display()
            );
        }
    }
    let Some((data, env)) = settings else {
        return Ok(());
    };
    if created_by_install(&env) {
        // The install adds PostgreSQL only where none is installed, so a database it created means it
        // put PostgreSQL here. Purge removes it unless it has gained other databases.
        let postgres = windows_postgres_dir();
        // An install that stopped before the database was there left nothing to ask PostgreSQL for.
        let has_database = postgres.exists() && !data.join(POSTGRES_SETUP_FILE).exists();
        let others = if purge && has_database {
            other_windows_databases(&env)?
        } else {
            Vec::new()
        };
        if has_database {
            if purge {
                drop_windows_database(&env)?;
            }
            tally.item(
                &format!("Database '{DATABASE}' in the local PostgreSQL"),
                purge,
            );
        }
        if postgres.exists() {
            let label = format!("PostgreSQL 17 at {}", postgres.display());
            if !purge {
                tally.item(&label, false);
            } else if others.is_empty() {
                remove_windows_postgres(&postgres)?;
                tally.item(&label, true);
            } else {
                tally.found = true;
                println!(
                    "{label}: Kept (it holds other databases: {})",
                    others.join(", ")
                );
            }
        }
    } else {
        print_kept_database(
            &env,
            "Windows Settings > Apps, by uninstalling PostgreSQL 17",
        );
    }
    remove_windows_data(tally, &data, purge)
}

/// The settings, log and daemon files in the data folder, with `--purge`.
fn remove_windows_data(tally: &mut Tally, data: &Path, purge: bool) -> Result<()> {
    if purge {
        windows_data_files(data)?.delete()?;
    }
    tally.item(
        &format!(
            "Server data at {} (settings with the license key, log)",
            data.display()
        ),
        purge,
    );
    Ok(())
}

/// Drop the database as its owner, the scanopy role, with the password the env file holds. The
/// role stays: dropping it takes the PostgreSQL superuser, whose password the install never kept.
fn drop_windows_database(env: &str) -> Result<()> {
    let status = windows_psql(env, &format!("DROP DATABASE IF EXISTS {DATABASE}"))?
        .status()
        .context("Failed to run psql")?;
    if !status.success() {
        anyhow::bail!("Dropping the database '{DATABASE}' failed ({status})");
    }
    Ok(())
}

/// The databases in the local PostgreSQL besides scanopy and PostgreSQL's own.
fn other_windows_databases(env: &str) -> Result<Vec<String>> {
    let out = windows_psql(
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
fn windows_psql(env: &str, sql: &str) -> Result<Command> {
    let url = env
        .lines()
        .find_map(|l| l.strip_prefix("SCANOPY_DATABASE_URL="))
        .and_then(|u| url::Url::parse(u.trim()).ok())
        .context("The settings file has no database URL")?;
    let mut psql = Command::new(windows_postgres_dir().join(r"bin\psql.exe"));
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
    .env("PGPASSWORD", url.password().unwrap_or_default());
    Ok(psql)
}

/// Where the install's EnterpriseDB PostgreSQL 17 lives.
fn windows_postgres_dir() -> PathBuf {
    Path::new(&std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"PostgreSQL\17")
}

/// Whether Windows has a service called `name`.
pub(super) fn windows_service_exists(name: &str) -> bool {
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
fn remove_windows_postgres(dir: &Path) -> Result<()> {
    // Its output says the data folder stays, which the deletion below makes untrue, so it shows
    // only when it fails.
    let out = Command::new(dir.join("uninstall-postgresql.exe"))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an administrator, as a CI runner is.
    #[cfg(windows)]
    #[test]
    fn settings_another_account_can_change_stop_the_uninstall() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Scanopy");
        assert!(windows_settings(&data).unwrap().is_none());
        assert!(!data.exists());

        std::fs::create_dir(&data).unwrap();
        let file = data.join("server.env");
        std::fs::write(&file, "A=b").unwrap();
        assert_eq!(windows_settings(&data).unwrap().unwrap().1, "A=b");

        let given = Command::new("icacls")
            .arg(&file)
            .args(["/grant", "*S-1-1-0:F"])
            .output()
            .unwrap();
        assert!(given.status.success());
        assert!(windows_settings(&data).is_err());
    }

    /// Without its settings, a purge would keep the database and still delete the folder.
    #[test]
    fn unreadable_settings_stop_the_uninstall() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Scanopy");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("server.env"), [0xff, 0xfe]).unwrap();
        assert!(windows_settings(&data).is_err());
    }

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

    /// Uninstalls with and without `--purge` from a folder that holds `ours` and `theirs`. The files
    /// the install didn't make stay both times, and so does their folder.
    fn keeps_theirs(
        ours: &[&str],
        theirs: &[&str],
        in_every_uninstall: bool,
        uninstall: impl Fn(&Path, bool),
    ) {
        for purge in [false, true] {
            for theirs in [theirs, &[]] {
                let dir = tempfile::tempdir().unwrap();
                let folder = dir.path().join("its folder");
                for name in ours.iter().chain(theirs) {
                    let file = folder.join(name);
                    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                    std::fs::write(file, name).unwrap();
                }
                uninstall(&folder, purge);
                for name in theirs {
                    assert!(folder.join(name).exists(), "{name} is gone, purge: {purge}");
                }
                let gone = purge || in_every_uninstall;
                for name in ours {
                    assert_eq!(folder.join(name).exists(), !gone, "{name}, purge: {purge}");
                }
                assert_eq!(folder.exists(), !gone || !theirs.is_empty());
            }
        }
    }

    const DAEMON_FILE: &str = "daemon-bundle/scanopy-daemon-linux-amd64";
    const COMPOSE_FILES: [&str; 7] = [
        COMPOSE_FILE,
        ".env",
        ".env.20261223-101500",
        ".env.scanopy-new.a1B2c3",
        "settings.json",
        "license.key",
        DAEMON_FILE,
    ];
    const NOT_COMPOSES: [&str; 6] = [
        "notes.txt",
        ".env.backup",
        ".env.sample",
        "override.yml",
        "data/photo.jpg",
        "other/file",
    ];

    fn compose_server_in(folder: &Path) -> ComposeServer {
        // Docker makes this one for the server, and leaves it empty.
        std::fs::create_dir_all(folder.join("data")).unwrap();
        ComposeServer::find("scanopy".to_string(), vec![folder.join(COMPOSE_FILE)]).unwrap()
    }

    /// The compose file, settings and download of a Compose server, whose folder the user picks.
    #[test]
    fn a_compose_servers_folder_keeps_the_users_files() {
        keeps_theirs(&COMPOSE_FILES, &NOT_COMPOSES, false, |folder, purge| {
            let stack = compose_server_in(folder);
            remove_compose_files(&mut Tally::default(), &stack, purge).unwrap();
        });
    }

    /// The command a plain uninstall prints deletes the same files as a purge.
    #[cfg(unix)]
    #[test]
    fn the_printed_command_keeps_the_users_files() {
        keeps_theirs(&COMPOSE_FILES, &NOT_COMPOSES, true, |folder, _| {
            let command = compose_server_in(folder).delete_command();
            let (_, files) = command.split_once(" && ").unwrap();
            // Without sudo and GNU's rmdir flag, which macOS lacks.
            let script = files
                .replace("sudo ", "")
                .replace("&& rmdir --ignore-fail-on-non-empty", "; rmdir 2>/dev/null");
            Command::new("bash").args(["-c", &script]).status().unwrap();
        });
    }

    /// `/opt/scanopy` can hold a Compose server, or the settings of the Proxmox helper script's.
    #[test]
    fn the_program_folder_keeps_another_servers_files() {
        let remove = |folder: &Path, _| remove_program(&mut Tally::default(), folder).unwrap();
        let program = ["scanopy-server", "scanopy-server.170.old"];
        keeps_theirs(&program, &[COMPOSE_FILE, ".env", DAEMON_FILE], true, remove);
        keeps_theirs(&["scanopy-server", DAEMON_FILE], &[".env"], true, remove);
    }

    /// `/etc/scanopy` also holds a daemon's config and the files credentials are read from.
    #[test]
    fn the_settings_folder_keeps_a_daemons_config_and_credentials() {
        keeps_theirs(
            &["server.env", "server.env.20261223-101500"],
            &["daemon/config.json", "snmpv3-priv", "server.env.backup"],
            false,
            |folder, purge| remove_settings(&mut Tally::default(), folder, purge).unwrap(),
        );
    }

    /// So does `%ProgramData%\Scanopy`, with the daemon's log.
    #[test]
    fn the_windows_data_folder_keeps_a_daemons_files_and_credentials() {
        keeps_theirs(
            &["server.env", "server.env.new", "server.log", DAEMON_FILE],
            &["daemon/config.json", "scanopy-daemon.log", "snmpv3-priv"],
            false,
            |folder, purge| remove_windows_data(&mut Tally::default(), folder, purge).unwrap(),
        );
    }

    /// `--purge` drops only the database the install says it created. A database the user named is
    /// theirs, even one that looks the same.
    #[test]
    fn purge_drops_only_the_database_the_install_created() {
        let own = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@localhost:5432/scanopy\n";
        let moved = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@db.internal:5432/scanopy\n";
        assert!(created_by_install(&format!("{own}{CREATED_DATABASE}\n")));
        assert!(!created_by_install(own));
        // Edited to another database since.
        assert!(!created_by_install(&format!("{moved}{CREATED_DATABASE}\n")));
    }
}

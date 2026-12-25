//! The server binary's command line: its settings ([`ServerCli`]), how it was launched, and the
//! `install` command that registers it as a Windows service. The Windows install command the
//! setup flow builds (`license::install_artifacts`) runs `install`, and the service runs the
//! binary with `--service --env-file`, so both lines parse through [`ServerLaunch`].

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

use crate::server::config::ServerCli;

/// The Windows service id the `install` command registers.
pub const SERVICE_ID: &str = "scanopy-server";
/// The installed executable's file name, in `%ProgramFiles%\Scanopy`.
pub const SERVICE_EXE: &str = "scanopy-server.exe";
/// The log file a service writes, in its env file's folder. Its stdout goes nowhere.
pub const SERVICE_LOG_FILE: &str = "server.log";

#[derive(Parser)]
#[command(name = "scanopy-server", about = "Scanopy server")]
pub struct ServerLaunch {
    #[command(subcommand)]
    pub command: Option<ServerCommand>,

    /// The Service Control Manager launched the binary. Set by the service `install` registers.
    #[arg(long, hide = true)]
    pub service: bool,

    /// Read settings from this env file and run from its folder. Set by the service `install`
    /// registers, which starts in the Windows system folder.
    #[arg(long, hide = true)]
    pub env_file: Option<PathBuf>,

    #[command(flatten)]
    pub settings: ServerCli,
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Install the server as a Windows service that starts at boot. Run it as Administrator.
    Install(InstallArgs),
}

#[derive(Args)]
pub struct InstallArgs {
    /// The env file holding the server's settings. The service reads it and runs from its folder,
    /// where it also writes server.log and reads the daemon-bundle folder.
    #[arg(long)]
    pub env_file: PathBuf,

    /// A service that has to be running before the server starts, such as the local PostgreSQL.
    #[arg(long)]
    pub depends_on: Option<String>,
}

/// The command line the service runs: the installed binary, launched by the SCM, reading
/// `env_file`.
pub fn service_command_line(bin: &Path, env_file: &Path) -> String {
    format!(
        "\"{}\" --service --env-file \"{}\"",
        bin.display(),
        env_file.display()
    )
}

/// Moves into `env_file`'s folder and loads its settings into the environment, where
/// `ServerConfig::load` reads them. A relative `daemon-bundle` then resolves in that folder, as it
/// does in `/opt/scanopy` under systemd.
pub fn enter_env_file(env_file: &Path) -> anyhow::Result<()> {
    if let Some(dir) = env_file.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::env::set_current_dir(dir)
            .map_err(|e| anyhow::anyhow!("Can't run from {}: {e}", dir.display()))?;
    }
    let file_name = env_file.file_name().unwrap_or(env_file.as_os_str());
    dotenvy::from_filename(file_name)
        .map_err(|e| anyhow::anyhow!("Can't read {}: {e}", env_file.display()))?;
    Ok(())
}

/// Copies the running binary to `%ProgramFiles%\Scanopy` and registers it as the
/// [`SERVICE_ID`] service, then starts it.
#[cfg(windows)]
pub fn run_install(args: &InstallArgs) -> anyhow::Result<()> {
    use crate::installer::service_manager::windows_scm::{
        WindowsService, is_elevated, program_files_dir, register_service,
    };

    if !is_elevated() {
        anyhow::bail!(
            "Installing a service needs Administrator rights. Open PowerShell with \"Run as administrator\" and run this again."
        );
    }
    let env_file = std::path::absolute(&args.env_file)?;
    if !env_file.is_file() {
        anyhow::bail!("{} doesn't exist", env_file.display());
    }
    let bin = program_files_dir().join(SERVICE_EXE);
    crate::installer::daemon::place_binary(&bin)?;
    register_service(&WindowsService {
        id: SERVICE_ID,
        display_name: "Scanopy Server",
        command_line: service_command_line(&bin, &env_file),
        depends_on: args.depends_on.as_deref(),
    })?;
    println!("Installed the {SERVICE_ID} service. It starts at boot.");
    Ok(())
}

#[cfg(not(windows))]
pub fn run_install(_args: &InstallArgs) -> anyhow::Result<()> {
    anyhow::bail!(
        "`install` registers a Windows service. On Linux, run the server under systemd: https://scanopy.net/docs/self-hosted-server/installation/?server-method=binary"
    )
}

/// Appends an error that stopped the server before its logging started to `log_file`. A service's
/// stdout goes nowhere, so without this a bad setting leaves the service stopped with no reason
/// anywhere. Best effort: the error is returned either way.
pub fn record_startup_error(log_file: Option<&Path>, err: &anyhow::Error) {
    use std::io::Write;
    let Some(path) = log_file else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            file,
            "{} ERROR The server stopped before it started: {err:#}",
            crate::server::shared::clock::now().to_rfc3339()
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Splits a command line the way a Windows program's runtime does for paths like these:
    /// whitespace separates arguments, and double quotes group them without being kept.
    pub(crate) fn split_windows_command_line(line: &str) -> Vec<String> {
        let mut args = Vec::new();
        let mut current = String::new();
        let mut quoted = false;
        let mut started = false;
        for c in line.chars() {
            match c {
                '"' => {
                    quoted = !quoted;
                    started = true;
                }
                c if c.is_whitespace() && !quoted => {
                    if started {
                        args.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                c => {
                    current.push(c);
                    started = true;
                }
            }
        }
        if started {
            args.push(current);
        }
        args
    }

    /// The service's own command line parses back into a launch that reads the env file.
    #[test]
    fn the_service_command_line_parses_back() {
        let bin = Path::new(r"C:\Program Files\Scanopy\scanopy-server.exe");
        let env_file = Path::new(r"C:\ProgramData\Scanopy\server.env");
        let args = split_windows_command_line(&service_command_line(bin, env_file));
        assert_eq!(args[0], bin.to_str().unwrap());
        let launch = ServerLaunch::try_parse_from(args).unwrap();
        assert!(launch.service);
        assert_eq!(launch.env_file.as_deref(), Some(env_file));
        assert!(launch.command.is_none());
    }

    /// A server started from an env file in another folder reads its settings and runs from there.
    #[test]
    fn entering_an_env_file_loads_it_and_moves_to_its_folder() {
        figment::Jail::expect_with(|jail| {
            let dir = jail.directory().join("data");
            std::fs::create_dir_all(&dir).unwrap();
            let env_file = dir.join("server.env");
            std::fs::write(&env_file, "SCANOPY_PUBLIC_URL=http://scanopy.example.com\n").unwrap();
            enter_env_file(&env_file).unwrap();
            assert_eq!(
                std::env::current_dir().unwrap().canonicalize().unwrap(),
                dir.canonicalize().unwrap()
            );
            #[allow(clippy::disallowed_methods, reason = "Checks what the env file set")]
            let public_url = std::env::var("SCANOPY_PUBLIC_URL");
            assert_eq!(public_url.as_deref(), Ok("http://scanopy.example.com"));
            // SAFETY: the Jail holds the env lock for this test's duration.
            #[expect(
                unsafe_code,
                reason = "The Jail restores only the variables it set, and `dotenvy` set this one"
            )]
            unsafe {
                std::env::remove_var("SCANOPY_PUBLIC_URL")
            };
            Ok(())
        });
    }
}

//! Assembles the install, download and upgrade commands from the setup and the platform scripts.

use super::*;

/// Builds both install commands from `settings`. Call [`ServerInstallSettings::validate`] first.
pub fn build_server_install_artifacts(
    settings: &ServerInstallSettings,
    source: DownloadSource,
) -> ServerInstallArtifacts {
    render_server_install(settings, source, None, &ServerInstallValues::placeholders())
}

/// [`build_server_install_artifacts`], with an online server told to check in at
/// `license_server_url` in place of Scanopy Cloud. A Cloud other than production (a dev or staging
/// server) passes its own `SCANOPY_LICENSE_SERVER_URL`, so the keys it issues check in with it. An
/// air-gapped server never checks in, so its command leaves the URL out.
pub fn build_server_install_artifacts_with_license_server(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
) -> ServerInstallArtifacts {
    let scripts = render_server_install(
        settings,
        source,
        license_server_url,
        &ServerInstallValues::placeholders(),
    );
    // An air-gapped server can't fetch its setup, so the download step carries it to the folder
    // the server installs from.
    let command = |docker: bool| {
        if settings.air_gapped {
            air_gapped_cli_commands(settings, source, license_server_url, docker)
        } else {
            ServerInstallCommand::new(
                settings,
                InstallMethod::from_docker(docker),
                None,
                cli_install_command(settings, source, license_server_url, docker),
            )
        }
    };
    ServerInstallArtifacts {
        compose: scripts.compose.map(|_| command(true)),
        binary: command(false),
    }
}

/// The commands that move a server installed with `settings` to the latest release, by method.
/// Online, the server's host fetches the CLI and runs `scanopy server upgrade`, which finds how the
/// server was installed. Air-gapped, the same download as the install fills a `scanopy` folder with
/// the release, and `scanopy server upgrade` runs inside it once it is copied over. The server
/// already runs, so the server's host needs nothing installed first.
pub fn build_server_upgrade_artifacts(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
) -> ServerInstallArtifacts {
    let gateway = if source == DownloadSource::Github {
        " --no-download-gateway"
    } else {
        ""
    };
    let upgrade = match (settings.air_gapped, settings.os) {
        (true, ServerOs::Linux) => "sudo ./scanopy server upgrade".to_string(),
        (true, ServerOs::Windows) => format!(".\\{} server upgrade", windows::CLI_EXE),
        (false, ServerOs::Linux) => format!(
            "{} && {UNIX_CLI} server upgrade{gateway}",
            source.unix_cli_bootstrap()
        ),
        (false, ServerOs::Windows) => format!(
            "{}; {WINDOWS_CLI} server upgrade{gateway}",
            source.windows_cli_bootstrap()
        ),
    };
    // The server is installed, so it needs nothing new.
    let to_upgrade = |command: ServerInstallCommand| ServerInstallCommand {
        install: upgrade.clone(),
        install_requires: Vec::new(),
        ..command
    };
    let install =
        build_server_install_artifacts_with_license_server(settings, source, license_server_url);
    ServerInstallArtifacts {
        compose: install.compose.map(to_upgrade),
        binary: to_upgrade(install.binary),
    }
}

/// The `scanopy server install` flags for `settings`. The passwords the settings need are
/// placeholders, like the key.
fn install_args(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    docker: bool,
) -> crate::installer::server::ServerInstallArgs {
    let smtp_password = settings.smtp_relay.is_some() && settings.smtp_username.is_some();
    crate::installer::server::ServerInstallArgs {
        license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
        license_key_file: None,
        non_production: settings.non_production,
        docker,
        smtp_password: smtp_password.then(|| SMTP_PASSWORD_PLACEHOLDER.to_string()),
        database_password: settings
            .external_database
            .is_some()
            .then(|| DATABASE_PASSWORD_PLACEHOLDER.to_string()),
        license_server_url: license_server_url.map(str::to_string),
        // An air-gapped install downloads nothing and reports nothing.
        no_download_gateway: !settings.air_gapped && source == DownloadSource::Github,
        // Install reports paused: no flag until the Terms of Service update that allows install
        // reports. Then restore `!settings.air_gapped && settings.disable_install_reports`.
        disable_install_reports: false,
        release_dir: None,
    }
}

pub(crate) fn quote_bash(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

pub(crate) fn quote_powershell(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// `scanopy server install` for an online setup: the CLI's bootstrap, then the install, which
/// fetches the saved settings and renders the script on the server's host.
fn cli_install_command(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    docker: bool,
) -> String {
    let args = install_args(settings, source, license_server_url, docker);
    match settings.os {
        ServerOs::Linux => format!(
            "{} && {UNIX_CLI} server install {}",
            source.unix_cli_bootstrap(),
            args.render_flags(quote_bash)
        ),
        ServerOs::Windows => format!(
            "{}; {WINDOWS_CLI} server install {}",
            source.windows_cli_bootstrap(),
            args.render_flags(quote_powershell)
        ),
    }
}

/// An air-gapped install's two commands. On a machine with internet access, `scanopy server
/// download` fetches the setup from `license_server_url` (Scanopy Cloud when `None`) with the
/// air-gapped key, and the files, into a `scanopy` folder. On the server, the CLI the folder holds
/// installs from it, and the server itself never connects out.
fn air_gapped_cli_commands(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    docker: bool,
) -> ServerInstallCommand {
    use crate::installer::server::download::ServerDownloadArgs;
    let download = ServerDownloadArgs {
        license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
        license_key_file: None,
        non_production: settings.non_production,
        docker,
        license_server_url: license_server_url.map(str::to_string),
        no_download_gateway: source == DownloadSource::Github,
        // Install reports paused: no flag until the Terms of Service update that allows install
        // reports. Then restore `settings.disable_install_reports`.
        disable_install_reports: false,
    };
    use crate::installer::server::download::DOWNLOAD_DIR;
    // The CLI in the copied folder reads the key, the setup and the Compose images from it, so the
    // install carries only the passwords that never reach Scanopy Cloud.
    let install = crate::installer::server::ServerInstallArgs {
        license_key: None,
        non_production: false,
        docker: false,
        ..install_args(settings, source, None, docker)
    };
    let flags = |quote: fn(&str) -> String| {
        let flags = install.render_flags(quote);
        if flags.is_empty() {
            flags
        } else {
            format!(" {flags}")
        }
    };
    let (prepare, install, remove_download) = match settings.os {
        ServerOs::Linux => (
            format!(
                "{} && scanopy server download {}",
                source.unix_cli_bootstrap(),
                download.render_flags(quote_bash)
            ),
            format!("sudo ./scanopy server install{}", flags(quote_bash)),
            format!("rm -rf {DOWNLOAD_DIR}"),
        ),
        ServerOs::Windows => (
            format!(
                "{}; {WINDOWS_CLI} server download {}",
                source.windows_cli_bootstrap(),
                download.render_flags(quote_powershell)
            ),
            format!(
                ".\\{} server install{}",
                windows::CLI_EXE,
                flags(quote_powershell)
            ),
            format!("Remove-Item -Recurse -Force {DOWNLOAD_DIR}"),
        ),
    };
    ServerInstallCommand {
        remove_download: Some(remove_download),
        ..ServerInstallCommand::new(
            settings,
            InstallMethod::from_docker(docker),
            Some(prepare),
            install,
        )
    }
}

/// The values a server install command carries that the setup settings don't: the license key,
/// the passwords that never reach Scanopy Cloud, and the instance id the setup minted. The
/// command shown in the browser holds placeholders; `scanopy server install` renders the real
/// values on the server's host.
#[derive(Debug, Clone)]
pub struct ServerInstallValues {
    pub license_key: String,
    pub smtp_password: Option<String>,
    pub database_password: Option<String>,
    pub instance_id: Option<uuid::Uuid>,
    /// The `scanopy` CLI the script runs for the integrated daemon. sudo searches its own path, not
    /// the user's, so an install names the running CLI by its full path.
    pub cli: String,
    /// The folder an installed Compose server runs from, which a repeat install writes to. None
    /// installs into a new `scanopy` folder, or into the copied folder of an air-gapped server.
    pub compose_folder: Option<String>,
    /// The ids this host's server was installed with before `instance_id`. The settings file keeps
    /// them, because Scanopy Cloud lists a server reinstalled on its own data by its first id.
    pub previous_instance_ids: Vec<uuid::Uuid>,
}

/// The settings file's line of `previous_instance_ids`, which only `scanopy server install` reads. Two
/// `#`, since a script's `# ` lines announce its steps.
pub(crate) const PREVIOUS_INSTANCE_IDS: &str = "## Earlier instance ids: ";

impl ServerInstallValues {
    pub fn placeholders() -> Self {
        Self {
            license_key: LICENSE_KEY_PLACEHOLDER.to_string(),
            smtp_password: None,
            database_password: None,
            instance_id: None,
            cli: "scanopy".to_string(),
            compose_folder: None,
            previous_instance_ids: Vec::new(),
        }
    }

    /// `cli` with these values in place of the placeholders.
    fn apply(&self, cli: ServerCli) -> ServerCli {
        let encode = |p: &str| urlencoding::encode(p).into_owned();
        ServerCli {
            license_key: Some(self.license_key.clone()),
            smtp_password: cli
                .smtp_password
                .map(|placeholder| self.smtp_password.clone().unwrap_or(placeholder)),
            database_url: match (cli.database_url, &self.database_password) {
                (Some(url), Some(password)) => {
                    Some(url.replace(DATABASE_PASSWORD_PLACEHOLDER, &encode(password)))
                }
                (url, _) => url,
            },
            instance_id: self.instance_id,
            ..cli
        }
    }

    /// The settings file for `cli`: [`env_file`] with these values.
    fn env_file(&self, cli: ServerCli) -> String {
        let env = env_file(&self.apply(cli));
        if self.previous_instance_ids.is_empty() {
            return env;
        }
        let ids: Vec<_> = self
            .previous_instance_ids
            .iter()
            .map(|id| id.to_string())
            .collect();
        format!("{env}\n{PREVIOUS_INSTANCE_IDS}{}", ids.join(" "))
    }
}

/// [`build_server_install_artifacts_with_license_server`], rendering `values`.
pub fn render_server_install(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    values: &ServerInstallValues,
) -> ServerInstallArtifacts {
    // An air-gapped server never checks in, so its command leaves the address out.
    let license_server_url = license_server_url
        .filter(|_| !settings.air_gapped)
        .map(str::to_string);
    let local_database_url = match settings.os {
        ServerOs::Linux => NATIVE_DATABASE_URL,
        ServerOs::Windows => windows::WINDOWS_DATABASE_URL,
    };
    let binary_env = values.env_file(ServerCli {
        license_server_url: license_server_url.clone(),
        database_url: Some(
            settings
                .external_database
                .as_ref()
                .map_or_else(|| local_database_url.to_string(), ExternalDatabase::url),
        ),
        integrated_daemon_url: settings
            .integrated_daemon
            .then(|| NATIVE_DAEMON_URL.to_string()),
        ..ServerCli::from(settings)
    });
    let daemon = settings.integrated_daemon;
    let local_db = settings.external_database.is_none();
    if settings.os == ServerOs::Windows {
        let binary = if settings.air_gapped {
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                Some(windows::windows_prepare(source, daemon, local_db)),
                windows::windows_offline_install(&binary_env, daemon, local_db),
            )
        } else {
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                None,
                windows::windows_install(&binary_env, source, daemon, local_db),
            )
        };
        return ServerInstallArtifacts {
            compose: None,
            binary: binary.in_powershell(),
        };
    }
    let compose_env = values.env_file(ServerCli {
        license_server_url,
        ..ServerCli::from(settings)
    });
    let folder = values.compose_folder.as_deref().map(quote_bash);
    let new_folder = "scanopy";
    let (compose, binary) = if settings.air_gapped {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                Some(compose_prepare(source, new_folder)),
                compose_offline_install(&compose_env, folder.as_deref(), daemon, local_db),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                Some(BINARY_PREPARE.to_string()),
                binary_offline_install(&binary_env, daemon, local_db),
            ),
        )
    } else {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                None,
                compose_install(
                    &compose_env,
                    source,
                    folder.as_deref().unwrap_or(new_folder),
                    daemon,
                    local_db,
                ),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                None,
                binary_install(&binary_env, source, &values.cli, daemon, local_db),
            ),
        )
    };
    ServerInstallArtifacts {
        compose: Some(compose.in_bash()),
        binary: binary.in_bash(),
    }
}

/// Ends the heredoc each command's script is passed in. No line of a script reads like it.
pub(super) const SCRIPT_END: &str = "SCANOPY_SCRIPT";

impl ServerInstallCommand {
    /// Each step, run by bash whatever shell it is pasted into. zsh, the macOS default and some
    /// admins' login shell, runs a pasted `#` comment line as a command named `#`. The script is
    /// written to a temporary file with a plain heredoc and bash runs the file, so a step that
    /// prompts (sudo, apt, the daemon installer) reads the terminal. A heredoc inside `$(...)`
    /// would do the same in one line, but bash 3.2, the one macOS ships, misparses an apostrophe
    /// or parenthesis inside it.
    fn in_bash(self) -> Self {
        let run = |script: &str| in_bash(&announce_steps_bash(script));
        Self {
            prepare: self.prepare.as_deref().map(run),
            install: run(&self.install),
            ..self
        }
    }

    /// Each step as one PowerShell script block. See [`in_powershell`].
    fn in_powershell(self) -> Self {
        let run = |script: &str| in_powershell(&announce_steps_powershell(script));
        Self {
            prepare: self.prepare.as_deref().map(run),
            install: run(&self.install),
            ..self
        }
    }
}

/// What starts the line a script prints as each step starts.
pub(crate) const STEP_PREFIX: &str = "==> ";

/// [`announce_steps`] for a bash script.
pub(super) fn announce_steps_bash(script: &str) -> String {
    announce_steps(script, |step| {
        format!("echo '{STEP_PREFIX}{}'", step.replace('\'', r"'\''"))
    })
}

/// [`announce_steps`] for a PowerShell script.
pub(super) fn announce_steps_powershell(script: &str) -> String {
    announce_steps(script, |step| {
        format!("Write-Host '{STEP_PREFIX}{}'", step.replace('\'', "''"))
    })
}

/// Prints each step as it starts. Every step opens with a `# ` comment at the start of a line, so
/// each run of those lines becomes one line that prints them, joined, through `print`. A step can
/// run for minutes with no output of its own, such as a large download or an installer.
/// No heredoc or here-string body in these scripts has a line starting with `# `.
fn announce_steps(script: &str, print: impl Fn(&str) -> String) -> String {
    let mut lines = Vec::new();
    let mut step: Vec<&str> = Vec::new();
    for line in script.lines() {
        if let Some(text) = line.strip_prefix("# ") {
            step.push(text);
            continue;
        }
        if !step.is_empty() {
            lines.push(print(&step.join(" ")));
            step.clear();
        }
        lines.push(line.to_string());
    }
    if !step.is_empty() {
        lines.push(print(&step.join(" ")));
    }
    lines.join("\n")
}

/// Ends with the script's own exit status, so whatever runs it sees a step that failed. `(exit N)` sets
/// the status in a subshell, so a terminal the command is pasted into stays open.
pub(crate) fn in_bash(script: &str) -> String {
    format!(
        "SCANOPY_SCRIPT_FILE=\"$(mktemp)\" && cat > \"$SCANOPY_SCRIPT_FILE\" <<'{SCRIPT_END}'\n# Stop at the first command that fails\nset -e\n{script}\n{SCRIPT_END}\nbash \"$SCANOPY_SCRIPT_FILE\"; SCANOPY_STATUS=$?; rm -f \"$SCANOPY_SCRIPT_FILE\"; (exit $SCANOPY_STATUS)"
    )
}

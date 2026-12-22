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
    /// The password of a database this install creates.
    pub local_database_password: String,
    /// What an earlier install on this host left.
    pub earlier: Option<EarlierInstall>,
}

/// What an earlier install left on a host.
#[derive(Debug, Clone, Default)]
pub struct EarlierInstall {
    /// Whether the server is still installed. After an uninstall, the new setup writes its own
    /// settings file.
    pub installed: bool,
    pub settings: SettingsFile,
    /// The ids the server was installed with, the latest first. The settings file keeps them,
    /// because Scanopy Cloud lists a server reinstalled on its own data by its first id.
    pub instance_ids: Vec<uuid::Uuid>,
    pub stack: Option<ComposeStack>,
    /// The settings the compose files read from a file, such as a Docker secret. The server refuses to
    /// start when it is given one both ways.
    pub read_from_files: Vec<String>,
    /// Ends the name of the copy the install saves of a settings file it replaces.
    pub backup_suffix: String,
}

/// A Compose server's folder, project name and compose files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeStack {
    pub folder: String,
    pub project: String,
    /// The server's compose file and any override files, absolute or from `folder`.
    pub files: Vec<String>,
}

const COMPOSE_PROJECT_VAR: &str = "COMPOSE_PROJECT_NAME";
const COMPOSE_FILE_VAR: &str = "COMPOSE_FILE";
const COMPOSE_PROFILES_VAR: &str = "COMPOSE_PROFILES";

impl ComposeStack {
    /// The stack started from `folder`, whose settings file is `settings`.
    pub fn from_settings(folder: String, settings: &SettingsFile) -> Self {
        Self {
            folder,
            project: settings
                .get(COMPOSE_PROJECT_VAR)
                .filter(|name| !name.is_empty())
                .unwrap_or(COMPOSE_PROJECT)
                .to_string(),
            files: settings
                .get(COMPOSE_FILE_VAR)
                .filter(|files| !files.is_empty())
                .map_or_else(
                    || vec![COMPOSE_FILE.to_string()],
                    |files| files.split(':').map(str::to_string).collect(),
                ),
        }
    }

    /// The settings that name the project and files where they aren't what `settings` gives. Compose
    /// and a reinstall read them there, and Docker forgets both once the containers are gone.
    pub fn to_settings(&self, settings: &SettingsFile) -> Vec<(String, String)> {
        let read_back = Self::from_settings(self.folder.clone(), settings);
        let mut own = Vec::new();
        if read_back.project != self.project {
            own.push((COMPOSE_PROJECT_VAR.to_string(), self.project.clone()));
        }
        if read_back.files != self.files {
            own.push((COMPOSE_FILE_VAR.to_string(), self.files.join(":")));
        }
        own
    }

    /// The server's own compose file among the stack's, quoted for bash.
    pub(super) fn server_file(&self) -> Option<String> {
        self.files
            .iter()
            .find(|file| {
                std::path::Path::new(file)
                    .file_name()
                    .is_some_and(|n| n == COMPOSE_FILE)
            })
            .map(|file| quote_bash(file))
    }

    /// `docker compose` for this stack, run from its folder.
    pub(super) fn command(&self) -> String {
        let files: String = self
            .files
            .iter()
            .map(|file| format!(" -f {}", quote_bash(file)))
            .collect();
        format!("docker compose -p {}{files}", quote_bash(&self.project))
    }
}

/// The password in `url` when it names the database a local install creates.
pub(crate) fn local_database_password(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        && url.username() == "scanopy"
        && url.path() == "/scanopy";
    let password = local.then(|| url.password())??;
    Some(urlencoding::decode(password).ok()?.into_owned())
}

/// `url` with `new`'s password, when both name the same database: the user may have added options,
/// such as `sslmode`.
fn same_database(url: &str, new: &str) -> Option<String> {
    let (mut url, new) = (url::Url::parse(url).ok()?, url::Url::parse(new).ok()?);
    let database = |url: &url::Url| {
        (
            url.host_str().map(str::to_string),
            url.port().unwrap_or(5432),
            url.username().to_string(),
            url.path().to_string(),
        )
    };
    if database(&url) != database(&new) {
        return None;
    }
    url.set_password(None).ok()?;
    let password = new.password()?;
    // The password is encoded already, and `set_password` would encode it again.
    let (scheme, rest) = url.as_str().split_once("://")?;
    let (user, rest) = rest.split_once('@')?;
    Some(format!("{scheme}://{user}:{password}@{rest}"))
}

/// What an install does with the host's settings file.
pub(crate) struct NewSettings {
    /// The file to write. None leaves the host's file as it is, because the user edited it.
    pub file: Option<SettingsFile>,
    /// The password of the local database the install creates, or repairs. None on a database it
    /// doesn't manage.
    pub local_password: Option<String>,
    /// Whether that password is an earlier install's.
    pub kept_password: bool,
    /// The name of the copy to save of the file this one replaces.
    pub backup_suffix: Option<String>,
    /// In a file left as it is, the settings the setup or the command has another value for. In a
    /// file it replaces, the settings the new one leaves out.
    pub differs: Vec<String>,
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
            local_database_password: "<LOCAL_DATABASE_PASSWORD>".to_string(),
            earlier: None,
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

    /// The database's lines, and the password when the install manages it: the setup's own
    /// database, or the one an earlier install left. `local_url` is the URL a binary install writes. A
    /// Compose install writes the password alone, which the compose file puts in the URL.
    fn database_settings(
        &self,
        setup_url: Option<&str>,
        local_url: Option<fn(&str) -> String>,
    ) -> (Vec<(String, String)>, Option<String>) {
        let url_key = crate::server::config::env_var("database_url");
        let file_key = format!("{url_key}_FILE");
        let old = |key: &str| {
            let earlier = self.earlier.as_ref()?;
            earlier.settings.get(key).filter(|value| !value.is_empty())
        };
        let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
        let old_password = old(&url_key)
            .filter(|_| local_url.is_some())
            .and_then(local_database_password);
        let from_compose = self
            .earlier
            .as_ref()
            .is_some_and(|e| e.read_from_files.contains(&url_key));

        let url = if from_compose {
            None
        } else if let Some(new) = setup_url {
            let own = old(&url_key).and_then(|url| same_database(url, new));
            Some(pair(&url_key, &own.unwrap_or_else(|| new.to_string())))
        } else if let Some(path) = old(&file_key) {
            Some(pair(&file_key, path))
        } else {
            old(&url_key)
                .filter(|_| old_password.is_none())
                .map(|url| pair(&url_key, url))
        };
        let external = from_compose || url.is_some();
        let mut lines: Vec<_> = url.into_iter().collect();
        let Some(local_url) = local_url else {
            if external {
                lines.push(pair(POSTGRES_REPLICAS_VAR, "0"));
            }
            // Kept on an external database too, or the bundled one's password would be lost.
            let password = old(POSTGRES_PASSWORD_VAR)
                .or((!external).then_some(self.local_database_password.as_str()));
            lines.extend(password.map(|password| pair(POSTGRES_PASSWORD_VAR, password)));
            return (lines, None);
        };
        if external {
            return (lines, None);
        }
        let password = old_password.unwrap_or_else(|| self.local_database_password.clone());
        (vec![pair(&url_key, &local_url(&password))], Some(password))
    }

    /// Whether the settings file an earlier install left names an external database.
    fn had_external_database(earlier: &EarlierInstall, method: InstallMethod) -> bool {
        let url = earlier
            .settings
            .get(&crate::server::config::env_var("database_url"));
        url.is_some_and(|url| {
            method == InstallMethod::Compose || local_database_password(url).is_none()
        })
    }

    /// Whether a repeat install would move a server from its local database to an external one, or
    /// back, which leaves its data behind. An edited file keeps its own database.
    pub fn moves_database(&self, settings: &ServerInstallSettings, method: InstallMethod) -> bool {
        self.earlier.as_ref().is_some_and(|earlier| {
            earlier.installed
                && earlier.settings.unedited()
                && Self::had_external_database(earlier, method)
                    != settings.external_database.is_some()
        })
    }

    /// The settings file for `cli`. An installed server's file is written again only when nobody has
    /// edited it. `local_url` is the database URL a binary install writes.
    fn settings_file(
        &self,
        settings: &ServerInstallSettings,
        cli: ServerCli,
        local_url: Option<fn(&str) -> String>,
    ) -> NewSettings {
        let cli = self.apply(cli);
        let (mut lines, local_password) =
            self.database_settings(cli.database_url.as_deref(), local_url);
        let from_file = |key: &String| {
            let earlier = self.earlier.as_ref();
            earlier.is_some_and(|e| e.read_from_files.contains(key))
        };
        let url_key = crate::server::config::env_var("database_url");
        lines.extend(
            cli.install_env_pairs()
                .into_iter()
                .filter(|(key, _)| *key != url_key && !from_file(key)),
        );
        if local_url.is_none() && settings.integrated_daemon {
            lines.push((COMPOSE_PROFILES_VAR.to_string(), DAEMON_PROFILE.to_string()));
        }
        let Some(earlier) = &self.earlier else {
            return NewSettings {
                file: Some(SettingsFile::write(&lines, &[])),
                local_password,
                kept_password: false,
                backup_suffix: None,
                differs: Vec::new(),
            };
        };
        let old = &earlier.settings;
        let kept_password = local_password
            .as_ref()
            .is_some_and(|password| *password != self.local_database_password);
        if earlier.installed && !old.unedited() {
            let generated = [POSTGRES_PASSWORD_VAR, POSTGRES_REPLICAS_VAR];
            let method = match local_url {
                Some(_) => InstallMethod::Binary,
                None => InstallMethod::Compose,
            };
            // `lines` keeps the file's external database, so the comparison below can't see this.
            let own_database = settings.external_database.is_none()
                && Self::had_external_database(earlier, method);
            let differs = lines
                .iter()
                .filter(|(key, value)| {
                    !generated.contains(&key.as_str())
                        && old.get(key) != Some(value)
                        && old.get(&format!("{key}_FILE")).is_none()
                })
                .map(|(key, _)| key.clone())
                .chain(own_database.then_some(url_key))
                .collect();
            return NewSettings {
                file: None,
                local_password: local_password.filter(|_| kept_password),
                kept_password,
                backup_suffix: None,
                differs,
            };
        }
        if let Some(stack) = &earlier.stack {
            lines.extend(stack.to_settings(&SettingsFile::default()));
        }
        let ids: Vec<_> = earlier
            .instance_ids
            .iter()
            .filter(|id| Some(**id) != self.instance_id)
            .map(|id| id.to_string())
            .collect();
        let notes: Vec<_> = (!ids.is_empty())
            .then(|| format!("{PREVIOUS_INSTANCE_IDS}{}", ids.join(" ")))
            .into_iter()
            .collect();
        let file = SettingsFile::write(&lines, &notes);
        // A file as an install wrote it holds nothing of the user's.
        let replaces_edits = !old.text().is_empty() && !old.unedited();
        NewSettings {
            local_password,
            kept_password,
            backup_suffix: replaces_edits.then(|| earlier.backup_suffix.clone()),
            differs: old
                .keys()
                .into_iter()
                .filter(|key| replaces_edits && file.get(key).is_none())
                .map(str::to_string)
                .collect(),
            file: Some(file),
        }
    }

    /// [`Self::settings_file`] for `method`.
    pub(crate) fn new_settings(
        &self,
        settings: &ServerInstallSettings,
        license_server_url: Option<&str>,
        method: InstallMethod,
    ) -> NewSettings {
        let mut cli = ServerCli {
            // An air-gapped server never checks in, so its file leaves the address out.
            license_server_url: license_server_url
                .filter(|_| !settings.air_gapped)
                .map(str::to_string),
            ..ServerCli::from(settings)
        };
        let local_url: Option<fn(&str) -> String> = match method {
            InstallMethod::Compose => None,
            InstallMethod::Binary => {
                if settings.integrated_daemon {
                    cli.integrated_daemon_url = Some(NATIVE_DAEMON_URL.to_string());
                }
                Some(native_database_url)
            }
        };
        self.settings_file(settings, cli, local_url)
    }
}

/// [`build_server_install_artifacts_with_license_server`], rendering `values`.
pub fn render_server_install(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    values: &ServerInstallValues,
) -> ServerInstallArtifacts {
    let binary_settings = values.new_settings(settings, license_server_url, InstallMethod::Binary);
    let daemon = settings.integrated_daemon;
    let local_db = settings.external_database.is_none();
    if settings.os == ServerOs::Windows {
        let binary = if settings.air_gapped {
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                Some(windows::windows_prepare(source, daemon, local_db)),
                windows::windows_offline_install(&binary_settings, daemon),
            )
        } else {
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                None,
                windows::windows_install(&binary_settings, source, daemon),
            )
        };
        return ServerInstallArtifacts {
            compose: None,
            binary: binary.in_powershell(),
        };
    }
    let compose_settings =
        values.new_settings(settings, license_server_url, InstallMethod::Compose);
    let stack = values.earlier.as_ref().and_then(|e| e.stack.as_ref());
    let (compose, binary) = if settings.air_gapped {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                Some(compose_prepare(source)),
                compose_offline_install(&compose_settings, stack),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                Some(BINARY_PREPARE.to_string()),
                binary_offline_install(&binary_settings, daemon),
            ),
        )
    } else {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                None,
                compose_install(&compose_settings, source, stack),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                None,
                binary_install(&binary_settings, source, &values.cli, daemon),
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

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
    let command = |method: InstallMethod| {
        if settings.air_gapped {
            air_gapped_cli_commands(settings, source, license_server_url, method)
        } else {
            cli_install_command(settings, source, license_server_url, method)
        }
    };
    ServerInstallArtifacts {
        compose: scripts.compose.map(|_| command(InstallMethod::Compose)),
        binary: command(InstallMethod::Binary),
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
        npm: None,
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
    method: InstallMethod,
) -> crate::installer::server::ServerInstallArgs {
    let smtp_password = settings.smtp_relay.is_some() && settings.smtp_username.is_some();
    crate::installer::server::ServerInstallArgs {
        license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
        license_key_file: None,
        non_production: settings.non_production,
        docker: method == InstallMethod::Compose,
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

/// `scanopy server install` for an online setup, with the CLI from its bootstrap script or from npm.
/// The install fetches the saved settings and renders the script on the server's host.
fn cli_install_command(
    settings: &ServerInstallSettings,
    source: DownloadSource,
    license_server_url: Option<&str>,
    method: InstallMethod,
) -> ServerInstallCommand {
    let args = install_args(settings, source, license_server_url, method);
    let install =
        |quote: fn(&str) -> String| format!("server install {}", args.render_flags(quote));
    let npm = ShellCommands::npm(&install(quote_bash), &install(quote_powershell));
    let (script, npm) = match settings.os {
        ServerOs::Linux => (
            format!(
                "{} && {UNIX_CLI} {}",
                source.unix_cli_bootstrap(),
                install(quote_bash)
            ),
            npm.unix,
        ),
        ServerOs::Windows => (
            format!(
                "{}; {WINDOWS_CLI} {}",
                source.windows_cli_bootstrap(),
                install(quote_powershell)
            ),
            npm.windows,
        ),
    };
    ServerInstallCommand {
        npm: Some(npm),
        ..ServerInstallCommand::new(settings, method, None, script)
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
    method: InstallMethod,
) -> ServerInstallCommand {
    use crate::installer::server::download::ServerDownloadArgs;
    let download = ServerDownloadArgs {
        license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
        license_key_file: None,
        non_production: settings.non_production,
        docker: method == InstallMethod::Compose,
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
        ..install_args(settings, source, None, method)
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
        ..ServerInstallCommand::new(settings, method, Some(prepare), install)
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

/// The settings file's line that says the install created its database, which `--purge` then drops. A
/// database URL can't tell: a user's own database can have the same name, user and host.
pub(crate) const CREATED_DATABASE: &str = "## This install created the scanopy database";

/// What an earlier install left on a host. Its settings file has the ids the server was installed
/// with, because Scanopy Cloud lists a server reinstalled on its own data by its first id.
#[derive(Debug, Clone, Default)]
pub struct EarlierInstall {
    pub settings: SettingsFile,
    /// The Compose stack in the folder that holds the settings file.
    pub stack: Option<ComposeStack>,
    /// The settings the compose files read from a file, such as a Docker secret. The server refuses to
    /// start when it is given one both ways.
    pub read_from_files: Vec<String>,
    /// Ends the name of the copy the install saves of a settings file it replaces.
    pub backup_suffix: String,
}

impl EarlierInstall {
    /// Whether the server reads `key` from a file of its own. An empty `_FILE` setting counts, since the
    /// server refuses to start with it and `key` both set.
    pub(crate) fn reads_from_file(&self, key: &str) -> bool {
        self.read_from_files.iter().any(|read| read == key)
            || self.settings.get(&format!("{key}_FILE")).is_some()
    }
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
        // Containers don't always name their files, and an empty setting would hide the one in the file.
        if !self.files.is_empty() && read_back.files != self.files {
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

    /// The stack Docker lists as `project`, its files named from its folder where they are in it.
    pub(crate) fn from_docker(project: &str, files: &[std::path::PathBuf]) -> Self {
        let folder = files.first().and_then(|f| f.parent());
        Self {
            folder: folder.map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
            project: project.to_string(),
            files: files
                .iter()
                .map(|file| {
                    folder
                        .and_then(|folder| file.strip_prefix(folder).ok())
                        .unwrap_or(file)
                        .to_string_lossy()
                        .into_owned()
                })
                .collect(),
        }
    }

    /// Its compose files with their folder, so they are found from any other.
    pub(crate) fn paths(&self) -> impl Iterator<Item = std::path::PathBuf> + '_ {
        let folder = std::path::Path::new(&self.folder);
        self.files.iter().map(move |file| folder.join(file))
    }

    /// Its settings file. None when its files, and so its folder, aren't known.
    pub(crate) fn settings_path(&self) -> Option<std::path::PathBuf> {
        (!self.files.is_empty()).then(|| std::path::Path::new(&self.folder).join(".env"))
    }

    /// The options that pick this stack for `docker compose` from any folder.
    fn options(&self) -> Vec<(&'static str, String)> {
        let files = self
            .paths()
            .map(|file| ("-f", file.to_string_lossy().into_owned()));
        std::iter::once(("-p", self.project.clone()))
            .chain(files)
            .collect()
    }

    /// The arguments that make `docker` run Compose on this stack.
    pub(crate) fn args(&self) -> Vec<String> {
        let options = self.options().into_iter();
        std::iter::once("compose".to_string())
            .chain(options.flat_map(|(flag, value)| [flag.to_string(), value]))
            .collect()
    }

    /// `docker` with [`Self::args`], for bash.
    pub(crate) fn command(&self) -> String {
        let options = self.options().into_iter();
        std::iter::once("docker compose".to_string())
            .chain(options.map(|(flag, value)| format!("{flag} {}", quote_bash(&value))))
            .collect::<Vec<_>>()
            .join(" ")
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

/// The settings a setup can turn on or off.
fn setup_keys() -> Vec<String> {
    let text = || Some("x".to_string());
    let every = ServerCli {
        license_server_url: text(),
        ..ServerCli::from(&ServerInstallSettings {
            public_url: text(),
            use_secure_session_cookies: true,
            smtp_relay: text(),
            smtp_port: Some(1),
            smtp_username: text(),
            smtp_email: text(),
            disable_registration: true,
            server_admin_contact_email: text(),
            snapshot_retention_days_override: Some(1),
            disable_update_check: true,
            disable_install_reports: true,
            disable_download_gateway: true,
            air_gapped: true,
            integrated_daemon: true,
            non_production: true,
            external_database: None,
            os: ServerOs::Linux,
            method: None,
            invites: None,
            daemon_poll: None,
        })
    };
    every
        .install_env_pairs()
        .into_iter()
        .map(|(key, _)| key)
        .chain([COMPOSE_PROFILES_VAR.to_string()])
        .collect()
}

/// What an install does with the host's settings.
pub(crate) struct NewSettings {
    pub change: SettingsChange,
    /// The settings the server reads from a file of their own, such as a Docker secret, so the
    /// install doesn't set them.
    pub from_files: Vec<String>,
}

/// What an install does with the host's settings file.
pub(crate) enum SettingsChange {
    Write {
        file: SettingsFile,
        /// The name of the copy to save of the file this one replaces.
        backup_suffix: Option<String>,
        /// None on a database the install doesn't manage.
        local_password: Option<LocalPassword>,
    },
    /// The host's file stays as it is, because the user edited it.
    Keep {
        /// The settings the setup or the command has another value for.
        differs: Vec<String>,
    },
}

/// The password of the local database a binary install creates, or repairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalPassword {
    pub password: String,
    /// Whether an earlier install set it.
    pub kept: bool,
}

impl NewSettings {
    /// The password of the local database, when the install creates or repairs one.
    pub fn local_password(&self) -> Option<&LocalPassword> {
        match &self.change {
            SettingsChange::Write { local_password, .. } => local_password.as_ref(),
            SettingsChange::Keep { .. } => None,
        }
    }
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

    /// Whether the settings file an earlier install wrote runs the server on a database of its own.
    fn had_own_database(earlier: &EarlierInstall, method: InstallMethod) -> bool {
        match method {
            InstallMethod::Compose => earlier
                .settings
                .get(&InstallerSetting::DatabaseUrl.env_var())
                .is_none(),
            InstallMethod::Binary => earlier.settings.note(CREATED_DATABASE).is_some(),
        }
    }

    /// Whether the install would move a server from its own database to an existing one, or back,
    /// which leaves its data behind. An edited file keeps its own database, and so does a compose
    /// file that reads the database's URL from a secret.
    pub fn moves_database(&self, settings: &ServerInstallSettings, method: InstallMethod) -> bool {
        let url = InstallerSetting::DatabaseUrl.env_var();
        self.earlier.as_ref().is_some_and(|earlier| {
            earlier.settings.unedited()
                && !earlier.reads_from_file(&url)
                && Self::had_own_database(earlier, method) == settings.external_database.is_some()
        })
    }

    /// What the install does with the host's settings file for `settings`: it writes one, unless the
    /// host has one the user edited.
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
        if method == InstallMethod::Binary && settings.integrated_daemon {
            cli.integrated_daemon_url = Some(NATIVE_DAEMON_URL.to_string());
        }
        let mut lines = self.apply(cli).install_env_pairs();
        if method == InstallMethod::Compose && settings.integrated_daemon {
            lines.push((COMPOSE_PROFILES_VAR.to_string(), DAEMON_PROFILE.to_string()));
        }
        let earlier = self.earlier.as_ref();
        let from_files: Vec<_> = lines
            .iter()
            .map(|(key, _)| key.clone())
            .filter(|key| earlier.is_some_and(|e| e.reads_from_file(key)))
            .collect();
        lines.retain(|(key, _)| !from_files.contains(key));

        let edited = earlier
            .map(|e| &e.settings)
            .filter(|file| !file.unedited() && !file.text().trim().is_empty());
        let change = match edited {
            Some(edited) => SettingsChange::Keep {
                differs: Self::differs(edited, settings, &lines),
            },
            None => self.rewritten(settings, method, lines),
        };
        NewSettings { change, from_files }
    }

    /// The settings that `lines`, which `settings` gives, has another value for than the file the user
    /// `edited`.
    fn differs(
        edited: &SettingsFile,
        settings: &ServerInstallSettings,
        lines: &[(String, String)],
    ) -> Vec<String> {
        let instance_id = InstallerSetting::InstanceId.env_var();
        let url_key = InstallerSetting::DatabaseUrl.env_var();
        let changed = lines
            .iter()
            .filter(|(key, value)| *key != instance_id && edited.get(key) != Some(value))
            .map(|(key, _)| key.clone());
        let turned_off = setup_keys().into_iter().filter(|key| {
            edited.get(key).is_some_and(|value| !value.is_empty())
                && !lines.iter().any(|(k, _)| k == key)
        });
        // The setup wants the server's own database, and the file names another.
        let own_database = settings.external_database.is_none()
            && edited.note(CREATED_DATABASE).is_none()
            && edited
                .get(&url_key)
                .is_some_and(|url| local_database_password(url).is_none());
        changed
            .chain(turned_off)
            .chain(own_database.then_some(url_key))
            .collect()
    }

    /// The settings file an install by `method` writes: `lines`, the database's, and what it keeps of
    /// the file it replaces. A binary install writes the URL of the database it creates. A Compose
    /// install writes the password alone, which the compose file puts in the URL.
    fn rewritten(
        &self,
        settings: &ServerInstallSettings,
        method: InstallMethod,
        mut lines: Vec<(String, String)>,
    ) -> SettingsChange {
        let earlier = self.earlier.as_ref();
        let url_key = InstallerSetting::DatabaseUrl.env_var();
        // Lines that go in as they are: the database's, which are never read and rebuilt.
        let mut raw = Vec::new();
        let kept = |key: &str| earlier.and_then(|e| e.settings.line(key)).map(String::from);
        let mut local_password = None;
        match (method, &settings.external_database) {
            (InstallMethod::Compose, Some(_)) => {
                lines.push((POSTGRES_REPLICAS_VAR.to_string(), "0".to_string()));
            }
            (InstallMethod::Binary, Some(_)) => {}
            (InstallMethod::Compose, None) => {
                if !earlier.is_some_and(|e| e.reads_from_file(&url_key)) {
                    match kept(POSTGRES_PASSWORD_VAR) {
                        Some(line) => raw.push(line),
                        None => lines.push((
                            POSTGRES_PASSWORD_VAR.to_string(),
                            self.local_database_password.clone(),
                        )),
                    }
                }
            }
            (InstallMethod::Binary, None) => {
                let old = earlier
                    .filter(|e| Self::had_own_database(e, method))
                    .and_then(|e| local_database_password(e.settings.get(&url_key)?));
                match (&old, kept(&url_key)) {
                    (Some(_), Some(line)) => raw.push(line),
                    _ => lines.push((url_key, native_database_url(&self.local_database_password))),
                }
                raw.push(CREATED_DATABASE.to_string());
                local_password = Some(LocalPassword {
                    kept: old.is_some(),
                    password: old.unwrap_or_else(|| self.local_database_password.clone()),
                });
            }
        }
        if let Some(earlier) = earlier {
            if let Some(stack) = &earlier.stack {
                lines.extend(stack.to_settings(&SettingsFile::default()));
            }
            let ids: Vec<_> = earlier
                .settings
                .instance_ids()
                .into_iter()
                .filter(|id| Some(*id) != self.instance_id)
                .map(|id| id.to_string())
                .collect();
            if !ids.is_empty() {
                raw.push(format!("{PREVIOUS_INSTANCE_IDS}{}", ids.join(" ")));
            }
        }
        let file = SettingsFile::write(&lines, &raw);
        SettingsChange::Write {
            backup_suffix: earlier
                .filter(|e| !e.settings.text().is_empty() && e.settings.text() != file.text())
                .map(|e| e.backup_suffix.clone()),
            file,
            local_password,
        }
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
    /// Each step as a bash script that stops at the first command that fails.
    fn in_bash(self) -> Self {
        let run = |script: &str| format!("set -e\n{}", announce_steps_bash(script));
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

/// `script`, run by bash whatever shell it is pasted into. zsh, the macOS default and some admins'
/// login shell, runs a pasted `#` comment line as a command named `#`. The script is written to a
/// temporary file with a plain heredoc and bash runs the file, so a step that prompts (sudo, apt, the
/// daemon installer) reads the terminal. A heredoc inside `$(...)` would do the same in one line, but
/// bash 3.2, the one macOS ships, misparses an apostrophe in it. The subshell deletes the file however
/// it ends, Ctrl-C included, and its exit status is the script's.
pub(crate) fn in_bash(script: &str) -> String {
    format!(
        "SCANOPY_SCRIPT_FILE=\"$(mktemp)\" && cat > \"$SCANOPY_SCRIPT_FILE\" <<'{SCRIPT_END}'\n# Stop at the first command that fails\nset -e\n{script}\n{SCRIPT_END}\n(trap 'rm -f \"$SCANOPY_SCRIPT_FILE\"' EXIT; trap 'exit 130' INT; trap 'exit 143' TERM HUP; bash \"$SCANOPY_SCRIPT_FILE\")"
    )
}

//! What an earlier server left on this host, and whether this install can go ahead with it.

use super::*;

/// The server a host has before the install: the one installed, running or stopped, or the settings
/// an uninstall kept.
#[derive(Debug, Default)]
pub(super) struct ExistingServer {
    /// None after an uninstall, and when an install stopped before it wrote the settings.
    pub(super) installed: Option<InstalledServer>,
    /// The ids in the settings file, the latest first. Reinstalled on its own data, a server is
    /// listed in Scanopy Cloud by the id it was first installed with, not the latest.
    pub(super) instance_ids: Vec<uuid::Uuid>,
    /// The settings file. None when there is none.
    pub(super) settings: Option<SettingsFile>,
    /// The Compose stack in the folder that holds the settings file.
    pub(super) stack: Option<ComposeStack>,
    /// The settings its compose files read from a file, such as a Docker secret.
    pub(super) read_from_files: Vec<String>,
    /// Where the settings file is.
    pub(super) file: std::path::PathBuf,
}

impl ExistingServer {
    /// The folder the installed Compose stack runs from.
    pub(super) fn compose_folder(&self) -> Option<std::path::PathBuf> {
        match &self.installed {
            Some(InstalledServer::Compose { files, .. }) => {
                files.first()?.parent().map(std::path::Path::to_path_buf)
            }
            _ => None,
        }
    }

    /// Reads the settings file and, for Compose, the stack it belongs to. An unreadable file stops
    /// the install, which would otherwise replace it.
    pub(super) fn read_settings(
        &mut self,
        file: &std::path::Path,
        method: InstallMethod,
    ) -> Result<(), StepError> {
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(StepError::new(
                    InstallFailure::ReadFailed,
                    format!("couldn't read {}: {e}. Nothing was changed", file.display()),
                ));
            }
        };
        // An empty file is no settings file.
        if text.trim().is_empty() {
            return Ok(());
        }
        let settings = SettingsFile::parse(&text);
        self.instance_ids = instance_ids(&settings);
        if method == InstallMethod::Compose {
            let stack = match &self.installed {
                Some(InstalledServer::Compose { project, files }) => compose_stack(project, files),
                _ => ComposeStack::from_settings(
                    file.parent().unwrap_or(file).to_string_lossy().into_owned(),
                    &settings,
                ),
            };
            self.read_from_files = read_from_files(&compose_text(&stack)?);
            self.stack = Some(stack);
        }
        self.file = file.to_path_buf();
        self.settings = Some(settings);
        Ok(())
    }

    /// The key to install: `key`, unless it came from a copied folder and the settings file has a
    /// better one: valid where the folder's is damaged, or for the same organization and expiring
    /// later. An air-gapped server's key is renewed in its settings file, and its folder keeps the
    /// first one.
    pub(super) fn latest_key(&self, key: &str, from_command: bool) -> String {
        let own = self
            .settings
            .as_ref()
            .and_then(|file| file.get(&env_var("license_key")))
            .filter(|_| !from_command);
        let keep = match (own.and_then(license_claims), license_claims(key)) {
            (Some(own), Some(new)) => own.org_id == new.org_id && own.exp > new.exp,
            (own, _) => own.is_some(),
        };
        own.filter(|_| keep).unwrap_or(key).to_string()
    }

    /// Whether the settings file's license key is for another organization than `key`.
    pub(super) fn other_organization(&self, key: &str) -> bool {
        let own = self
            .settings
            .as_ref()
            .and_then(|file| file.get(&env_var("license_key")));
        own.and_then(organization)
            .zip(organization(key))
            .is_some_and(|(own, new)| own != new)
    }

    /// Stops an install by a method other than the installed server's. Both would run: two
    /// servers, two databases, one port.
    pub(super) fn check_method(&self, method: InstallMethod) -> Result<(), StepError> {
        let Some(installed) = self.installed.as_ref().filter(|s| s.method() != method) else {
            return Ok(());
        };
        let (installed, wanted) = match installed.method() {
            InstallMethod::Compose => ("with Docker Compose", "as a service"),
            InstallMethod::Binary => ("as a service", "with Docker Compose"),
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "a Scanopy server is installed here {installed}, and this command installs one \
                 {wanted}. Nothing was changed. To repair the server, run its own install command. \
                 To replace it with an empty one, run `scanopy server uninstall` first"
            ),
        ))
    }
}

/// What a license key says, whether or not it has expired. None for a damaged key.
pub(super) fn license_claims(key: &str) -> Option<LicenseClaims> {
    match crate::server::license::key::LicenseKey::normalized(key)?.validate() {
        LicenseStatus::Valid(claims) | LicenseStatus::Expired(claims) => Some(claims),
        _ => None,
    }
}

/// The organization a license key is for, whether or not it has expired.
pub(super) fn organization(key: &str) -> Option<String> {
    license_claims(key)?.org_id
}

/// The stack's compose files, without their comments. A file that is gone adds nothing. One that
/// can't be read stops the install, since it can name settings the server reads from a file.
///
/// A text search on purpose: `docker compose config --no-interpolate` prints the values of `.env` on
/// Compose 2.0.1, 2.6.1, 2.17.3 and 2.24.0, and fails there without that file. 2.30.3 and 2.40.3 don't.
pub(super) fn compose_text(stack: &ComposeStack) -> Result<String, StepError> {
    let folder = std::path::Path::new(&stack.folder);
    let mut compose = String::new();
    for file in &stack.files {
        let file = folder.join(file);
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(StepError::new(
                    InstallFailure::ReadFailed,
                    format!("couldn't read {}: {e}. Nothing was changed", file.display()),
                ));
            }
        };
        for line in text.lines().map(without_comment) {
            if !line.trim().is_empty() {
                compose.push_str(line);
                compose.push('\n');
            }
        }
    }
    Ok(compose)
}

/// A line of YAML without its comment. A `#` starts one only after a space, outside quotes. A quote
/// opens only at the start of a value, so an apostrophe inside a word is text.
pub(super) fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        let starts_value = before.is_whitespace() || matches!(before, '[' | '{' | ',');
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '#' && before.is_whitespace() => return &line[..at],
            None if matches!(c, '"' | '\'') && starts_value => quote = Some(c),
            None => {}
        }
        before = c;
    }
    line
}

/// The server settings a compose file gives as `SCANOPY_<NAME>_FILE`.
pub(super) fn read_from_files(compose: &str) -> Vec<String> {
    compose
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| word.starts_with("SCANOPY_"))
        .filter_map(|word| word.strip_suffix("_FILE"))
        .map(str::to_string)
        .collect()
}

/// The instance ids in a settings file, the latest first.
pub(super) fn instance_ids(settings: &SettingsFile) -> Vec<uuid::Uuid> {
    let current = settings.all(&env_var("instance_id"));
    let previous = settings.note(PREVIOUS_INSTANCE_IDS).unwrap_or_default();
    current
        .into_iter()
        .chain(previous.split_whitespace())
        .filter_map(|id| id.trim().parse().ok())
        .collect()
}

/// The stack Docker lists as `project`, its files named from its folder where they are in it.
pub(super) fn compose_stack(project: &str, files: &[std::path::PathBuf]) -> ComposeStack {
    let folder = files.first().and_then(|f| f.parent());
    ComposeStack {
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

impl ServerInstall {
    /// The folder this install's Compose files go in: the installed server's, else the copied
    /// folder, else a new `scanopy` folder. Absolute, since the script runs from the copied folder.
    pub(super) fn compose_folder(&self) -> std::path::PathBuf {
        let folder = self
            .existing
            .compose_folder()
            .or_else(|| self.offline_folder())
            .unwrap_or_else(|| "scanopy".into());
        std::path::absolute(&folder).unwrap_or(folder)
    }

    /// The setup for this host. An installed server gets its own, by one of the ids it was
    /// installed with, so a setup waiting for another host stays there. A host without one gets
    /// the setup waiting to be installed, else the one of the server whose data it kept.
    pub(super) async fn fetch_for_host(&self) -> Result<FetchedInstall, StepError> {
        let installed = self.existing.installed.is_some();
        if installed && self.existing.instance_ids.is_empty() {
            return Err(self.existing.refuse("the setup saved in Scanopy Cloud"));
        }
        let ids = self.existing.instance_ids.iter().copied().map(Some);
        let ask: Vec<_> = if installed {
            ids.collect()
        } else {
            std::iter::once(None).chain(ids).collect()
        };
        let mut missing = None;
        for id in ask {
            let fetched = fetch_setup(
                self.cloud_url(),
                &self.license_key,
                self.args.non_production,
                id,
            )
            .await;
            match fetched {
                Ok(fetched) if self.existing.accepts(&fetched) => return Ok(fetched),
                Ok(_) => missing = Some(self.existing.refuse("the setup saved in Scanopy Cloud")),
                // Scanopy Cloud lists a server by the id in its database. A file from v0.20.6 or
                // earlier, once it names a later setup, doesn't have that one.
                Err(e) if installed && e.failure == InstallFailure::SettingsMissing => {
                    missing.get_or_insert(StepError::new(
                        e.failure,
                        "Scanopy Cloud has no setup for the server installed here. Nothing was changed. \
                         To upgrade the server, run `scanopy server upgrade`. To give it new settings, \
                         save its setup in Scanopy again, run `scanopy server uninstall`, which keeps \
                         its data, then run this again",
                    ));
                }
                Err(e) if e.failure == InstallFailure::SettingsMissing => {
                    missing.get_or_insert(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(missing.unwrap_or_else(|| {
            StepError::new(InstallFailure::SettingsMissing, "no setup was fetched")
        }))
    }
}

impl ExistingServer {
    /// Stops an install whose `setup` isn't known to be the installed server's.
    pub(super) fn refuse(&self, setup: &str) -> StepError {
        let why = if self.instance_ids.is_empty() {
            // Installed by hand, or air-gapped by v0.20.6 or earlier.
            format!(
                "a Scanopy server is installed here whose settings don't say which one it is, so \
                 {setup} could be for another. Nothing was changed. To upgrade the server, run \
                 `scanopy server upgrade`"
            )
        } else {
            format!(
                "a Scanopy server is installed here, and {setup} is for another one. Nothing was \
                 changed. Install that one on its own host"
            )
        };
        let writable = self.settings.as_ref().is_some_and(SettingsFile::unedited);
        let edited = if writable {
            String::new()
        } else {
            format!(
                ". That run stops once, to say which lines to add to {}",
                self.file.display()
            )
        };
        StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "{why}. To give the server here the new settings, run `scanopy server uninstall`, \
                 which keeps its data, then run this again{edited}"
            ),
        )
    }

    /// Whether `fetched` can be installed here: on an installed server, only its own setup.
    pub(super) fn accepts(&self, fetched: &FetchedInstall) -> bool {
        self.installed.is_none()
            || fetched
                .instance_id
                .is_some_and(|id| self.instance_ids.contains(&id))
    }
}

/// Finds the server this host already has, and stops when it was installed by the other method.
pub(super) struct FindExistingServer;

#[async_trait]
impl InstallStep<ServerInstall> for FindExistingServer {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking for a server on this host"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        // An install that stopped before it wrote the settings left nothing to protect.
        let found = upgrade::find_installed();
        if found.is_err() && compose_data_behind_stopped_docker() {
            return Err(StepError::new(
                InstallFailure::ServerInstalled,
                "Docker isn't running, and it holds the database of a Scanopy server installed with \
                 Docker Compose. Nothing was changed. Start Docker, then run this again",
            ));
        }
        settings.existing.installed = match found {
            Ok(found) => found,
            Err(e) if docker_volume_exists(&database_volume(COMPOSE_PROJECT)) => {
                return Err(StepError::new(
                    InstallFailure::ServerInstalled,
                    format!(
                        "Docker holds the database of a Scanopy server installed with Docker Compose, \
                         and that server can't be checked. {e:#}. Nothing was changed"
                    ),
                ));
            }
            // A Compose install checks Docker next and says what to fix. A service doesn't need it.
            Err(_) if DockerState::probe().failure().is_some() => None,
            Err(e) => {
                return Err(StepError::new(
                    InstallFailure::DockerPermission,
                    format!("{e:#}. Nothing was changed"),
                ));
            }
        }
        .filter(|server| server.env_file().is_some_and(|file| file.is_file()));
        settings.existing.check_method(settings.method())?;

        let env_file = match &settings.existing.installed {
            Some(server) => server.env_file(),
            None if settings.args.docker => Some(settings.compose_folder().join(".env")),
            None => server_env_file(),
        };
        let method = settings.method();
        env_file.map_or(Ok(()), |file| {
            settings.existing.read_settings(&file, method)
        })
    }
}

/// The server keeps its database and its settings file. A repeat doesn't move it to another
/// database. A file the install may not write has to name this setup already. Data without its
/// settings file stops the install: only that file has the database's password.
pub(super) struct EarlierServerKept;

#[async_trait]
impl InstallStep<ServerInstall> for EarlierServerKept {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking for an earlier install's data"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let fetched = settings.fetched()?;
        settings.check_database_stays(fetched)?;
        settings.check_kept_file()?;
        if settings.existing.settings.is_some() || fetched.settings.external_database.is_some() {
            return Ok(());
        }
        let left = if settings.args.docker {
            docker_volume_exists(&database_volume(COMPOSE_PROJECT)).then(|| {
                format!(
                    "an earlier server's database is in the Docker volume {}",
                    database_volume(COMPOSE_PROJECT)
                )
            })
        } else if cfg!(windows) {
            return windows_postgresql_free(&settings.settings_path());
        } else {
            postgresql_has_scanopy_data()?
                .then(|| "PostgreSQL here has a scanopy database with data in it".to_string())
        };
        left.map_or(Ok(()), |left| settings.lost_settings(&left))
    }
}

impl ServerInstall {
    /// Stops an install that would leave the server's data in the database it has.
    pub(super) fn check_database_stays(&self, fetched: &FetchedInstall) -> Result<(), StepError> {
        if !self
            .values(fetched)
            .moves_database(&fetched.settings, self.method())
        {
            return Ok(());
        }
        let (from, to) = match &fetched.settings.external_database {
            Some(_) => ("its own PostgreSQL database", "an existing one"),
            None => ("an existing PostgreSQL database", "its own"),
        };
        let file = self.existing.file.display();
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "{file} runs the server on {from}, and the setup puts it on {to}, which would leave \
                 its data behind. Nothing was changed.\n    \
                 To keep its data, change the setup back to {from}, then run this again.\n    \
                 To move the server, copy its data over, set {} in {file} to the new database, then run \
                 this again.\n    \
                 To start with an empty database, {}",
                env_var("database_url"),
                self.fresh_start()
            ),
        ))
    }

    /// Stops the install: the settings file is gone and `left` still holds the server's data.
    pub(super) fn lost_settings(&self, left: &str) -> Result<(), StepError> {
        let file = self.settings_path();
        let file = file.display().to_string();
        let mut lines = self.lines_to_add()?;
        if self.args.docker {
            lines.push((
                POSTGRES_PASSWORD_VAR.to_string(),
                "<only if the file has none: the database's password, `password` if you never set one>"
                    .to_string(),
            ));
        }
        let empty = if self.args.docker {
            format!(
                "delete it with `sudo docker volume rm {}`",
                database_volume(COMPOSE_PROJECT)
            )
        } else {
            "delete it with `cd / && sudo -u postgres dropdb scanopy`".to_string()
        };
        Err(StepError::new(
            InstallFailure::ServerInstalled,
            format!(
                "{left}, and {file}, which has its password, is gone. Nothing was changed.\n    \
                 To keep the data, put that file back, then run this again. If it was edited or an \
                 earlier release wrote it, change it first:\n      {}\n    \
                 To start with an empty database, {empty}, then run this again. This deletes every \
                 host, scan and user the earlier server recorded",
                self.how_to_add(&lines, &file)
            ),
        ))
    }
}

/// Stops when PostgreSQL 17 is here without the settings file: the install that added it kept the
/// superuser's password nowhere.
pub(super) fn windows_postgresql_free(file: &std::path::Path) -> Result<(), StepError> {
    if !uninstall::windows_service_exists(WINDOWS_POSTGRES_SERVICE) {
        return Ok(());
    }
    Err(StepError::new(
        InstallFailure::ServerInstalled,
        format!(
            "PostgreSQL 17 is installed here, and there is no {}, which would have its password. \
             Nothing was changed.\n    \
             If an earlier server used it, put that file back, then run this again.\n    \
             If it is yours, open the server's setup in Scanopy, choose an existing database and enter \
             its details.\n    \
             To start with an empty database, uninstall PostgreSQL 17 in Windows Settings > Apps, delete \
             its data folder, then run this again. This deletes every database in it",
            file.display()
        ),
    ))
}

/// The compose file an earlier install left can start this server. An install never replaces it, and
/// one from an older release ignores settings the setup needs.
pub(super) struct ComposeFileFits;

#[async_trait]
impl InstallStep<ServerInstall> for ComposeFileFits {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the compose file"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let stop = |detail: String| Err(StepError::new(InstallFailure::ServerInstalled, detail));
        if let Some(problem) = settings.compose_problem()? {
            return stop(format!("{problem} Nothing was changed"));
        }
        // A copied folder holds the compose file its download fetched.
        let file = settings.compose_folder().join(COMPOSE_FILE);
        if settings.args.docker
            && settings.offline_folder().is_none()
            && settings.existing.settings.is_none()
            && file.is_file()
        {
            return stop(format!(
                "{} is already here without a .env beside it, so it isn't this install's to replace. \
                 Nothing was changed. If a server ran from it, put its .env back. If not, move the \
                 file aside. Then run this again",
                file.display()
            ));
        }
        Ok(())
    }
}

/// What `compose` can't do that the install needs, or None. An empty text is a file that is gone,
/// which the install brings back. `writes` is false when the server keeps its settings file, so
/// only what the images need counts.
pub(super) fn compose_lacks(
    compose: &str,
    settings: &ServerInstallSettings,
    writes: bool,
) -> Option<&'static str> {
    let has = |text: &str| compose.contains(text);
    if compose.is_empty() {
        return None;
    }
    let settings_checks = [
        // v0.17.12
        (
            !has("env_file"),
            "doesn't pass the settings in .env to the server",
        ),
        // v0.20.2
        (
            settings.external_database.is_some()
                && !has("${SCANOPY_DATABASE_URL")
                && !has("SCANOPY_DATABASE_URL_FILE"),
            "can't run the server on an existing PostgreSQL database",
        ),
        (
            !settings.integrated_daemon && has("/daemon:") && !has(DAEMON_PROFILE),
            "always starts a daemon, which the setup leaves out",
        ),
    ];
    // v0.18.1. The copied folder's images carry the current name.
    let old_image = settings.air_gapped && has("ghcr.io/scanopy/scanopy/server");
    settings_checks
        .into_iter()
        .filter(|_| writes)
        .chain([(old_image, "names images the copied folder doesn't have")])
        .find_map(|(lacking, why)| lacking.then_some(why))
}

/// The volume of a Compose server's database.
pub(super) fn database_volume(project: &str) -> String {
    format!("{project}_postgres_data")
}

/// Whether Docker is installed and doesn't answer, and its default data folder holds a Compose server's database.
/// Compose lists its projects only through Docker, so the server would otherwise go unseen.
pub(super) fn compose_data_behind_stopped_docker() -> bool {
    let volume =
        std::path::Path::new("/var/lib/docker/volumes").join(database_volume(COMPOSE_PROJECT));
    volume.is_dir()
        && !Command::new("docker")
            .arg("info")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_or(true, |status| status.success())
}

pub(super) fn docker_volume_exists(name: &str) -> bool {
    Command::new("docker")
        .args(["volume", "inspect", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

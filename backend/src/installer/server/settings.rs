//! The setup the install runs: fetched from Scanopy Cloud, or read from the copied folder.

use super::*;

/// The setup saved in Scanopy Cloud for the key and class.
pub(super) struct FetchSettings;

#[async_trait]
impl InstallStep<ServerInstall> for FetchSettings {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Fetching the server setup from Scanopy Cloud"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let fetched = settings.fetch_for_host().await?;
        if (fetched.settings.os == ServerOs::Windows) != cfg!(windows) {
            return Err(StepError::new(
                InstallFailure::OsMismatch,
                "the setup in Scanopy Cloud is for another operating system",
            ));
        }
        // The online script installs PostgreSQL with apt.
        if !settings.args.docker
            && cfg!(target_os = "linux")
            && fetched.settings.external_database.is_none()
            && !std::path::Path::new("/etc/debian_version").exists()
        {
            return Err(StepError::new(
                InstallFailure::UnsupportedPlatform,
                "the install sets up PostgreSQL on Debian and Ubuntu only. Open the server's setup in \
                 Scanopy and pick Docker Compose, or an existing PostgreSQL database",
            ));
        }
        if let Some(id) = fetched.instance_id {
            let _ = settings.instance_id.set(id);
        }
        settings.fetched = Some(fetched);
        Ok(())
    }
}

/// The setup saved in Scanopy Cloud at `cloud_url` for `license_key` and the class, which an
/// online key or an air-gapped key can read. `installed` names a server this host has, whose own
/// setup comes back before any other.
pub(super) async fn fetch_setup(
    cloud_url: &str,
    license_key: &str,
    non_production: bool,
    installed: Option<uuid::Uuid>,
) -> Result<FetchedInstall, StepError> {
    let base = cloud_url.trim_end_matches('/');
    let mut builder = outbound::client(OutboundConnection::InstallerSettings)
        .with(|b| b.timeout(Duration::from_secs(30)));
    if let Some(host) = reqwest::Url::parse(base)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
    {
        builder = builder.allow_host(host);
    }
    let client = builder
        .build()
        .map_err(|e| StepError::new(InstallFailure::CommandInvalid, e))?;
    let response = client
        .get(format!("{base}/api/v1/servers/install"))
        .query(&[("non_production", non_production)])
        .query(&[("instance_id", installed)])
        .query(&[("cli_version", env!("CARGO_PKG_VERSION"))])
        .bearer_auth(license_key)
        .send()
        .await
        .map_err(|e| {
            StepError::new(
                InstallFailure::Unreachable(NetworkProblem::from_transport(&e)),
                error_chain(&e),
            )
        })?;
    let status = response.status();
    let failure = match status.as_u16() {
        200..=299 => None,
        404 => Some(InstallFailure::SettingsMissing),
        400 | 401 | 403 => Some(InstallFailure::KeyRejected),
        _ => Some(InstallFailure::Unreachable(NetworkProblem::from_status(
            status,
        ))),
    };
    if let Some(failure) = failure {
        return Err(StepError::new(
            failure,
            format!("Scanopy Cloud answered {status}"),
        ));
    }
    let unusable = |why: String| {
        StepError::new(
            InstallFailure::Unreachable(NetworkProblem::ServerError),
            why,
        )
    };
    response
        .json::<Envelope<FetchedInstall>>()
        .await
        .map_err(|e| {
            unusable(format!(
                "couldn't read Scanopy Cloud's answer: {}",
                error_chain(&e)
            ))
        })?
        .data
        .ok_or_else(|| unusable("Scanopy Cloud's answer carried no setup".to_string()))
}

/// The setup `scanopy server download` wrote into the copied folder of an air-gapped server.
pub(super) struct LoadSettings;

#[async_trait]
impl InstallStep<ServerInstall> for LoadSettings {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Reading the server setup from the copied folder"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let path = settings
            .offline_folder()
            .map(|dir| dir.join(download::SETTINGS_FILE))
            .ok_or_else(|| {
                StepError::new(InstallFailure::SettingsMissing, "the folder holds no setup")
            })?;
        let setup = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<CopiedSetup>(&bytes).map_err(|e| e.to_string())
            })
            .and_then(|setup| {
                let air_gapped = setup.settings.air_gapped;
                air_gapped
                    .then_some(setup)
                    .ok_or_else(|| "it is an online server's".to_string())
            })
            .map_err(|why| {
                StepError::new(
                    InstallFailure::SettingsMissing,
                    format!(
                        "{} isn't an air-gapped setup ({why}). Run the download command again and copy its folder over.",
                        path.display()
                    ),
                )
            })?;
        if (setup.settings.os == ServerOs::Windows) != cfg!(windows) {
            return Err(StepError::new(
                InstallFailure::OsMismatch,
                "the folder was downloaded for another operating system",
            ));
        }
        // An online server's id is first in the list too, so a folder can't replace that server.
        if settings.existing.installed.is_some()
            && settings.existing.instance_ids().first() != setup.instance_id.as_ref()
        {
            return Err(settings.refuse("the folder"));
        }
        settings.fetched = Some(FetchedInstall {
            instance_id: setup.instance_id,
            settings: setup.settings,
        });
        Ok(())
    }
}

/// The copied folder holds the files this host installs from, and PostgreSQL's packages for this
/// host's release unless PostgreSQL is already installed. Runs before anything outside the folder
/// changes.
pub(super) struct FolderMatchesHost;

#[async_trait]
impl InstallStep<ServerInstall> for FolderMatchesHost {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the folder has this server's files"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let install = &ctx.settings;
        let fetched = install.fetched()?;
        let (_, new) = install.new_settings()?;
        let folder = install.offline_folder().ok_or_else(|| {
            StepError::new(InstallFailure::SettingsMissing, "the folder holds no setup")
        })?;
        let method = install.method();
        require_file(&folder, &server_file(method)?)?;
        if cfg!(windows) || method == InstallMethod::Compose {
            return Ok(());
        }
        if fetched.settings.integrated_daemon {
            require_file(
                &folder,
                &format!("{DAEMON_BUNDLE_FOLDER}/{}", daemon_asset()?),
            )?;
        }
        if new.local_password().is_none() || postgresql_unit().is_some() {
            return Ok(());
        }
        let release = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| os_release_id(&text));
        require_file(&folder, &postgresql_file(release.as_deref())?)
    }
}

/// The release file this host's server comes from: the Compose images or the server binary.
pub(super) fn server_file(method: InstallMethod) -> Result<String, StepError> {
    let arch = ServerArch::current().ok_or_else(|| {
        StepError::new(
            InstallFailure::UnsupportedPlatform,
            format!("no server release for {}", std::env::consts::ARCH),
        )
    })?;
    Ok(match method {
        InstallMethod::Compose => arch.compose_images_asset(),
        InstallMethod::Binary if cfg!(windows) => WINDOWS_SERVER_ASSET.to_string(),
        InstallMethod::Binary => arch.server_asset(),
    })
}

/// The archive of PostgreSQL's packages for this host, whose `/etc/os-release` names `release`.
pub(super) fn postgresql_file(release: Option<&str>) -> Result<String, StepError> {
    use crate::server::shared::types::metadata::TypeMetadataProvider;
    use strum::IntoEnumIterator;
    release
        .and_then(ServerDistro::from_os_release)
        .zip(ServerArch::current())
        .map(|(distro, arch)| distro.postgresql_asset(arch))
        .ok_or_else(|| {
            let packaged: Vec<_> = ServerDistro::iter().map(|d| d.name()).collect();
            StepError::new(
                InstallFailure::PostgresqlNotReady,
                format!(
                    "the folder has PostgreSQL for {}, and this server runs {}",
                    packaged.join(", "),
                    release.unwrap_or("another OS")
                ),
            )
        })
}

/// Stops the install when the copied folder has no `name`.
pub(super) fn require_file(folder: &std::path::Path, name: &str) -> Result<(), StepError> {
    if folder.join(name).is_file() {
        return Ok(());
    }
    Err(StepError::new(
        InstallFailure::FolderMismatch,
        format!(
            "{} has no {name}. Nothing was changed. Run the download command from the Scanopy \
             setup again, and copy the whole folder over.",
            folder.display()
        ),
    ))
}

/// `$ID $VERSION_ID` from the text of `/etc/os-release`.
pub(super) fn os_release_id(text: &str) -> Option<String> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(|value| value.trim().trim_matches('"').to_string())
    };
    Some(format!("{} {}", field("ID")?, field("VERSION_ID")?))
}

/// The passwords the setup asks for, which stay off Scanopy Cloud, are on the command.
pub(super) struct CheckSecrets;

#[async_trait]
impl InstallStep<ServerInstall> for CheckSecrets {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking the command carries the passwords the setup needs"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        let fetched = settings.fetched()?;
        missing_secret(&fetched.settings, &settings.args).map_or(Ok(()), |flag| {
            Err(StepError::new(
                InstallFailure::CommandInvalid,
                format!("the setup needs {flag}"),
            ))
        })
    }
}

/// The flag the setup needs and the command lacks, if any.
pub(super) fn missing_secret(
    settings: &ServerInstallSettings,
    args: &ServerInstallArgs,
) -> Option<&'static str> {
    if settings.external_database.is_some() && args.database_password.is_none() {
        return Some("--database-password");
    }
    if settings.smtp_relay.is_some()
        && settings.smtp_username.is_some()
        && args.smtp_password.is_none()
    {
        return Some("--smtp-password");
    }
    None
}

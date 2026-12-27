//! Server-side assembly of the self-hosted server install command, the counterpart of the daemon's
//! `daemons::impl::install_artifacts`.
//!
//! Cloud builds the command so the app, the emailed copy and the docs agree on one format. The
//! builder is pure: it mints and stores nothing. The license key is emitted as
//! [`LICENSE_KEY_PLACEHOLDER`], which the app fills from the key it already shows and the email
//! handler fills from the org's current key. The database password is generated on the host when
//! the command runs, so it never passes through Cloud.
//!
//! The env file is written only through [`ServerCli::install_env_pairs`], the server's own flag
//! table, so the command can't set a variable the server doesn't read.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::server::config::ServerCli;
use crate::server::daemons::r#impl::install_artifacts::{
    CliSource, DAEMON_BUNDLE_FOLDER, DownloadSource, ShellCommands, UNIX_CLI, WINDOWS_CLI,
};
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

/// Stands in for the license key in a built command.
pub const LICENSE_KEY_PLACEHOLDER: &str = "<LICENSE_KEY>";
/// Stands in for the SMTP password, which the reader fills in by hand.
pub const SMTP_PASSWORD_PLACEHOLDER: &str = "<SMTP_PASSWORD>";
/// Stands in for an existing database's password, percent-encoded, inside its URL.
pub const DATABASE_PASSWORD_PLACEHOLDER: &str = "<DATABASE_PASSWORD>";

pub const COMPOSE_FILE: &str = "docker-compose.commercial.yml";
const COMPOSE_SCARF_URL: &str = "https://get.scanopy.net/docker-compose.commercial.yml";
const COMPOSE_GITHUB_URL: &str = "https://raw.githubusercontent.com/scanopy/scanopy/refs/heads/main/docker-compose.commercial.yml";
const BINARY_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-server-linux";
const BINARY_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-server-linux";
/// The compose profile that runs the integrated daemon. Off unless `.env` names it.
pub(crate) const DAEMON_PROFILE: &str = "integrated-daemon";
/// Where the server reaches the integrated daemon: from its container, and on the host.
const COMPOSE_DAEMON_URL: &str = "http://host.docker.internal:60073";
const NATIVE_DAEMON_URL: &str = "http://127.0.0.1:60073";
/// The name and selector the integrated daemon's install command gives it. The server renames it once
/// provisioned, so the installer finds it by its port instead (see `installer::daemon::integrated_daemon`).
macro_rules! integrated_daemon_name {
    () => {
        "scanopy-integrated-daemon"
    };
}
/// The selector the server install's daemon command passes as `--instance`, which a re-run of the
/// install resolves to the existing integrated daemon.
pub const INTEGRATED_DAEMON_SELECTOR: &str = integrated_daemon_name!();
/// Installs the daemon binary at `$1` as a systemd service that waits for the server to provision
/// it, on the port the server dials. The command carries no API key, so `--name` names the daemon
/// and `--instance` says it is the server's own. Without `--instance` the command would change the
/// only daemon on the host, which can be another server's, or stop when there are several.
pub(crate) const NATIVE_DAEMON_INSTALL: &str = concat!(
    "--server-url http://127.0.0.1:60072 --daemon-port 60073 --name ",
    integrated_daemon_name!(),
    " --instance ",
    integrated_daemon_name!()
);
/// The compose file reads the database password from this variable. It is a compose variable, not
/// a server setting, so it has no `ServerConfig` field.
pub(crate) const POSTGRES_PASSWORD_VAR: &str = "POSTGRES_PASSWORD";
/// The project name the server's compose file sets.
pub(crate) const COMPOSE_PROJECT: &str = "scanopy";
/// Set to 0 to run the compose file without its PostgreSQL, for a server on an existing database.
const POSTGRES_REPLICAS_VAR: &str = "POSTGRES_REPLICAS";
const NATIVE_ENV_FILE: &str = "/etc/scanopy/server.env";
/// The native install's database URL.
fn native_database_url(password: &str) -> String {
    format!("postgresql://scanopy:{password}@localhost:5432/scanopy")
}
/// Polls the local server every 5 seconds for up to 3 minutes, so the verify line runs once it
/// answers rather than straight after the start command.
const WAIT_FOR_SERVER: &str = r#"api() { exec 3<>/dev/tcp/127.0.0.1/60072 && printf 'GET %s HTTP/1.0\r\nHost: localhost\r\n\r\n' "$1" >&3 && cat <&3; }
for i in $(seq 36); do api /api/health 2>/dev/null | grep -q '"success":true' && break; sleep 5; done"#;
/// Prints the edition and license fields of `/api/config`, which `read` requests with the path put
/// after it. `grep`, because `jq` is missing from a stock Debian, Ubuntu or Docker host.
fn verify_with(read: &str) -> String {
    format!(
        "{read}/api/config | grep -oE '\"(deployment_type|license_status|license_problem)\":(\"[^\"]*\"|null)'"
    )
}

/// The verify line of an install script, after [`WAIT_FOR_SERVER`] has defined `api`.
fn verify_in_script() -> String {
    verify_with("api ")
}

/// The verify command on its own.
pub(crate) fn verify_command() -> String {
    verify_with("curl -s http://localhost:60072")
}

const BINARY_GUIDE: &str = "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial&server-method=binary";

/// The settings the server starts with. Each server setting is named after the `ServerCli` flag
/// it sets, which also names its `SCANOPY_*` variable. Unset settings keep the server's default.
#[derive(Deserialize, Serialize, Debug, Clone, Default, PartialEq, Eq, Hash, ToSchema)]
pub struct ServerInstallSettings {
    /// The address users reach the server at. Invite links, email links and Daemon Poll install
    /// commands are built from it.
    pub public_url: Option<String>,
    /// The UI is served over HTTPS (usually by a reverse proxy), so session cookies are Secure.
    #[serde(default)]
    pub use_secure_session_cookies: bool,
    /// SMTP relay host. Email is off when unset, and the other SMTP settings are then ignored.
    pub smtp_relay: Option<String>,
    /// SMTP port. The server defaults to 465.
    pub smtp_port: Option<u16>,
    /// SMTP username. The command leaves a password placeholder next to it.
    pub smtp_username: Option<String>,
    /// The address emails are sent from.
    pub smtp_email: Option<String>,
    /// Only invited users can sign up.
    #[serde(default)]
    pub disable_registration: bool,
    /// Shown to users who can't create an organization because the server is at its limit.
    pub server_admin_contact_email: Option<String>,
    /// Days to keep topology snapshots. Unset uses the plan's retention window.
    pub snapshot_retention_days_override: Option<u32>,
    /// No release check against GitHub.
    #[serde(default)]
    pub disable_update_check: bool,
    /// No install progress reports to Scanopy Cloud.
    #[serde(default)]
    pub disable_install_reports: bool,
    /// Daemon install commands download from GitHub and ghcr.io instead of get.scanopy.net.
    #[serde(default)]
    pub disable_download_gateway: bool,
    /// The server has no internet access, so the command splits into a download step on a
    /// machine that has it and an install step on the server.
    #[serde(default)]
    pub air_gapped: bool,
    /// Run a daemon on the server's host, which the server provisions for the first site at
    /// signup. On Compose it is the file's `integrated-daemon` profile; on the binary, a daemon
    /// installed as a systemd service.
    #[serde(default)]
    pub integrated_daemon: bool,
    /// The server is for staging, testing or recovery. It takes a non-production slot on the
    /// license key instead of the production one, and shows a banner saying so.
    #[serde(default)]
    pub non_production: bool,
    /// A PostgreSQL database the user already runs. The install then sets up none of its own. The
    /// password stays out of the request: the command carries [`DATABASE_PASSWORD_PLACEHOLDER`].
    #[serde(default)]
    pub external_database: Option<ExternalDatabase>,
    /// The server's operating system, which picks the commands' shell and service manager.
    #[serde(default)]
    pub os: ServerOs,
    /// The install method last picked for this server, so its command can be shown again as it was.
    #[serde(default)]
    pub method: Option<InstallMethod>,
    /// The user chose to invite teammates. Only the setup form reads it, to show the choice again:
    /// a blank `public_url` doesn't say whether it was made. `None` on a setup saved before it was
    /// recorded.
    #[serde(default)]
    pub invites: Option<bool>,
    /// The user chose to run daemons behind NAT, recorded like `invites`.
    #[serde(default)]
    pub daemon_poll: Option<bool>,
}

/// An operating system the server is installed on.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
    strum::VariantNames,
)]
#[serde(rename_all = "snake_case")]
pub enum ServerOs {
    /// bash, with systemd and apt for the binary.
    #[default]
    Linux,
    /// PowerShell run as Administrator, with the binary installed as a Windows service. No
    /// Docker Compose: Docker Desktop starts containers only once a user signs in, so a rebooted
    /// server would stay down until someone does.
    Windows,
}

/// An existing PostgreSQL database for the server, without its password.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq, Hash, ToSchema)]
pub struct ExternalDatabase {
    /// Hostname or IPv4 address of the PostgreSQL server.
    pub host: String,
    /// PostgreSQL's default, 5432, when unset.
    pub port: Option<u16>,
    /// The database the server uses.
    pub name: String,
    /// The PostgreSQL user the server connects as.
    pub username: String,
}

impl ExternalDatabase {
    /// The server's database URL, with the password as a placeholder.
    fn url(&self) -> String {
        format!(
            "postgresql://{}:{DATABASE_PASSWORD_PLACEHOLDER}@{}:{}/{}",
            self.username,
            self.host,
            self.port.unwrap_or(5432),
            self.name
        )
    }
}

/// A CPU architecture the server is published for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, strum::EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum ServerArch {
    Amd64,
    Arm64,
}

impl ServerArch {
    /// The release asset holding every image the compose file names, for this architecture.
    pub fn compose_images_asset(self) -> String {
        format!("scanopy-compose-images-{}.tar", self.slug())
    }

    /// The release asset holding the Linux server binary for this architecture.
    pub fn server_asset(self) -> String {
        format!("scanopy-server-linux-{}", self.slug())
    }

    /// The release asset holding the Linux `scanopy` CLI for this architecture.
    pub fn cli_asset(self) -> String {
        format!("scanopy-linux-{}", self.slug())
    }

    /// The architecture this binary was built for, or `None` for one Scanopy doesn't publish.
    pub fn current() -> Option<Self> {
        use strum::IntoEnumIterator;
        Self::iter().find(|arch| arch.uname() == std::env::consts::ARCH)
    }

    /// The suffix of the published binary and the Docker platform.
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }

    /// What `uname -m`, and Rust's `std::env::consts::ARCH`, print on a host with this architecture.
    pub(crate) fn uname(self) -> &'static str {
        match self {
            Self::Amd64 => "x86_64",
            Self::Arm64 => "aarch64",
        }
    }
}

/// A Debian or Ubuntu release an air-gapped binary install brings PostgreSQL's packages for. On any
/// other Linux, the user installs PostgreSQL first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumIter, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum ServerDistro {
    Debian12,
    Debian13,
    Ubuntu2204,
    Ubuntu2404,
}

/// What PostgreSQL's packages for a release are downloaded from.
struct PackageSource {
    /// The Docker image the packages are downloaded in.
    image: &'static str,
    /// The release's apt sources for one architecture.
    apt_sources: Vec<String>,
}

impl ServerDistro {
    /// `$ID $VERSION_ID` from the release's `/etc/os-release`.
    fn os_release(self) -> &'static str {
        match self {
            Self::Debian12 => "debian 12",
            Self::Debian13 => "debian 13",
            Self::Ubuntu2204 => "ubuntu 22.04",
            Self::Ubuntu2404 => "ubuntu 24.04",
        }
    }

    /// The release a host runs, from its `$ID $VERSION_ID`, or `None` for one without packages.
    pub fn from_os_release(os_release: &str) -> Option<Self> {
        use strum::IntoEnumIterator;
        Self::iter().find(|distro| distro.os_release() == os_release)
    }

    /// The release asset holding PostgreSQL's packages for this release on `arch`. The install's
    /// script builds the same name from the host's `/etc/os-release` and `uname -m`.
    pub fn postgresql_asset(self, arch: ServerArch) -> String {
        format!(
            "scanopy-postgresql-{}-{}.tar",
            self.os_release().replace([' ', '.'], ""),
            arch.slug()
        )
    }

    /// Where PostgreSQL's packages for this release on `arch` are downloaded from.
    fn package_source(self, arch: ServerArch) -> PackageSource {
        let (image, codename) = match self {
            Self::Debian12 => ("debian:12", "bookworm"),
            Self::Debian13 => ("debian:13", "trixie"),
            Self::Ubuntu2204 => ("ubuntu:22.04", "jammy"),
            Self::Ubuntu2404 => ("ubuntu:24.04", "noble"),
        };
        // Debian serves every architecture from one mirror. Ubuntu serves amd64 from its archive
        // and every other architecture from its ports mirror.
        let (main, security) = match (self, arch) {
            (Self::Debian12 | Self::Debian13, _) => (
                "http://deb.debian.org/debian",
                format!("http://deb.debian.org/debian-security {codename}-security"),
            ),
            (_, ServerArch::Amd64) => (
                "http://archive.ubuntu.com/ubuntu",
                format!("http://security.ubuntu.com/ubuntu {codename}-security"),
            ),
            (_, ServerArch::Arm64) => (
                "http://ports.ubuntu.com/ubuntu-ports",
                format!("http://ports.ubuntu.com/ubuntu-ports {codename}-security"),
            ),
        };
        PackageSource {
            image,
            apt_sources: vec![
                format!("deb {main} {codename} main"),
                format!("deb {main} {codename}-updates main"),
                format!("deb {security} main"),
            ],
        }
    }
}

impl HasId for ServerDistro {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for ServerDistro {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Server
    }
}

impl TypeMetadataProvider for ServerDistro {
    fn name(&self) -> &'static str {
        match self {
            Self::Debian12 => "Debian 12",
            Self::Debian13 => "Debian 13",
            Self::Ubuntu2204 => "Ubuntu 22.04",
            Self::Ubuntu2404 => "Ubuntu 24.04",
        }
    }
}

/// How a server or a daemon is installed.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum InstallMethod {
    /// Docker Compose. A server runs the commercial compose file.
    Compose,
    /// The binary as a service. A server installs under systemd with PostgreSQL from the
    /// distribution on Linux, or as a Windows service with PostgreSQL from its Windows installer.
    Binary,
}

impl InstallMethod {
    /// A daemon's method, from the `docker` flag its install requests carry.
    pub fn from_docker(docker: bool) -> Self {
        if docker { Self::Compose } else { Self::Binary }
    }
}

/// One method's command. An air-gapped install has a download step to run first.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallCommand {
    /// Air-gapped only: run on a machine with internet access, then copy the `scanopy` directory
    /// it creates to the server.
    pub prepare: Option<String>,
    /// Air-gapped only: run on the machine that ran `prepare` once the folder is copied, since the
    /// folder holds the license key.
    pub remove_download: Option<String>,
    /// Run on the server.
    pub install: String,
    /// `install` with the CLI from npm in place of its install script. Online only.
    pub npm: Option<String>,
    /// What the server needs before `install` runs.
    pub install_requires: Vec<InstallRequirement>,
}

impl ServerInstallCommand {
    /// The steps the setup shows for this command, in its order, with `key` in every command that
    /// names it: the install, and an air-gapped download, which fetches the setup with it. The email
    /// sends these. `None` when `cli` has no command.
    pub fn steps(
        &self,
        key: &str,
        cli: CliSource,
    ) -> Option<crate::server::email::messages::install_command::InstallSteps<'_>> {
        let install = match cli {
            CliSource::Npm => self.npm.as_deref()?,
            CliSource::Script => &self.install,
        };
        let with_key = |text: &str| text.replace(LICENSE_KEY_PLACEHOLDER, key);
        Some(
            crate::server::email::messages::install_command::InstallSteps {
                install_requires: &self.install_requires,
                download: self.prepare.as_deref().map(with_key),
                remove_download: self.remove_download.clone(),
                install: with_key(install),
                cli,
            },
        )
    }

    /// The command for `method`, with what the server needs before it runs.
    fn new(
        settings: &ServerInstallSettings,
        method: InstallMethod,
        prepare: Option<String>,
        install: String,
    ) -> Self {
        let install_requires = settings.install_requirements(method);
        Self {
            prepare,
            remove_download: None,
            install,
            npm: None,
            install_requires,
        }
    }
}

impl ServerInstallSettings {
    /// What the server needs before its install runs, for `method`. A download needs nothing: every
    /// file it saves is a release asset.
    fn install_requirements(&self, method: InstallMethod) -> Vec<InstallRequirement> {
        match method {
            InstallMethod::Compose => vec![InstallRequirement {
                prerequisite: InstallPrerequisite::DockerCompose,
                purpose: InstallPurpose::ServerContainers,
            }],
            // An online install gets PostgreSQL from apt, and Windows from its installer.
            InstallMethod::Binary
                if self.air_gapped
                    && self.os == ServerOs::Linux
                    && self.external_database.is_none() =>
            {
                vec![InstallRequirement {
                    prerequisite: InstallPrerequisite::Postgresql,
                    purpose: InstallPurpose::ServerDatabase,
                }]
            }
            InstallMethod::Binary => Vec::new(),
        }
    }

    /// The release assets an air-gapped Linux download fetches for `method` beyond the daemon
    /// bundle, under their release names. They cover every architecture, and every release
    /// PostgreSQL is packaged for, so the folder installs on any server and the install picks by
    /// its host. The Windows server is one build, which its script downloads.
    pub fn air_gapped_assets(&self, method: InstallMethod) -> Vec<String> {
        use strum::IntoEnumIterator;
        if self.os == ServerOs::Windows {
            return Vec::new();
        }
        ServerArch::iter()
            .flat_map(|arch| {
                let mut assets = vec![arch.cli_asset()];
                match method {
                    InstallMethod::Compose => assets.push(arch.compose_images_asset()),
                    InstallMethod::Binary => {
                        assets.push(arch.server_asset());
                        if self.external_database.is_none() {
                            assets.extend(ServerDistro::iter().map(|d| d.postgresql_asset(arch)));
                        }
                    }
                }
                assets
            })
            .collect()
    }
}

/// The ready-to-paste install command for each method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallArtifacts {
    /// Docker Compose install command. `None` on Windows, which offers no Compose install.
    pub compose: Option<ServerInstallCommand>,
    /// Binary install command: bash for Debian and Ubuntu with PostgreSQL and systemd, or
    /// PowerShell for Windows with PostgreSQL and Windows services.
    pub binary: ServerInstallCommand,
}

impl ServerInstallArtifacts {
    /// The method's command, or `None` when the server's OS doesn't offer the method.
    pub fn command(&self, method: InstallMethod) -> Option<&ServerInstallCommand> {
        match method {
            InstallMethod::Compose => self.compose.as_ref(),
            InstallMethod::Binary => Some(&self.binary),
        }
    }
}

/// A value goes into an unquoted heredoc, where `$`, backticks and backslashes expand and a
/// newline ends the line, or into a PowerShell double-quoted here-string, where `$` and backticks
/// expand, and then into an env file, where quotes and spaces change its meaning.
/// This allows only characters that read the same in all of them.
fn is_plain(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~:/?#[]@!&()*+,;=%".contains(c))
}

impl ServerInstallSettings {
    /// Refuses a setting the command can't carry as typed.
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.os == ServerOs::Windows && self.method == Some(InstallMethod::Compose) {
            crate::bail_validation!(
                "Docker Compose installs run on Linux. Use the binary method on Windows"
            );
        }
        if let Some(public_url) = &self.public_url {
            let scheme = url::Url::parse(public_url)
                .ok()
                .map(|url| url.scheme().to_string());
            if !matches!(scheme.as_deref(), Some("http" | "https")) || !is_plain(public_url) {
                crate::bail_validation!(
                    "public_url must be an http or https address, such as http://scanopy.example.com:60072"
                );
            }
        }
        for (field, value) in [
            ("smtp_relay", &self.smtp_relay),
            ("smtp_username", &self.smtp_username),
            ("smtp_email", &self.smtp_email),
            (
                "server_admin_contact_email",
                &self.server_admin_contact_email,
            ),
        ] {
            if value.as_deref().is_some_and(|v| !is_plain(v)) {
                crate::bail_validation!(
                    "{field} contains a character the install command can't carry"
                );
            }
        }
        if let Some(database) = &self.external_database {
            // Each part sits inside a URL as typed, so only characters a URL reads literally.
            let host_ok = !database.host.is_empty()
                && database
                    .host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
            if !host_ok {
                crate::bail_validation!(
                    "external_database.host must be a hostname or IPv4 address"
                );
            }
            for (field, value) in [
                ("external_database.name", &database.name),
                ("external_database.username", &database.username),
            ] {
                if value.is_empty()
                    || !value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                {
                    crate::bail_validation!(
                        "{field} may hold only letters, digits, periods, hyphens and underscores"
                    );
                }
            }
        }
        Ok(())
    }
}

/// The server flags these settings set, with the key and SMTP password as placeholders.
impl From<&ServerInstallSettings> for ServerCli {
    fn from(settings: &ServerInstallSettings) -> Self {
        let smtp = settings.smtp_relay.is_some();
        ServerCli {
            license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
            database_url: settings
                .external_database
                .as_ref()
                .map(ExternalDatabase::url),
            public_url: settings.public_url.clone(),
            use_secure_session_cookies: settings.use_secure_session_cookies.then_some(true),
            smtp_relay: settings.smtp_relay.clone(),
            smtp_port: settings.smtp_port.filter(|_| smtp),
            smtp_username: settings.smtp_username.clone().filter(|_| smtp),
            smtp_password: (smtp && settings.smtp_username.is_some())
                .then(|| SMTP_PASSWORD_PLACEHOLDER.to_string()),
            smtp_email: settings.smtp_email.clone().filter(|_| smtp),
            disable_registration: settings.disable_registration.then_some(true),
            server_admin_contact_email: settings.server_admin_contact_email.clone(),
            snapshot_retention_days_override: settings.snapshot_retention_days_override,
            integrated_daemon_url: settings
                .integrated_daemon
                .then(|| COMPOSE_DAEMON_URL.to_string()),
            // An air-gapped server can't reach GitHub, so the release check is off for it whatever
            // the request says. The download gateway stays the request's choice: it picks the
            // internet host only for daemon hosts that have internet access, and the others
            // download from the server's daemon bundle.
            disable_update_check: (settings.disable_update_check || settings.air_gapped)
                .then_some(true),
            // Install reports paused until the Terms of Service update that allows install
            // reports: nothing reports, so the setting isn't rendered. Restore with the reports.
            // An air-gapped server has nowhere to report to.
            // disable_install_reports: (settings.disable_install_reports || settings.air_gapped)
            //     .then_some(true),
            disable_download_gateway: settings.disable_download_gateway.then_some(true),
            non_production: settings.non_production.then_some(true),
            ..Default::default()
        }
    }
}

impl DownloadSource {
    fn server_compose_url(self) -> &'static str {
        match self {
            Self::Scarf => COMPOSE_SCARF_URL,
            Self::Github => COMPOSE_GITHUB_URL,
        }
    }

    fn server_binary_url(self) -> &'static str {
        match self {
            Self::Scarf => BINARY_SCARF_URL,
            Self::Github => BINARY_GITHUB_URL,
        }
    }
}

mod commands;
mod linux;
mod requirements;
mod settings_file;
mod steps;
mod windows;

/// The Windows server binary's release asset, which the air-gapped download saves under the same name.
pub const WINDOWS_SERVER_ASSET: &str = windows::SERVER_EXE;
/// The CLI and the PostgreSQL installer in an air-gapped Windows server's folder.
pub(crate) const WINDOWS_CLI_FILE: &str = windows::CLI_EXE;
pub(crate) const POSTGRES_INSTALLER: &str = windows::POSTGRES_INSTALLER;
/// The PostgreSQL service a Windows install with a local database registers.
pub const WINDOWS_POSTGRES_SERVICE: &str = windows::POSTGRES_SERVICE;
pub use commands::*;
pub(crate) use commands::{
    CREATED_DATABASE, PREVIOUS_INSTANCE_IDS, STEP_PREFIX, in_bash, local_database_password,
    quote_bash, quote_powershell,
};
use linux::*;
pub(crate) use linux::{NEW_SUFFIX, PG_HBA_MARK, postgresql_packages_script};
pub use requirements::*;
pub(crate) use settings_file::InstallerSetting;
pub use settings_file::SettingsFile;
pub(crate) use steps::ScriptStep;
pub(crate) use windows::{
    POSTGRES_SETUP_FILE, VERIFY_COMMAND as WINDOWS_VERIFY_COMMAND, in_powershell,
};

#[cfg(test)]
mod tests;

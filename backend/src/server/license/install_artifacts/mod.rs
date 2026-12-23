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
    DAEMON_BUNDLE_FOLDER, DownloadSource, UNIX_CLI, WINDOWS_CLI,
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

const COMPOSE_FILE: &str = "docker-compose.commercial.yml";
const COMPOSE_SCARF_URL: &str = "https://get.scanopy.net/docker-compose.commercial.yml";
const COMPOSE_GITHUB_URL: &str = "https://raw.githubusercontent.com/scanopy/scanopy/refs/heads/main/docker-compose.commercial.yml";
const BINARY_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-server-linux";
const BINARY_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-server-linux";
const DAEMON_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-daemon-linux";
const DAEMON_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-daemon-linux";
/// The `scanopy` CLI, which an air-gapped server installs with from its copied folder.
const CLI_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-linux";
const CLI_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-linux";
/// The compose profile that runs the integrated daemon. Off unless `.env` names it.
const DAEMON_PROFILE: &str = "COMPOSE_PROFILES=integrated-daemon";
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
/// and `--instance` finds it by that name on a second run, which would otherwise find a daemon
/// already installed and ask whether to add another one.
const NATIVE_DAEMON_INSTALL: &str = concat!(
    "--server-url http://127.0.0.1:60072 --daemon-port 60073 --name ",
    integrated_daemon_name!(),
    " --instance ",
    integrated_daemon_name!()
);
/// The air-gapped compose install carries its images in this file.
pub const IMAGES_ARCHIVE: &str = "scanopy-images.tar";
/// The air-gapped binary install carries PostgreSQL's packages in this file, which it unpacks into
/// `postgresql/`.
pub const POSTGRESQL_ARCHIVE: &str = "postgresql.tar";
/// The compose file reads the database password from this variable. It is a compose variable, not
/// a server setting, so it has no `ServerConfig` field.
const POSTGRES_PASSWORD_VAR: &str = "POSTGRES_PASSWORD";
/// Set to 0 to run the compose file without its PostgreSQL, for a server on an existing database.
const POSTGRES_REPLICAS_VAR: &str = "POSTGRES_REPLICAS";
const NATIVE_ENV_FILE: &str = "/etc/scanopy/server.env";
/// The native install's database URL. `$DB_PASSWORD` expands in the env-file heredoc.
const NATIVE_DATABASE_URL: &str = "postgresql://scanopy:$DB_PASSWORD@localhost:5432/scanopy";
/// A 48-character hex password from the host's random source. `od` and `/dev/urandom` exist on
/// every Linux, unlike `openssl`.
const GENERATE_PASSWORD: &str = "head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \\n'";
/// Polls the local server every 5 seconds for up to 3 minutes, so the verify line runs once it
/// answers rather than straight after the start command.
const WAIT_FOR_SERVER: &str = r#"api() { exec 3<>/dev/tcp/127.0.0.1/60072 && printf 'GET %s HTTP/1.0\r\nHost: localhost\r\n\r\n' "$1" >&3 && cat <&3; }
for i in $(seq 36); do api /api/health 2>/dev/null | grep -q '"success":true' && break; sleep 5; done"#;
/// Prints the edition and license fields of `/api/config`. `grep`, because `jq` is missing from a
/// stock Debian, Ubuntu or Docker host.
const VERIFY_COMMAND: &str = "api /api/config | grep -oE '\"(deployment_type|license_status|license_problem)\":(\"[^\"]*\"|null)'";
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
    /// Air-gapped only: the server's CPU architecture. The download step runs on another machine,
    /// so it fetches the binary and images for this one.
    #[serde(default)]
    pub arch: ServerArch,
    /// Air-gapped binary only: the server's Debian or Ubuntu release, which PostgreSQL's packages
    /// are downloaded for.
    #[serde(default)]
    pub distro: ServerDistro,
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
    strum::VariantNames,
    strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum ServerArch {
    #[default]
    Amd64,
    Arm64,
}

impl ServerArch {
    /// The release asset holding every image the compose file names, for this architecture. The
    /// download saves it in the folder as [`IMAGES_ARCHIVE`].
    pub fn compose_images_asset(self) -> String {
        format!("scanopy-compose-images-{}.tar", self.slug())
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

impl ServerInstallSettings {
    /// Why a folder downloaded for these air-gapped settings can't install on a host whose machine
    /// is `arch` (what `uname -m` prints) running `os_release` (`$ID $VERSION_ID`), or `None` when
    /// it can. The images and binaries are for one architecture, and the binary method's
    /// PostgreSQL packages for one release.
    pub(crate) fn offline_host_mismatch(
        &self,
        method: InstallMethod,
        arch: &str,
        os_release: Option<&str>,
    ) -> Option<String> {
        if self.os == ServerOs::Windows {
            return None;
        }
        let expected = self.arch.uname();
        if arch != expected {
            return Some(format!(
                "this server is {arch} and the folder was downloaded for {expected}. Pick {arch} in the Scanopy setup and run the download again."
            ));
        }
        let packaged = self.packaged_release(method)?;
        (os_release != Some(packaged)).then(|| {
            format!(
                "this server runs {} and the folder's PostgreSQL packages are for {}. Pick this server's release in the Scanopy setup and run the download again.",
                os_release.unwrap_or("an unrecognized release"),
                packaged
            )
        })
    }

    /// The `$ID $VERSION_ID` the server must run, when `method` downloads PostgreSQL's packages
    /// for one release: an air-gapped binary install with a local database on a named release.
    fn packaged_release(&self, method: InstallMethod) -> Option<&'static str> {
        self.distro
            .packaged(self.arch)
            .filter(|_| method == InstallMethod::Binary && self.external_database.is_none())
            .map(|packages| packages.os_release)
    }
}

/// The server's OS for the air-gapped binary install. A Debian or Ubuntu release gets PostgreSQL
/// downloaded with the binary. On any other OS, the user installs PostgreSQL themselves.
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
    strum::VariantNames,
    strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum ServerDistro {
    #[default]
    Debian12,
    Debian13,
    Ubuntu2204,
    Ubuntu2404,
    Other,
}

/// A release PostgreSQL's packages are downloaded for.
struct PackagedRelease {
    /// The Docker image the packages are downloaded in.
    image: &'static str,
    /// `$ID $VERSION_ID` from the release's `/etc/os-release`.
    os_release: &'static str,
    /// The release's apt sources for one architecture.
    apt_sources: Vec<String>,
}

impl ServerDistro {
    /// The release asset holding PostgreSQL's packages for this release on `arch`, or `None` when the
    /// user installs PostgreSQL. The download saves it in the folder as [`POSTGRESQL_ARCHIVE`].
    pub fn postgresql_asset(self, arch: ServerArch) -> Option<String> {
        let slug = match self {
            Self::Debian12 => "debian12",
            Self::Debian13 => "debian13",
            Self::Ubuntu2204 => "ubuntu2204",
            Self::Ubuntu2404 => "ubuntu2404",
            Self::Other => return None,
        };
        Some(format!("scanopy-postgresql-{slug}-{}.tar", arch.slug()))
    }

    /// The release PostgreSQL is downloaded for on `arch`, or `None` when the user installs it.
    fn packaged(self, arch: ServerArch) -> Option<PackagedRelease> {
        let (image, os_release, codename) = match self {
            Self::Debian12 => ("debian:12", "debian 12", "bookworm"),
            Self::Debian13 => ("debian:13", "debian 13", "trixie"),
            Self::Ubuntu2204 => ("ubuntu:22.04", "ubuntu 22.04", "jammy"),
            Self::Ubuntu2404 => ("ubuntu:24.04", "ubuntu 24.04", "noble"),
            Self::Other => return None,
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
        let apt_sources = vec![
            format!("deb {main} {codename} main"),
            format!("deb {main} {codename}-updates main"),
            format!("deb {security} main"),
        ];
        Some(PackagedRelease {
            image,
            os_release,
            apt_sources,
        })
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
    /// What the server needs before `install` runs.
    pub install_requires: Vec<InstallRequirement>,
    /// Air-gapped Linux only: run on the server before the download, so a download for another
    /// architecture is caught before it runs. The install checks the folder again.
    #[serde(default)]
    pub arch_check: Option<HostCheck>,
    /// Air-gapped binary installs that bring PostgreSQL's packages for one release: run on the
    /// server before the download, like `arch_check`. The install checks the release again.
    #[serde(default)]
    pub os_check: Option<HostCheck>,
}

/// A command to run on the server, and what it prints when the server matches the setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct HostCheck {
    /// The command to run on the server.
    pub command: String,
    /// What the command prints on a server that matches the setup.
    pub expected: String,
}

impl ServerInstallCommand {
    /// The steps the setup shows for this command, in its order, with `key` in every command that
    /// names it: the install, and an air-gapped download, which fetches the setup with it. The email
    /// sends these.
    pub fn steps(
        &self,
        key: &str,
    ) -> crate::server::email::messages::install_command::InstallSteps<'_> {
        let with_key = |text: &str| text.replace(LICENSE_KEY_PLACEHOLDER, key);
        crate::server::email::messages::install_command::InstallSteps {
            install_requires: &self.install_requires,
            arch_check: self.arch_check.as_ref(),
            os_check: self.os_check.as_ref(),
            download: self.prepare.as_deref().map(with_key),
            remove_download: self.remove_download.clone(),
            install: with_key(&self.install),
        }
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
            install_requires,
            // The Windows server is one amd64 build, so only Linux picks an architecture.
            arch_check: (settings.air_gapped && settings.os == ServerOs::Linux).then(|| {
                HostCheck {
                    command: "uname -m".to_string(),
                    expected: settings.arch.uname().to_string(),
                }
            }),
            os_check: (settings.air_gapped && settings.os == ServerOs::Linux)
                .then(|| settings.packaged_release(method))
                .flatten()
                .map(|release| HostCheck {
                    command: ". /etc/os-release; echo \"$ID $VERSION_ID\"".to_string(),
                    expected: release.to_string(),
                }),
        }
    }
}

/// Something the user installs before running a command, which the setup shows as its own step.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallPrerequisite {
    /// Docker with the Compose v2 plugin, to run the server's containers. Compose servers run
    /// Linux, so the name, description and guide are Linux's.
    DockerCompose,
}

impl HasId for InstallPrerequisite {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallPrerequisite {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Container
    }
}

impl TypeMetadataProvider for InstallPrerequisite {
    fn name(&self) -> &'static str {
        match self {
            Self::DockerCompose => "Docker Engine with the Compose plugin",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::DockerCompose => {
                "Docker's packages for your Linux distribution include the docker compose command."
            }
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "docs_url": "https://docs.docker.com/engine/install/" })
    }
}

/// What a prerequisite is for in one install, which the setup says before how to get it. The same
/// prerequisite serves different ends in different installs, so the reason goes with the use.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum InstallPurpose {
    /// A Compose install runs the server and its database as containers.
    ServerContainers,
}

impl HasId for InstallPurpose {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for InstallPurpose {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Container
    }
}

impl TypeMetadataProvider for InstallPurpose {
    fn name(&self) -> &'static str {
        match self {
            Self::ServerContainers => "Server containers",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::ServerContainers => "The server and its database run as Compose containers.",
        }
    }
}

/// A prerequisite and what it is for in this install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct InstallRequirement {
    pub prerequisite: InstallPrerequisite,
    pub purpose: InstallPurpose,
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
            InstallMethod::Binary => Vec::new(),
        }
    }

    /// The release assets an air-gapped download fetches for `method` beyond the server and the
    /// daemon bundle, each with the name the install reads it by: the Compose images, or
    /// PostgreSQL's packages for a binary install with its own database.
    pub fn air_gapped_assets(&self, method: InstallMethod) -> Vec<(String, &'static str)> {
        match method {
            InstallMethod::Compose => vec![(self.arch.compose_images_asset(), IMAGES_ARCHIVE)],
            InstallMethod::Binary => self
                .distro
                .postgresql_asset(self.arch)
                .filter(|_| self.external_database.is_none() && self.os == ServerOs::Linux)
                .map(|asset| (asset, POSTGRESQL_ARCHIVE))
                .into_iter()
                .collect(),
        }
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
        if self.os == ServerOs::Windows && self.arch != ServerArch::Amd64 {
            crate::bail_validation!("The Windows server is published for amd64 only");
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

/// `value` for an env file that `os`'s script writes, so that the server reads it as typed. Quoted
/// for Docker Compose, systemd and the Windows service, then escaped for the heredoc or here-string.
fn env_file_value(value: &str, os: ServerOs) -> String {
    let quoted = if is_plain(value) && !value.contains('#') {
        value.to_string()
    } else if value.contains(['\'', '\\']) {
        let escaped = value
            .replace('\\', r"\\")
            .replace('"', r#"\""#)
            .replace('$', r"\$");
        format!("\"{escaped}\"")
    } else {
        format!("'{value}'")
    };
    match os {
        ServerOs::Linux => quoted
            .replace('\\', r"\\")
            .replace('$', r"\$")
            .replace('`', r"\`"),
        ServerOs::Windows => quoted.replace('`', "``").replace('$', "`$"),
    }
}

/// `KEY=value` lines for an env file.
fn env_file(cli: &ServerCli) -> String {
    cli.install_env_pairs()
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\n")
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

    fn daemon_binary_url(self) -> &'static str {
        match self {
            Self::Scarf => DAEMON_SCARF_URL,
            Self::Github => DAEMON_GITHUB_URL,
        }
    }

    fn cli_url(self) -> &'static str {
        match self {
            Self::Scarf => CLI_SCARF_URL,
            Self::Github => CLI_GITHUB_URL,
        }
    }
}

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
    // The server is installed, so it needs nothing new, and its architecture is the one the
    // install checked: the download takes it from the saved setup.
    let to_upgrade = |command: ServerInstallCommand| ServerInstallCommand {
        install: upgrade.clone(),
        install_requires: Vec::new(),
        arch_check: None,
        os_check: None,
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

fn quote_powershell(value: &str) -> String {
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
        license_key: LICENSE_KEY_PLACEHOLDER.to_string(),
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
}

impl ServerInstallValues {
    pub fn placeholders() -> Self {
        Self {
            license_key: LICENSE_KEY_PLACEHOLDER.to_string(),
            smtp_password: None,
            database_password: None,
            instance_id: None,
        }
    }

    /// `cli` with these values in place of the placeholders, for the env file `os`'s script writes.
    fn apply(&self, os: ServerOs, cli: ServerCli) -> ServerCli {
        let encode = |p: &str| urlencoding::encode(p).into_owned();
        ServerCli {
            license_key: Some(self.license_key.clone()),
            smtp_password: cli
                .smtp_password
                .map(|placeholder| match &self.smtp_password {
                    Some(password) => env_file_value(password, os),
                    None => placeholder,
                }),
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
    let binary_env = env_file(
        &values.apply(
            settings.os,
            ServerCli {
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
            },
        ),
    );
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
    let compose_env = env_file(&values.apply(
        settings.os,
        ServerCli {
            license_server_url,
            ..ServerCli::from(settings)
        },
    ));
    let (compose, binary) = if settings.air_gapped {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                Some(compose_prepare(source, settings.arch)),
                compose_offline_install(&compose_env, settings.arch, daemon, local_db),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                Some(binary_prepare(source, settings.arch, daemon)),
                binary_offline_install(
                    &binary_env,
                    settings.arch,
                    settings.distro,
                    daemon,
                    local_db,
                ),
            ),
        )
    } else {
        (
            ServerInstallCommand::new(
                settings,
                InstallMethod::Compose,
                None,
                compose_install(&compose_env, source, daemon, local_db),
            ),
            ServerInstallCommand::new(
                settings,
                InstallMethod::Binary,
                None,
                binary_install(&binary_env, source, daemon, local_db),
            ),
        )
    };
    ServerInstallArtifacts {
        compose: Some(compose.in_bash()),
        binary: binary.in_bash(),
    }
}

/// Ends the heredoc each command's script is passed in. No line of a script reads like it.
const SCRIPT_END: &str = "SCANOPY_SCRIPT";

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

mod linux;
mod windows;

/// The Windows server binary's release asset, which the air-gapped download saves under the same name.
pub const WINDOWS_SERVER_ASSET: &str = windows::SERVER_EXE;
/// The PostgreSQL service a Windows install with a local database registers.
pub const WINDOWS_POSTGRES_SERVICE: &str = windows::POSTGRES_SERVICE;
pub(crate) use linux::postgresql_packages_script;
use linux::*;
pub(crate) use windows::in_powershell;

#[cfg(test)]
mod tests;

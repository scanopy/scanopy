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
    DAEMON_BUNDLE_FOLDER, DownloadSource, daemon_bundle_download,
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
/// The compose profile that runs the integrated daemon. Off unless `.env` names it.
const DAEMON_PROFILE: &str = "COMPOSE_PROFILES=integrated-daemon";
/// Where the server reaches the integrated daemon: from its container, and on the host.
const COMPOSE_DAEMON_URL: &str = "http://host.docker.internal:60073";
const NATIVE_DAEMON_URL: &str = "http://127.0.0.1:60073";
/// Installs the daemon binary at `$1` as a systemd service that waits for the server to provision
/// it, on the port the server dials.
const NATIVE_DAEMON_INSTALL: &str = "--server-url http://127.0.0.1:60072 --daemon-port 60073";
/// The air-gapped compose install carries its images in this file.
const IMAGES_ARCHIVE: &str = "scanopy-images.tar";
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
const WAIT_FOR_SERVER: &str = "for i in $(seq 36); do curl -sf http://localhost:60072/api/health >/dev/null && break; sleep 5; done";
/// Prints the edition and license fields of `/api/config`. `grep`, because `jq` is missing from a
/// stock Debian, Ubuntu or Docker host.
const VERIFY_COMMAND: &str = "curl -s http://localhost:60072/api/config | grep -oE '\"(deployment_type|license_status|license_problem)\":(\"[^\"]*\"|null)'";
const BINARY_GUIDE: &str = "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial&server-method=binary";

/// The settings the server starts with. Each server setting is named after the `ServerCli` flag
/// it sets, which also names its `SCANOPY_*` variable. Unset settings keep the server's default.
#[derive(Deserialize, Serialize, Debug, Clone, Default, ToSchema)]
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
}

/// An existing PostgreSQL database for the server, without its password.
#[derive(Deserialize, Serialize, Debug, Clone, ToSchema)]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServerArch {
    #[default]
    Amd64,
    Arm64,
}

impl ServerArch {
    /// The suffix of the published binary and the Docker platform.
    fn slug(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }

    /// What `uname -m` prints on it.
    fn uname(self) -> &'static str {
        match self {
            Self::Amd64 => "x86_64",
            Self::Arm64 => "aarch64",
        }
    }
}

/// The server's OS for the air-gapped binary install. A Debian or Ubuntu release gets PostgreSQL
/// downloaded with the binary. On any other OS, the user installs PostgreSQL themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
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

/// How the server is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServerInstallMethod {
    /// Docker Compose with the commercial compose file.
    Compose,
    /// The Linux binary under systemd, with PostgreSQL from the distribution.
    Binary,
}

/// One method's command. An air-gapped install has a download step to run first.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallCommand {
    /// Air-gapped only: run on a machine with internet access, then copy the `scanopy` directory
    /// it creates to the server.
    pub prepare: Option<String>,
    /// Run on the server.
    pub install: String,
}

/// The ready-to-paste install command for each method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallArtifacts {
    /// Docker Compose install command.
    pub compose: ServerInstallCommand,
    /// Linux binary install command for Debian and Ubuntu, with PostgreSQL and systemd.
    pub binary: ServerInstallCommand,
}

impl ServerInstallArtifacts {
    pub fn command(&self, method: ServerInstallMethod) -> &ServerInstallCommand {
        match method {
            ServerInstallMethod::Compose => &self.compose,
            ServerInstallMethod::Binary => &self.binary,
        }
    }
}

/// A value goes into an unquoted heredoc, where `$`, backticks and backslashes expand and a
/// newline ends the line, and then into an env file, where quotes and spaces change its meaning.
/// This allows only characters that read the same in both.
fn is_plain(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~:/?#[]@!&()*+,;=%".contains(c))
}

impl ServerInstallSettings {
    /// Refuses a setting the command can't carry as typed.
    pub fn validate(&self) -> anyhow::Result<()> {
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
            disable_download_gateway: settings.disable_download_gateway.then_some(true),
            non_production: settings.non_production.then_some(true),
            ..Default::default()
        }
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
}

/// Builds both install commands from `settings`. Call [`ServerInstallSettings::validate`] first.
pub fn build_server_install_artifacts(
    settings: &ServerInstallSettings,
    source: DownloadSource,
) -> ServerInstallArtifacts {
    build_server_install_artifacts_with_license_server(settings, source, None)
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
    // An air-gapped server never checks in, so its command leaves the address out.
    let license_server_url = license_server_url
        .filter(|_| !settings.air_gapped)
        .map(str::to_string);
    let compose_env = env_file(&ServerCli {
        license_server_url: license_server_url.clone(),
        ..ServerCli::from(settings)
    });
    let binary_env = env_file(&ServerCli {
        license_server_url,
        database_url: Some(
            settings
                .external_database
                .as_ref()
                .map_or_else(|| NATIVE_DATABASE_URL.to_string(), ExternalDatabase::url),
        ),
        integrated_daemon_url: settings
            .integrated_daemon
            .then(|| NATIVE_DAEMON_URL.to_string()),
        ..ServerCli::from(settings)
    });
    let daemon = settings.integrated_daemon;
    let local_db = settings.external_database.is_none();
    let artifacts = if settings.air_gapped {
        ServerInstallArtifacts {
            compose: ServerInstallCommand {
                prepare: Some(compose_prepare(source, settings.arch, daemon)),
                install: compose_offline_install(&compose_env, settings.arch, daemon, local_db),
            },
            binary: ServerInstallCommand {
                prepare: Some(binary_prepare(
                    source,
                    settings.arch,
                    settings.distro,
                    daemon,
                    local_db,
                )),
                install: binary_offline_install(
                    &binary_env,
                    settings.arch,
                    settings.distro,
                    daemon,
                    local_db,
                ),
            },
        }
    } else {
        ServerInstallArtifacts {
            compose: ServerInstallCommand {
                prepare: None,
                install: compose_install(&compose_env, source, daemon, local_db),
            },
            binary: ServerInstallCommand {
                prepare: None,
                install: binary_install(&binary_env, source, daemon, local_db),
            },
        }
    };
    ServerInstallArtifacts {
        compose: artifacts.compose.in_bash(),
        binary: artifacts.binary.in_bash(),
    }
}

/// Writes `.env` and starts the stack. A second run keeps the database password the volume was
/// created with, because PostgreSQL reads it only on the first start. With the integrated daemon,
/// `.env` turns on its profile. On an existing database, `.env` turns the file's PostgreSQL off
/// and the server's database URL points at that database.
fn compose_start(env: &str, up_flags: &str, daemon: bool, local_db: bool) -> String {
    let profile = if daemon {
        format!("\n{DAEMON_PROFILE}")
    } else {
        String::new()
    };
    let (password, database) = if local_db {
        (
            format!(
                "# Generate a database password, or keep the one from an earlier run\nDB_PASSWORD=\"$(sed -n 's/^{POSTGRES_PASSWORD_VAR}=//p' .env 2>/dev/null || true)\"\n[ -n \"$DB_PASSWORD\" ] || DB_PASSWORD=\"$({GENERATE_PASSWORD})\"\n"
            ),
            format!("{POSTGRES_PASSWORD_VAR}=$DB_PASSWORD"),
        )
    } else {
        (String::new(), format!("{POSTGRES_REPLICAS_VAR}=0"))
    };
    format!(
        r#"{password}# Write your settings and license key to .env
cat > .env <<EOF
{env}
{database}{profile}
EOF
chmod 600 .env
# Start Scanopy
docker compose -f {COMPOSE_FILE} up -d{up_flags}
# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
{WAIT_FOR_SERVER}
{VERIFY_COMMAND}"#
    )
}

/// Run in an empty directory, or again in the same one.
fn compose_install(env: &str, source: DownloadSource, daemon: bool, local_db: bool) -> String {
    let compose_url = source.server_compose_url();
    format!(
        "# Download the compose file into a scanopy folder\nmkdir -p scanopy && cd scanopy\ncurl -fsSLO {compose_url}\n{}",
        compose_start(env, "", daemon, local_db)
    )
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
        Self {
            prepare: self.prepare.as_deref().map(in_bash),
            install: in_bash(&self.install),
        }
    }
}

pub(crate) fn in_bash(script: &str) -> String {
    format!(
        "SCANOPY_SCRIPT_FILE=\"$(mktemp)\" && cat > \"$SCANOPY_SCRIPT_FILE\" <<'{SCRIPT_END}'\n# Stop at the first command that fails\nset -e\n{script}\n{SCRIPT_END}\nbash \"$SCANOPY_SCRIPT_FILE\"; rm -f \"$SCANOPY_SCRIPT_FILE\""
    )
}

/// Downloads the compose file and saves every image it names into one archive, for the server's
/// architecture rather than this machine's. Compose refuses to read the file without a license key
/// set, though nothing here uses it.
fn compose_prepare(source: DownloadSource, arch: ServerArch, daemon: bool) -> String {
    let compose_url = source.server_compose_url();
    let platform = arch.slug();
    let profile = if daemon {
        format!("\n# Include the integrated daemon's image\nexport {DAEMON_PROFILE}")
    } else {
        String::new()
    };
    format!(
        r#"# Download the compose file into a scanopy folder
mkdir -p scanopy && cd scanopy
curl -fsSLO {compose_url}
# Pull the {platform} images and save them to {IMAGES_ARCHIVE}. Compose reads the file only
# with a license key set, and any value works for this step.
export SCANOPY_LICENSE_KEY=unused{profile}
DOCKER_DEFAULT_PLATFORM=linux/{platform} docker compose -f {COMPOSE_FILE} pull
docker save -o {IMAGES_ARCHIVE} $(docker compose -f {COMPOSE_FILE} config --images)
{}
# Copy this scanopy directory to the server, then run the server command inside it."#,
        daemon_bundle()
    )
}

/// Finds the latest release from GitHub's redirect, which needs no API token, into `$TAG`. The
/// server binary and images come from `latest` at the same moment, so the bundle matches the
/// server, and the server reports any mismatch.
const RESOLVE_LATEST_TAG: &str = "# Find the latest release, which the daemon files are downloaded for\nTAG=\"$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/scanopy/scanopy/releases/latest | sed 's#.*/##')\"";

/// Downloads the daemon bundle for the latest release into `daemon-bundle`, for the server to
/// give daemon hosts with no internet access.
fn daemon_bundle() -> String {
    format!("{RESOLVE_LATEST_TAG}\n{}", daemon_bundle_download("$TAG"))
}

/// Stops the offline install when it runs outside the folder the download step created, which
/// holds `marker`. Every later step reads files from that folder.
fn copied_folder_check(marker: &str) -> String {
    format!(
        r#"# Check this runs inside the scanopy folder you copied over
[ -f {marker} ] || {{ echo "Run this inside the scanopy folder you copied over: cd into it, then run the command again."; exit 1; }}"#
    )
}

/// Loads the images the download step saved and starts the stack without pulling.
fn compose_offline_install(env: &str, arch: ServerArch, daemon: bool, local_db: bool) -> String {
    let uname = arch.uname();
    format!(
        r#"{}
# Check the images were downloaded for this server's architecture
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; else
# Load the saved images
docker load -i {IMAGES_ARCHIVE}
{}
fi"#,
        copied_folder_check(COMPOSE_FILE),
        compose_start(env, " --pull never", daemon, local_db)
    )
}

/// Creates the database, writes the env file and a systemd unit, and starts the server. Safe to
/// run again: the role's password is reset to the one written. On an existing database, only the
/// env file and the unit.
fn binary_configure(env: &str, local_db: bool) -> String {
    let database = if local_db {
        local_database()
    } else {
        String::new()
    };
    format!(
        r#"{database}# Write your settings and license key to {NATIVE_ENV_FILE}
sudo tee {NATIVE_ENV_FILE} >/dev/null <<EOF
{env}
EOF
sudo chown scanopy:scanopy {NATIVE_ENV_FILE}
sudo chmod 600 {NATIVE_ENV_FILE}
# Run the server as a systemd service
sudo tee /etc/systemd/system/scanopy-server.service >/dev/null <<'EOF'
[Unit]
Description=Scanopy Server
After=network.target postgresql.service

[Service]
Type=simple
User=scanopy
WorkingDirectory=/opt/scanopy
EnvironmentFile={NATIVE_ENV_FILE}
ExecStart=/opt/scanopy/scanopy-server
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF
sudo systemctl daemon-reload
sudo systemctl enable --now scanopy-server
# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
{WAIT_FOR_SERVER}
{VERIFY_COMMAND}"#
    )
}

/// Starts PostgreSQL and creates the scanopy database and its user, with a generated password.
fn local_database() -> String {
    format!(
        r#"# Start PostgreSQL, then create the scanopy database and its user with a generated password
sudo systemctl enable --now postgresql
DB_PASSWORD="$({GENERATE_PASSWORD})"
# From /, since the postgres user can't open a folder in /root
(cd / && sudo -u postgres psql -v ON_ERROR_STOP=1 -c "DO \$\$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') THEN CREATE ROLE scanopy LOGIN; END IF; END \$\$" -c "ALTER ROLE scanopy PASSWORD '$DB_PASSWORD'")
(cd / && sudo -u postgres createdb --owner=scanopy scanopy 2>/dev/null) || true
"#
    )
}

const BINARY_USER_AND_DIRS: &str = r#"# Create the scanopy user and folders
sudo useradd --system --home /opt/scanopy --shell /usr/sbin/nologin scanopy 2>/dev/null || true
sudo mkdir -p /opt/scanopy /etc/scanopy"#;

/// Debian and Ubuntu: installs PostgreSQL from apt. On an existing database, any Linux with
/// systemd.
fn binary_install(env: &str, source: DownloadSource, daemon: bool, local_db: bool) -> String {
    let binary_url = source.server_binary_url();
    let daemon_url = source.daemon_binary_url();
    let daemon_step = if daemon {
        format!(
            "\n# Install the daemon that scans this host's networks, as a systemd service\ncurl -fsSL -o /tmp/scanopy-daemon \"{daemon_url}-$ARCH\"\nchmod +x /tmp/scanopy-daemon\nsudo /tmp/scanopy-daemon install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let (platform, postgres) = if local_db {
        (
            format!("# Debian or Ubuntu. Other distributions: {BINARY_GUIDE}"),
            "\n# Install PostgreSQL\nsudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql",
        )
    } else {
        (
            "# Any Linux with systemd, on your existing PostgreSQL database".to_string(),
            "",
        )
    };
    format!(
        r#"{platform}
{BINARY_USER_AND_DIRS}
# Download the server binary for this machine's architecture
ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')"
sudo curl -fsSL -o /opt/scanopy/scanopy-server "{binary_url}-$ARCH"
sudo chmod +x /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy{daemon_step}{postgres}
{}"#,
        binary_configure(env, local_db)
    )
}

/// Downloads the server binary for the server's architecture and, on a Debian or Ubuntu release,
/// PostgreSQL's packages for it. The packages come from a container of that release, so this
/// machine can run any OS. The container runs in this machine's own architecture and asks apt for
/// the server's, so no emulation is needed. An empty package status makes apt resolve every
/// dependency for the server's architecture instead of counting the container's own packages. On
/// an existing database, the binary alone.
fn binary_prepare(
    source: DownloadSource,
    arch: ServerArch,
    distro: ServerDistro,
    daemon: bool,
    local_db: bool,
) -> String {
    let binary_url = source.server_binary_url();
    let platform = arch.slug();
    let daemon_download = if daemon {
        format!(
            "\n# Download the integrated daemon\ncurl -fsSL -o scanopy-daemon \"{}-{platform}\"",
            source.daemon_binary_url()
        )
    } else {
        String::new()
    };
    let copy = format!(
        "{}\n# Copy this scanopy directory to the server, then run the server command inside it.",
        daemon_bundle()
    );
    match distro.packaged(arch).filter(|_| local_db) {
        Some(PackagedRelease {
            image, apt_sources, ..
        }) => {
            let sources = apt_sources
                .iter()
                .map(|line| format!("\"{line}\""))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                r#"# Download the server binary and PostgreSQL for {platform} {image} into a scanopy folder
mkdir -p scanopy/postgresql && cd scanopy
curl -fsSL -o scanopy-server "{binary_url}-{platform}"{daemon_download}
# Download PostgreSQL and its dependencies for {platform} {image}, in a container in this machine's own architecture
docker run --rm --platform "linux/$(docker info -f '{{{{.Architecture}}}}' | sed 's/x86_64/amd64/;s/aarch64/arm64/')" -v "$PWD/postgresql:/out" {image} sh -c 'printf "%s\n" {sources} > /tmp/sources.list && mkdir -p /tmp/parts && touch /tmp/status && O="-o APT::Architecture={platform} -o APT::Architectures={platform} -o Dir::State::Status=/tmp/status -o Dir::Etc::SourceList=/tmp/sources.list -o Dir::Etc::SourceParts=/tmp/parts" && apt-get $O update && apt-get $O install -y --download-only postgresql && cp /var/cache/apt/archives/*.deb /out'
{copy}"#
            )
        }
        None => format!(
            r#"# Download the {platform} server binary into a scanopy folder
mkdir -p scanopy && cd scanopy
curl -fsSL -o scanopy-server "{binary_url}-{platform}"{daemon_download}
{copy}"#
        ),
    }
}

/// Installs PostgreSQL from the copied packages, or checks the user installed it, then the copied
/// binary. Stops before changing anything when the server isn't the architecture and release the
/// files were downloaded for. On an existing database, the binary alone.
fn binary_offline_install(
    env: &str,
    arch: ServerArch,
    distro: ServerDistro,
    daemon: bool,
    local_db: bool,
) -> String {
    let uname = arch.uname();
    let daemon_step = if daemon {
        format!(
            "\n# Install the copied daemon, which scans this host's networks, as a systemd service\nchmod +x scanopy-daemon\nsudo ./scanopy-daemon install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let checks = match distro.packaged(arch).filter(|_| local_db) {
        Some(PackagedRelease { os_release, .. }) => format!(
            r#"# Check the files were downloaded for this server's architecture and OS
. /etc/os-release
if [ "$(uname -m)" != "{uname}" ] || [ "$ID $VERSION_ID" != "{os_release}" ]; then echo "This server is $(uname -m) on $PRETTY_NAME. Pick those in the Scanopy setup and run the download again."; else
# Install PostgreSQL from the copied packages, skipping any this server already has so nothing
# installed is upgraded or removed. apt reads only the copied files, as root, since it can't
# reach its usual sources and its _apt user can't read a folder in /root.
PACKAGES=()
for deb in ./postgresql/*.deb; do
  dpkg-query -W -f='${{Status}}' "$(dpkg-deb -f "$deb" Package)" 2>/dev/null | grep -q 'ok installed' || PACKAGES+=("$deb")
done
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -o Dir::Etc::SourceList=/dev/null -o Dir::Etc::SourceParts=/dev/null -o APT::Sandbox::User=root "${{PACKAGES[@]}}""#
        ),
        None if !local_db => format!(
            r#"# Check the binary was downloaded for this server's architecture
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; else"#
        ),
        None => format!(
            r#"# Check the binary was downloaded for this server's architecture, and PostgreSQL is installed
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; elif ! command -v psql >/dev/null; then echo "Install PostgreSQL from your distribution's packages, then run this again: {BINARY_GUIDE}"; else"#
        ),
    };
    format!(
        r#"{}
{checks}
{BINARY_USER_AND_DIRS}
# Install the copied server binary, and the daemon files it gives daemon hosts
sudo install -m 755 scanopy-server /opt/scanopy/scanopy-server
sudo rm -rf /opt/scanopy/{DAEMON_BUNDLE_FOLDER} && sudo cp -r {DAEMON_BUNDLE_FOLDER} /opt/scanopy/
sudo chown -R scanopy:scanopy /opt/scanopy{daemon_step}
{}
fi"#,
        copied_folder_check("scanopy-server"),
        binary_configure(env, local_db)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::config::ServerConfig;
    use std::collections::HashMap;

    fn settings() -> ServerInstallSettings {
        ServerInstallSettings {
            public_url: Some("https://scanopy.example.com".into()),
            use_secure_session_cookies: true,
            smtp_relay: Some("smtp.example.com".into()),
            smtp_port: Some(587),
            smtp_username: Some("scanopy@example.com".into()),
            smtp_email: Some("alerts@example.com".into()),
            disable_registration: true,
            server_admin_contact_email: Some("it@example.com".into()),
            snapshot_retention_days_override: Some(14),
            disable_update_check: true,
            disable_download_gateway: true,
            air_gapped: false,
            arch: ServerArch::Amd64,
            distro: ServerDistro::Debian12,
            integrated_daemon: false,
            non_production: true,
            external_database: None,
        }
    }

    /// The `KEY=value` lines inside the command's `<<EOF` heredoc, with `$DB_PASSWORD` as written.
    fn heredoc_env(command: &str) -> Vec<(String, String)> {
        let start = command
            .find("<<EOF\n")
            .expect("the command writes an env file")
            + "<<EOF\n".len();
        let end = start + command[start..].find("\nEOF").unwrap();
        command[start..end]
            .lines()
            .map(|line| {
                let (key, value) = line.split_once('=').expect("KEY=value");
                (key.to_string(), value.to_string())
            })
            .collect()
    }

    /// Loads an env file the way the running server does: through `ServerConfig::load`, reading
    /// `SCANOPY_*` variables, with no flags. The counterpart of the daemon tests' clap round trip.
    fn load_server_config(env: &[(String, String)]) -> ServerConfig {
        let mut loaded = None;
        figment::Jail::expect_with(|jail| {
            for (key, value) in env {
                jail.set_env(key, value);
            }
            loaded = Some(ServerConfig::load(ServerCli::default()).expect("the server loads"));
            Ok(())
        });
        loaded.unwrap()
    }

    /// Each chosen setting comes back from the server's real config loader, under both methods.
    #[test]
    fn the_server_loads_every_chosen_setting_from_the_env_file() {
        let settings = ServerInstallSettings {
            integrated_daemon: true,
            ..settings()
        };
        let artifacts = build_server_install_artifacts(&settings, DownloadSource::Scarf);
        for (method, daemon_url) in [
            (ServerInstallMethod::Compose, COMPOSE_DAEMON_URL),
            (ServerInstallMethod::Binary, NATIVE_DAEMON_URL),
        ] {
            let env: Vec<_> = heredoc_env(&artifacts.command(method).install)
                .into_iter()
                .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
                .collect();
            let config = load_server_config(&env);
            assert_eq!(config.license_key.as_deref(), Some(LICENSE_KEY_PLACEHOLDER));
            assert_eq!(config.public_url, "https://scanopy.example.com");
            assert!(config.public_url_configured, "{method:?}");
            assert!(config.use_secure_session_cookies);
            assert_eq!(config.smtp_relay.as_deref(), Some("smtp.example.com"));
            assert_eq!(config.smtp_port, Some(587));
            assert_eq!(config.smtp_username.as_deref(), Some("scanopy@example.com"));
            assert_eq!(
                config.smtp_password.as_deref(),
                Some(SMTP_PASSWORD_PLACEHOLDER)
            );
            assert_eq!(config.smtp_email.as_deref(), Some("alerts@example.com"));
            assert!(config.disable_registration);
            assert_eq!(
                config
                    .server_admin_contact_email
                    .as_ref()
                    .map(|email| email.as_str()),
                Some("it@example.com")
            );
            assert_eq!(config.snapshot_retention_days_override, Some(14));
            assert!(config.disable_update_check);
            assert!(config.disable_download_gateway);
            assert_eq!(config.integrated_daemon_url.as_deref(), Some(daemon_url));
            assert!(config.non_production, "{method:?}");
        }
    }

    /// An air-gapped server skips release checks and the download gateway even when the request
    /// leaves both unchecked.
    #[test]
    fn an_air_gapped_server_always_skips_release_checks() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                ..ServerInstallSettings::default()
            },
            DownloadSource::Scarf,
        );
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let env: Vec<_> = heredoc_env(&artifacts.command(method).install)
                .into_iter()
                .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
                .collect();
            let config = load_server_config(&env);
            assert!(config.disable_update_check, "{method:?}");
            // Daemon hosts with no internet use the bundle, so the gateway is the request's call.
            assert!(!config.disable_download_gateway, "{method:?}");
        }
    }

    /// The air-gapped download fetches the daemon bundle into the folder the server reads it
    /// from: next to the compose file, or copied to the binary's working directory.
    #[test]
    fn an_air_gapped_server_gets_the_daemon_bundle() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let prepare = artifacts.command(method).prepare.clone().unwrap();
            let tag = prepare.find("TAG=").expect("the latest tag is resolved");
            let bundle = prepare
                .find(&daemon_bundle_download("$TAG"))
                .expect("the bundle is downloaded for that tag");
            assert!(tag < bundle, "{method:?}");
        }
        let compose = include_str!("../../../../docker-compose.commercial.yml");
        assert!(compose.contains(&format!(
            "./{DAEMON_BUNDLE_FOLDER}:/app/{DAEMON_BUNDLE_FOLDER}"
        )));
        assert!(
            artifacts
                .binary
                .install
                .contains(&format!("sudo cp -r {DAEMON_BUNDLE_FOLDER} /opt/scanopy/"))
        );
    }

    /// With no features chosen the server keeps its defaults, including the localhost address,
    /// and knows the address was never set.
    #[test]
    fn a_server_with_nothing_chosen_keeps_its_defaults() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings::default(),
            DownloadSource::Scarf,
        );
        let env: Vec<_> = heredoc_env(&artifacts.compose.install)
            .into_iter()
            .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
            .collect();
        let config = load_server_config(&env);
        let defaults = ServerConfig::default();
        assert_eq!(config.public_url, defaults.public_url);
        assert!(!config.public_url_configured);
        assert!(!config.use_secure_session_cookies);
        assert_eq!(config.smtp_relay, None);
        assert!(!config.disable_registration);
        assert!(!config.non_production);
    }

    /// The compose command's database password reaches the server only if the compose file reads
    /// the variable the command writes, and the native one only through the database URL.
    #[test]
    fn the_database_password_reaches_the_server_on_both_methods() {
        let compose = include_str!("../../../../docker-compose.commercial.yml");
        assert!(compose.contains(&format!("${{{POSTGRES_PASSWORD_VAR}:-")));
        let artifacts = build_server_install_artifacts(&settings(), DownloadSource::Scarf);
        let compose_env: HashMap<_, _> = heredoc_env(&artifacts.compose.install)
            .into_iter()
            .collect();
        assert_eq!(compose_env[POSTGRES_PASSWORD_VAR], "$DB_PASSWORD");
        let binary_env: HashMap<_, _> =
            heredoc_env(&artifacts.binary.install).into_iter().collect();
        assert_eq!(
            binary_env[&crate::server::config::env_var("database_url")],
            NATIVE_DATABASE_URL
        );
    }

    fn existing_database() -> ExternalDatabase {
        ExternalDatabase {
            host: "db.example.com".into(),
            port: None,
            name: "scanopy".into(),
            username: "scanopy_app".into(),
        }
    }

    /// On an existing database, both methods point the server at it and set up no PostgreSQL of
    /// their own, online or air-gapped. The compose file turns its PostgreSQL off only if it reads
    /// the variable the command writes, and takes the server's URL only if `.env` can set it.
    #[test]
    fn an_existing_database_replaces_the_local_one() {
        let compose_file = include_str!("../../../../docker-compose.commercial.yml");
        assert!(compose_file.contains(&format!("replicas: ${{{POSTGRES_REPLICAS_VAR}:-1}}")));
        assert!(compose_file.contains("SCANOPY_DATABASE_URL: ${SCANOPY_DATABASE_URL:-"));
        let url = "postgresql://scanopy_app:<DATABASE_PASSWORD>@db.example.com:5432/scanopy";
        for air_gapped in [false, true] {
            let artifacts = build_server_install_artifacts(
                &ServerInstallSettings {
                    air_gapped,
                    external_database: Some(existing_database()),
                    ..settings()
                },
                DownloadSource::Scarf,
            );
            for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
                let command = artifacts.command(method);
                let env = heredoc_env(&command.install);
                assert!(env.iter().all(|(key, _)| key != POSTGRES_PASSWORD_VAR));
                let server_env: Vec<_> = env
                    .iter()
                    .filter(|(key, _)| key.starts_with("SCANOPY_"))
                    .cloned()
                    .collect();
                assert_eq!(
                    load_server_config(&server_env).database_url,
                    url,
                    "{method:?} air_gapped={air_gapped}"
                );
                let text = all_text(command);
                for local in ["apt-get", "psql", "createdb", "postgresql/", "DB_PASSWORD"] {
                    assert!(
                        !text.contains(local),
                        "{method:?} air_gapped={air_gapped}: {local}"
                    );
                }
            }
            let compose_env: HashMap<_, _> = heredoc_env(&artifacts.compose.install)
                .into_iter()
                .collect();
            assert_eq!(compose_env[POSTGRES_REPLICAS_VAR], "0");
        }
    }

    #[test]
    fn an_existing_database_takes_only_url_safe_parts() {
        for database in [
            ExternalDatabase {
                host: "db example".into(),
                ..existing_database()
            },
            ExternalDatabase {
                host: String::new(),
                ..existing_database()
            },
            ExternalDatabase {
                name: "scan/opy".into(),
                ..existing_database()
            },
            ExternalDatabase {
                username: "me@corp".into(),
                ..existing_database()
            },
        ] {
            let settings = ServerInstallSettings {
                external_database: Some(database.clone()),
                ..ServerInstallSettings::default()
            };
            assert!(settings.validate().is_err(), "{database:?}");
        }
        let settings = ServerInstallSettings {
            external_database: Some(existing_database()),
            ..ServerInstallSettings::default()
        };
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn email_settings_need_a_relay() {
        let no_relay = ServerInstallSettings {
            smtp_username: Some("user".into()),
            smtp_port: Some(587),
            ..Default::default()
        };
        let env = heredoc_env(
            &build_server_install_artifacts(&no_relay, DownloadSource::Scarf)
                .compose
                .install,
        );
        assert!(!env.iter().any(|(key, _)| key.starts_with("SCANOPY_SMTP_")));
    }

    /// The password lines run under the paste wrapper's `set -e`. A first run has no `.env` to
    /// read, and a later run keeps the password the first one wrote.
    #[test]
    fn a_compose_install_generates_a_password_first_and_keeps_it_after() {
        let install = build_server_install_artifacts(&settings(), DownloadSource::Scarf)
            .compose
            .install;
        let start = install.find("# Generate a database password").unwrap();
        let end = install.find("# Write your settings").unwrap();
        let script = format!("set -e\n{}printf %s \"$DB_PASSWORD\"", &install[start..end]);
        let run = |dir: &std::path::Path| {
            let output = std::process::Command::new("/bin/bash")
                .arg("-c")
                .arg(&script)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let dir = tempfile::tempdir().unwrap();
        let generated = run(dir.path());
        assert!(!generated.is_empty());
        std::fs::write(
            dir.path().join(".env"),
            format!("{POSTGRES_PASSWORD_VAR}=kept\n"),
        )
        .unwrap();
        assert_eq!(run(dir.path()), "kept");
    }

    /// Pasted outside the copied folder, the offline install stops before its first step and
    /// says where to run it, and the file it looks for is one the download step creates.
    #[test]
    fn an_air_gapped_install_outside_the_copied_folder_stops_first() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        // Only what the paste wrapper needs is on PATH, so a step after the check fails to
        // find docker, sudo or uname instead of running them.
        let bin = tempfile::tempdir().unwrap();
        for tool in ["bash", "mktemp", "cat", "rm"] {
            let path = ["/usr/bin", "/bin"]
                .iter()
                .map(|dir| std::path::Path::new(dir).join(tool))
                .find(|path| path.exists())
                .unwrap();
            std::os::unix::fs::symlink(path, bin.path().join(tool)).unwrap();
        }
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let command = artifacts.command(method);
            let empty = tempfile::tempdir().unwrap();
            let output = std::process::Command::new("/bin/bash")
                .arg("-c")
                .arg(&command.install)
                .current_dir(empty.path())
                .env_clear()
                .env("PATH", bin.path())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                stdout.trim(),
                "Run this inside the scanopy folder you copied over: cd into it, then run the command again.",
                "{method:?}: {stderr}"
            );
            assert!(stderr.is_empty(), "{method:?} ran a later step: {stderr}");
            let marker = command
                .install
                .lines()
                .find_map(|line| line.strip_prefix("[ -f ")?.split(' ').next())
                .unwrap();
            assert!(
                command
                    .prepare
                    .as_deref()
                    .unwrap()
                    .split_whitespace()
                    .any(|word| word == marker || word.ends_with(&format!("/{marker}"))),
                "{method:?} checks for {marker}, which the download step doesn't create"
            );
        }
    }

    /// The server side of an air-gapped install reaches no network, and finds the files the
    /// download step put in the directory.
    #[test]
    fn an_air_gapped_install_downloads_first_and_installs_offline() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let command = artifacts.command(method);
            let install = &command.install;
            // The wait and verify lines read the local server only.
            let without_verify = install
                .replace(WAIT_FOR_SERVER, "")
                .replace(VERIFY_COMMAND, "");
            for network in [
                "curl",
                "apt-get update",
                "apt-get install -y postgresql",
                "docker compose -f docker-compose.commercial.yml pull",
            ] {
                assert!(
                    !without_verify.contains(network),
                    "{method:?} install runs {network}"
                );
            }
            assert!(command.prepare.as_deref().unwrap().contains("curl"));
        }
        let compose = &artifacts.compose;
        assert!(compose.prepare.as_deref().unwrap().contains(IMAGES_ARCHIVE));
        assert!(
            compose
                .install
                .contains(&format!("docker load -i {IMAGES_ARCHIVE}"))
        );
        assert!(compose.install.contains("--pull never"));
        let binary = &artifacts.binary;
        let prepare = binary.prepare.as_deref().unwrap();
        assert_eq!(
            prepare.matches("scanopy-server-linux").count(),
            1,
            "one server binary download"
        );
        assert!(prepare.contains("--download-only postgresql"));
        // Only the copied files, and only those the server doesn't already have.
        assert!(binary.install.contains("for deb in ./postgresql/*.deb"));
        assert!(binary.install.contains("-o Dir::Etc::SourceList=/dev/null"));
        assert!(binary.install.contains("\"${PACKAGES[@]}\""));
        assert!(binary.install.contains("\nset -e\n"));
    }

    /// A dev or staging Cloud's keys check in with it: the online command tells the server where,
    /// and the air-gapped one, which never checks in, doesn't.
    #[test]
    fn a_non_production_cloud_points_online_servers_at_itself() {
        let url = "http://192.168.65.254:60072";
        let online = build_server_install_artifacts_with_license_server(
            &settings(),
            DownloadSource::Scarf,
            Some(url),
        );
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let env = heredoc_env(&online.command(method).install);
            let config = load_server_config(&env);
            assert_eq!(
                config.license_server_url.as_deref(),
                Some(url),
                "{method:?}"
            );
        }
        let air_gapped = build_server_install_artifacts_with_license_server(
            &ServerInstallSettings {
                air_gapped: true,
                ..settings()
            },
            DownloadSource::Scarf,
            Some(url),
        );
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            assert!(
                !air_gapped.command(method).install.contains(url),
                "{method:?}"
            );
        }
    }

    /// Every step is pasted into whatever shell the machine has, so bash runs it, comments
    /// included, with the terminal left as stdin.
    #[test]
    fn every_step_runs_in_bash_from_any_shell() {
        for air_gapped in [false, true] {
            let artifacts = build_server_install_artifacts(
                &ServerInstallSettings {
                    air_gapped,
                    integrated_daemon: true,
                    ..settings()
                },
                DownloadSource::Scarf,
            );
            for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
                let command = artifacts.command(method);
                for step in command.prepare.iter().chain([&command.install]) {
                    let lines: Vec<_> = step.lines().collect();
                    assert_eq!(
                        lines.first(),
                        Some(
                            &"SCANOPY_SCRIPT_FILE=\"$(mktemp)\" && cat > \"$SCANOPY_SCRIPT_FILE\" <<'SCANOPY_SCRIPT'"
                        )
                    );
                    assert_eq!(
                        lines.last(),
                        Some(&"bash \"$SCANOPY_SCRIPT_FILE\"; rm -f \"$SCANOPY_SCRIPT_FILE\"")
                    );
                    assert_eq!(lines.iter().filter(|line| **line == SCRIPT_END).count(), 1);
                }
            }
        }
    }

    /// The integrated daemon runs only when chosen: the compose profile and the daemon download
    /// appear, and the server is told where to reach it, on both methods and both deployments.
    #[test]
    fn the_integrated_daemon_is_opt_in() {
        for air_gapped in [false, true] {
            let off = build_server_install_artifacts(
                &ServerInstallSettings {
                    air_gapped,
                    ..settings()
                },
                DownloadSource::Scarf,
            );
            let on = build_server_install_artifacts(
                &ServerInstallSettings {
                    air_gapped,
                    integrated_daemon: true,
                    ..settings()
                },
                DownloadSource::Scarf,
            );
            for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
                // The daemon bundle names daemon files whatever the choice; it is for other hosts.
                let off_text = all_text(off.command(method)).replace(&daemon_bundle(), "");
                let on_text = all_text(on.command(method));
                assert!(
                    !off_text.contains("SCANOPY_INTEGRATED_DAEMON_URL"),
                    "{method:?}"
                );
                assert!(!off_text.contains("integrated-daemon"), "{method:?}");
                assert!(!off_text.contains("scanopy-daemon"), "{method:?}");
                assert!(
                    on_text.contains("SCANOPY_INTEGRATED_DAEMON_URL"),
                    "{method:?}"
                );
            }
            let compose = all_text(&on.compose);
            assert!(compose.contains(DAEMON_PROFILE));
            assert!(compose.contains(COMPOSE_DAEMON_URL));
            let binary = all_text(&on.binary);
            assert!(binary.contains(NATIVE_DAEMON_URL));
            assert!(binary.contains(&format!("scanopy-daemon install {NATIVE_DAEMON_INSTALL}")));
            assert!(binary.contains("scanopy-daemon-linux-"));
        }
    }

    fn all_text(command: &ServerInstallCommand) -> String {
        format!(
            "{}\n{}",
            command.prepare.as_deref().unwrap_or(""),
            command.install
        )
    }

    /// On an OS with no packaged PostgreSQL, the download needs no Docker and the server step
    /// stops until the user has installed PostgreSQL.
    #[test]
    fn an_air_gapped_binary_on_another_os_leaves_postgresql_to_the_user() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                distro: ServerDistro::Other,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        let binary = &artifacts.binary;
        let prepare = binary.prepare.as_deref().unwrap();
        assert!(prepare.contains("scanopy-server-linux-amd64\""));
        assert!(!prepare.contains("docker run"), "no PostgreSQL container");
        assert!(binary.install.contains(r#"[ "$(uname -m)" != "x86_64" ]"#));
        assert!(binary.install.contains("! command -v psql"));
        assert!(!binary.install.contains("apt-get"));
        assert!(!binary.install.contains("os-release"));
    }

    /// The download runs on another machine, so it fetches for the server's chosen architecture
    /// and release, and the server step refuses to run on any other.
    #[test]
    fn an_air_gapped_download_is_for_the_chosen_architecture_and_release() {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped: true,
                arch: ServerArch::Arm64,
                distro: ServerDistro::Ubuntu2404,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        let binary_prepare = artifacts.binary.prepare.as_deref().unwrap();
        assert!(binary_prepare.contains("scanopy-server-linux-arm64\""));
        assert!(!binary_prepare.contains("scanopy-server-linux-amd64"));
        // The packages are asked for in the server's architecture, from the mirror that serves it,
        // by a container in the download machine's own architecture.
        assert!(binary_prepare.contains("-o APT::Architecture=arm64"));
        assert!(binary_prepare.contains("deb http://ports.ubuntu.com/ubuntu-ports noble main"));
        assert!(binary_prepare.contains("--platform \"linux/$(docker info"));
        assert!(binary_prepare.contains("ubuntu:24.04"));
        let compose_prepare = artifacts.compose.prepare.as_deref().unwrap();
        assert!(compose_prepare.contains("DOCKER_DEFAULT_PLATFORM=linux/arm64 docker compose"));
        assert!(artifacts.binary.install.contains(
            r#"[ "$(uname -m)" != "aarch64" ] || [ "$ID $VERSION_ID" != "ubuntu 24.04" ]"#
        ));
        assert!(
            artifacts
                .compose
                .install
                .contains(r#"[ "$(uname -m)" != "aarch64" ]"#)
        );
    }

    #[test]
    fn an_online_install_is_one_command() {
        let artifacts = build_server_install_artifacts(&settings(), DownloadSource::Scarf);
        assert!(artifacts.compose.prepare.is_none());
        assert!(artifacts.binary.prepare.is_none());
    }

    #[test]
    fn values_that_would_expand_in_the_heredoc_are_refused() {
        for bad in [
            "http://x/$(id)",
            "http://x/`id`",
            "http://x/\nEOF",
            "not a url",
        ] {
            let settings = ServerInstallSettings {
                public_url: Some(bad.into()),
                ..Default::default()
            };
            assert!(settings.validate().is_err(), "{bad:?} was accepted");
        }
        let mut smtp = settings();
        smtp.smtp_username = Some("user$HOME".into());
        assert!(smtp.validate().is_err());
        let mut contact = settings();
        contact.server_admin_contact_email = Some("it@example.com`id`".into());
        assert!(contact.validate().is_err());
        assert!(settings().validate().is_ok());
        assert!(ServerInstallSettings::default().validate().is_ok());
    }
}

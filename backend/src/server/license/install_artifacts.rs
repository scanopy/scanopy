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
use crate::server::daemons::r#impl::install_artifacts::DownloadSource;

/// Stands in for the license key in a built command.
pub const LICENSE_KEY_PLACEHOLDER: &str = "<LICENSE_KEY>";
/// Stands in for the SMTP password, which the reader fills in by hand.
pub const SMTP_PASSWORD_PLACEHOLDER: &str = "<SMTP_PASSWORD>";

const COMPOSE_FILE: &str = "docker-compose.commercial.yml";
const COMPOSE_SCARF_URL: &str = "https://get.scanopy.net/docker-compose.commercial.yml";
const COMPOSE_GITHUB_URL: &str = "https://raw.githubusercontent.com/scanopy/scanopy/refs/heads/main/docker-compose.commercial.yml";
const BINARY_SCARF_URL: &str = "https://get.scanopy.net/latest/scanopy-server-linux";
const BINARY_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-server-linux";
/// Architectures a server binary is published for, as `uname -m` maps them.
const BINARY_ARCHES: [&str; 2] = ["amd64", "arm64"];
/// The air-gapped compose install carries its images in this file.
const IMAGES_ARCHIVE: &str = "scanopy-images.tar";
/// The compose file reads the database password from this variable. It is a compose variable, not
/// a server setting, so it has no `ServerConfig` field.
const POSTGRES_PASSWORD_VAR: &str = "POSTGRES_PASSWORD";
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
        Ok(())
    }
}

/// The server flags these settings set, with the key and SMTP password as placeholders.
impl From<&ServerInstallSettings> for ServerCli {
    fn from(settings: &ServerInstallSettings) -> Self {
        let smtp = settings.smtp_relay.is_some();
        ServerCli {
            license_key: Some(LICENSE_KEY_PLACEHOLDER.to_string()),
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
            // An air-gapped server reaches neither GitHub nor the download gateway, so both are
            // off for it whatever the request says.
            disable_update_check: (settings.disable_update_check || settings.air_gapped)
                .then_some(true),
            disable_download_gateway: (settings.disable_download_gateway || settings.air_gapped)
                .then_some(true),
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
}

/// Builds both install commands from `settings`. Call [`ServerInstallSettings::validate`] first.
pub fn build_server_install_artifacts(
    settings: &ServerInstallSettings,
    source: DownloadSource,
) -> ServerInstallArtifacts {
    let compose_env = env_file(&ServerCli::from(settings));
    let binary_env = env_file(&ServerCli {
        database_url: Some(NATIVE_DATABASE_URL.to_string()),
        ..ServerCli::from(settings)
    });
    if settings.air_gapped {
        ServerInstallArtifacts {
            compose: ServerInstallCommand {
                prepare: Some(compose_prepare(source)),
                install: compose_offline_install(&compose_env),
            },
            binary: ServerInstallCommand {
                prepare: Some(binary_prepare(source)),
                install: binary_offline_install(&binary_env),
            },
        }
    } else {
        ServerInstallArtifacts {
            compose: ServerInstallCommand {
                prepare: None,
                install: compose_install(&compose_env, source),
            },
            binary: ServerInstallCommand {
                prepare: None,
                install: binary_install(&binary_env, source),
            },
        }
    }
}

/// Writes `.env` and starts the stack. A second run keeps the database password the volume was
/// created with, because PostgreSQL reads it only on the first start.
fn compose_start(env: &str, up_flags: &str) -> String {
    format!(
        r#"# Generate a database password, or keep the one from an earlier run
DB_PASSWORD="$(sed -n 's/^{POSTGRES_PASSWORD_VAR}=//p' .env 2>/dev/null)"
[ -n "$DB_PASSWORD" ] || DB_PASSWORD="$({GENERATE_PASSWORD})"
# Write your settings and license key to .env
cat > .env <<EOF
{env}
{POSTGRES_PASSWORD_VAR}=$DB_PASSWORD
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
fn compose_install(env: &str, source: DownloadSource) -> String {
    let compose_url = source.server_compose_url();
    format!(
        "# Download the compose file into a scanopy folder\nmkdir -p scanopy && cd scanopy\ncurl -fsSLO {compose_url}\n{}",
        compose_start(env, "")
    )
}

/// Downloads the compose file and saves every image it names into one archive. Compose refuses to
/// read the file without a license key set, though nothing here uses it.
fn compose_prepare(source: DownloadSource) -> String {
    let compose_url = source.server_compose_url();
    format!(
        r#"# Download the compose file into a scanopy folder
mkdir -p scanopy && cd scanopy
curl -fsSLO {compose_url}
# Pull the images and save them to {IMAGES_ARCHIVE}. Compose reads the file only with a
# license key set, and any value works for this step.
export SCANOPY_LICENSE_KEY=unused
docker compose -f {COMPOSE_FILE} pull
docker save -o {IMAGES_ARCHIVE} $(docker compose -f {COMPOSE_FILE} config --images)
# Copy this scanopy directory to the server, then run the server command inside it."#
    )
}

/// Loads the images the download step saved and starts the stack without pulling.
fn compose_offline_install(env: &str) -> String {
    format!(
        "# Run inside the scanopy directory you copied over.\n# Load the saved images\ndocker load -i {IMAGES_ARCHIVE}\n{}",
        compose_start(env, " --pull never")
    )
}

/// Creates the database, writes the env file and a systemd unit, and starts the server. Safe to
/// run again: the role's password is reset to the one written.
fn binary_configure(env: &str) -> String {
    format!(
        r#"# Create the scanopy database and its user, with a generated password
DB_PASSWORD="$({GENERATE_PASSWORD})"
sudo -u postgres psql -v ON_ERROR_STOP=1 -c "DO \$\$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') THEN CREATE ROLE scanopy LOGIN; END IF; END \$\$" -c "ALTER ROLE scanopy PASSWORD '$DB_PASSWORD'"
sudo -u postgres createdb --owner=scanopy scanopy 2>/dev/null || true
# Write your settings and license key to {NATIVE_ENV_FILE}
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

const BINARY_USER_AND_DIRS: &str = r#"# Create the scanopy user and folders
ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')"
sudo useradd --system --home /opt/scanopy --shell /usr/sbin/nologin scanopy 2>/dev/null || true
sudo mkdir -p /opt/scanopy /etc/scanopy"#;

/// Debian and Ubuntu: installs PostgreSQL from apt.
fn binary_install(env: &str, source: DownloadSource) -> String {
    let binary_url = source.server_binary_url();
    format!(
        r#"# Debian or Ubuntu. Other distributions: {BINARY_GUIDE}
{BINARY_USER_AND_DIRS}
# Download the server binary
sudo curl -fsSL -o /opt/scanopy/scanopy-server "{binary_url}-$ARCH"
sudo chmod +x /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy
# Install PostgreSQL
sudo apt-get update && sudo apt-get install -y postgresql
{}"#,
        binary_configure(env)
    )
}

/// Downloads the binary for each published architecture, since the server's isn't known here.
fn binary_prepare(source: DownloadSource) -> String {
    let binary_url = source.server_binary_url();
    let downloads = BINARY_ARCHES
        .iter()
        .map(|arch| format!("curl -fsSL -o scanopy-server-linux-{arch} \"{binary_url}-{arch}\""))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "# Download the server binary for each architecture into a scanopy folder\nmkdir -p scanopy && cd scanopy\n{downloads}\n# Copy this scanopy directory to the server, then run the server command inside it."
    )
}

/// Installs the copied binary. PostgreSQL has to come from the host's own packages, so the
/// command stops before changing anything when `psql` is missing.
fn binary_offline_install(env: &str) -> String {
    format!(
        r#"# Run inside the scanopy directory you copied over. Needs PostgreSQL installed: {BINARY_GUIDE}
if ! command -v psql >/dev/null; then echo "Install PostgreSQL from your distribution's packages, then run this again."; else
{BINARY_USER_AND_DIRS}
# Install the copied server binary
sudo install -m 755 "scanopy-server-linux-$ARCH" /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy
{}
fi"#,
        binary_configure(env)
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
        let settings = settings();
        let artifacts = build_server_install_artifacts(&settings, DownloadSource::Scarf);
        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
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
        }
    }

    /// An air-gapped server skips release checks and the download gateway even when the request
    /// leaves both unchecked.
    #[test]
    fn an_air_gapped_server_always_skips_release_checks_and_the_gateway() {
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
            assert!(config.disable_download_gateway, "{method:?}");
        }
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
                "apt-get",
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
        for arch in BINARY_ARCHES {
            let file = format!("scanopy-server-linux-{arch}");
            assert!(binary.prepare.as_deref().unwrap().contains(&file));
        }
        assert!(binary.install.contains("\"scanopy-server-linux-$ARCH\""));
        assert!(binary.install.contains("command -v psql"));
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

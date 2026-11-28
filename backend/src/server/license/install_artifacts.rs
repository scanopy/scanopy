//! Server-side assembly of the self-hosted server install command, the counterpart of the daemon's
//! `daemons::impl::install_artifacts`.
//!
//! Cloud builds the command so the app, the emailed copy and the docs agree on one format. The
//! builder is pure: it mints and stores nothing. The license key is emitted as
//! [`LICENSE_KEY_PLACEHOLDER`], which the app fills from the key it already shows and the email
//! handler fills from the org's current key. The database password is generated on the host when
//! the command runs, so it never passes through Cloud.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::server::config::ServerConfig;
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
/// The compose file reads the database password from this variable. It is a compose variable, not
/// a server setting, so it has no `ServerConfig` field.
const POSTGRES_PASSWORD_VAR: &str = "POSTGRES_PASSWORD";
const NATIVE_ENV_FILE: &str = "/etc/scanopy/server.env";
/// A 48-character hex password from the host's random source. `od` and `/dev/urandom` exist on
/// every Linux, unlike `openssl`.
const GENERATE_PASSWORD: &str = "head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \\n'";
const VERIFY_COMMAND: &str = "curl -s http://localhost:60072/api/config | jq '.data | {deployment_type, license_status, license_problem}'";

/// The settings a server has to start with. Each field is named after the `ServerConfig` field it
/// sets, which also names its `SCANOPY_*` variable.
#[derive(Deserialize, Serialize, Debug, Clone, Default, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
pub struct ServerInstallSettings {
    /// The address users reach the server at, used in invite and password-reset links.
    pub public_url: String,
    /// The UI is served over HTTPS (usually by a reverse proxy), so session cookies are Secure.
    #[serde(default)]
    pub use_secure_session_cookies: bool,
    /// SMTP relay host. Email is off when unset.
    pub smtp_relay: Option<String>,
    /// SMTP port. The server defaults to 465.
    pub smtp_port: Option<u16>,
    /// SMTP username.
    pub smtp_username: Option<String>,
    /// The address emails are sent from.
    pub smtp_email: Option<String>,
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

/// The ready-to-paste install command for each method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallArtifacts {
    /// Docker Compose install command.
    pub compose: String,
    /// Linux binary install command for Debian and Ubuntu, with PostgreSQL and systemd.
    pub binary: String,
}

impl ServerInstallArtifacts {
    pub fn command(&self, method: ServerInstallMethod) -> &str {
        match method {
            ServerInstallMethod::Compose => &self.compose,
            ServerInstallMethod::Binary => &self.binary,
        }
    }
}

/// The `SCANOPY_*` variable that sets the `ServerConfig` field `field`.
fn env_var(field: &str) -> String {
    ServerConfig::docs_fields()
        .into_iter()
        .find(|f| f.id == field)
        .map(|f| f.env_var)
        .unwrap_or_else(|| panic!("`{field}` is not a server setting"))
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
        let scheme = url::Url::parse(&self.public_url)
            .ok()
            .map(|url| url.scheme().to_string());
        if !matches!(scheme.as_deref(), Some("http" | "https")) || !is_plain(&self.public_url) {
            crate::bail_validation!(
                "public_url must be an http or https address, such as http://scanopy.example.com:60072"
            );
        }
        for (field, value) in [
            ("smtp_relay", &self.smtp_relay),
            ("smtp_username", &self.smtp_username),
            ("smtp_email", &self.smtp_email),
        ] {
            if value.as_deref().is_some_and(|v| !is_plain(v)) {
                crate::bail_validation!(
                    "{field} contains a character the install command can't carry"
                );
            }
        }
        Ok(())
    }

    /// `KEY=value` lines for the settings, after the license key and before the database.
    fn env_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("{}={LICENSE_KEY_PLACEHOLDER}", env_var("license_key")),
            format!("{}={}", env_var("public_url"), self.public_url),
        ];
        if self.use_secure_session_cookies {
            lines.push(format!("{}=true", env_var("use_secure_session_cookies")));
        }
        if let Some(relay) = &self.smtp_relay {
            lines.push(format!("{}={relay}", env_var("smtp_relay")));
            if let Some(port) = self.smtp_port {
                lines.push(format!("{}={port}", env_var("smtp_port")));
            }
            if let Some(username) = &self.smtp_username {
                lines.push(format!("{}={username}", env_var("smtp_username")));
                lines.push(format!(
                    "{}={SMTP_PASSWORD_PLACEHOLDER}",
                    env_var("smtp_password")
                ));
            }
            if let Some(email) = &self.smtp_email {
                lines.push(format!("{}={email}", env_var("smtp_email")));
            }
        }
        lines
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

/// Builds both install commands from `settings`. Call [`ServerInstallSettings::validate`] first.
pub fn build_server_install_artifacts(
    settings: &ServerInstallSettings,
    source: DownloadSource,
) -> ServerInstallArtifacts {
    let env = settings.env_lines().join("\n");
    ServerInstallArtifacts {
        compose: compose_command(&env, source),
        binary: binary_command(&env, source),
    }
}

/// Run in an empty directory, or again in the same one: a second run keeps the database password
/// the volume was created with, because PostgreSQL reads it only on the first start.
fn compose_command(env: &str, source: DownloadSource) -> String {
    let compose_url = source.server_compose_url();
    format!(
        r#"mkdir -p scanopy && cd scanopy
curl -fsSLO {compose_url}
DB_PASSWORD="$(sed -n 's/^{POSTGRES_PASSWORD_VAR}=//p' .env 2>/dev/null)"
[ -n "$DB_PASSWORD" ] || DB_PASSWORD="$({GENERATE_PASSWORD})"
cat > .env <<EOF
{env}
{POSTGRES_PASSWORD_VAR}=$DB_PASSWORD
EOF
chmod 600 .env
docker compose -f {COMPOSE_FILE} up -d
# Once the server is up (about a minute), this shows "commercial":
{VERIFY_COMMAND}"#
    )
}

/// Debian and Ubuntu: installs PostgreSQL from apt, creates the database, writes the env file and
/// a systemd unit. Safe to run again: the role's password is reset to the one written.
fn binary_command(env: &str, source: DownloadSource) -> String {
    let binary_url = source.server_binary_url();
    let database_url = env_var("database_url");
    format!(
        r#"# Debian or Ubuntu. Other distributions: https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial&server-method=binary
ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')"
sudo useradd --system --home /opt/scanopy --shell /usr/sbin/nologin scanopy 2>/dev/null || true
sudo mkdir -p /opt/scanopy /etc/scanopy
sudo curl -fsSL -o /opt/scanopy/scanopy-server "{binary_url}-$ARCH"
sudo chmod +x /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy
sudo apt-get update && sudo apt-get install -y postgresql
DB_PASSWORD="$({GENERATE_PASSWORD})"
sudo -u postgres psql -v ON_ERROR_STOP=1 -c "DO \$\$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') THEN CREATE ROLE scanopy LOGIN; END IF; END \$\$" -c "ALTER ROLE scanopy PASSWORD '$DB_PASSWORD'"
sudo -u postgres createdb --owner=scanopy scanopy 2>/dev/null || true
sudo tee {NATIVE_ENV_FILE} >/dev/null <<EOF
{env}
{database_url}=postgresql://scanopy:$DB_PASSWORD@localhost:5432/scanopy
EOF
sudo chown scanopy:scanopy {NATIVE_ENV_FILE}
sudo chmod 600 {NATIVE_ENV_FILE}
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
# Once the server is up, this shows "commercial":
{VERIFY_COMMAND}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn settings() -> ServerInstallSettings {
        ServerInstallSettings {
            public_url: "https://scanopy.example.com".into(),
            use_secure_session_cookies: true,
            smtp_relay: Some("smtp.example.com".into()),
            smtp_port: Some(587),
            smtp_username: Some("scanopy@example.com".into()),
            smtp_email: Some("scanopy@example.com".into()),
        }
    }

    /// The `KEY=value` lines inside the command's `<<EOF` heredoc.
    fn heredoc_env(command: &str) -> HashMap<String, String> {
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

    /// Every server setting the commands write is one the server reads, and each carries the value
    /// it was given. The env var names come from the same field list as the docs reference.
    #[test]
    fn both_commands_write_the_chosen_settings_under_real_server_variables() {
        let settings = settings();
        let artifacts = build_server_install_artifacts(&settings, DownloadSource::Scarf);
        let server_vars: HashMap<String, String> = ServerConfig::docs_fields()
            .into_iter()
            .map(|f| (f.env_var, f.id))
            .collect();

        for method in [ServerInstallMethod::Compose, ServerInstallMethod::Binary] {
            let env = heredoc_env(artifacts.command(method));
            let by_field: HashMap<&str, &str> = env
                .iter()
                .filter(|(key, _)| key.as_str() != POSTGRES_PASSWORD_VAR)
                .map(|(key, value)| {
                    let field = server_vars
                        .get(key)
                        .unwrap_or_else(|| panic!("{method:?}: {key} is not a server setting"));
                    (field.as_str(), value.as_str())
                })
                .collect();
            assert_eq!(by_field["license_key"], LICENSE_KEY_PLACEHOLDER);
            assert_eq!(by_field["public_url"], settings.public_url);
            assert_eq!(by_field["use_secure_session_cookies"], "true");
            assert_eq!(by_field["smtp_relay"], "smtp.example.com");
            assert_eq!(by_field["smtp_port"], "587");
            assert_eq!(by_field["smtp_password"], SMTP_PASSWORD_PLACEHOLDER);
        }
    }

    /// The compose command's database password reaches the server only if the compose file reads
    /// the variable the command writes.
    #[test]
    fn the_compose_file_reads_the_database_password_the_command_writes() {
        let compose = include_str!("../../../../docker-compose.commercial.yml");
        assert!(compose.contains(&format!("${{{POSTGRES_PASSWORD_VAR}:-")));
        let env = heredoc_env(
            &build_server_install_artifacts(&settings(), DownloadSource::Scarf).compose,
        );
        assert_eq!(env[POSTGRES_PASSWORD_VAR], "$DB_PASSWORD");
    }

    #[test]
    fn email_and_tls_lines_appear_only_when_chosen() {
        let plain = ServerInstallSettings {
            public_url: "http://10.0.0.5:60072".into(),
            ..Default::default()
        };
        let env =
            heredoc_env(&build_server_install_artifacts(&plain, DownloadSource::Scarf).compose);
        assert!(!env.contains_key(&env_var("use_secure_session_cookies")));
        assert!(!env.keys().any(|key| key.starts_with("SCANOPY_SMTP_")));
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
                public_url: bad.into(),
                ..Default::default()
            };
            assert!(settings.validate().is_err(), "{bad:?} was accepted");
        }
        let mut smtp = settings();
        smtp.smtp_username = Some("user$HOME".into());
        assert!(smtp.validate().is_err());
        assert!(settings().validate().is_ok());
    }
}

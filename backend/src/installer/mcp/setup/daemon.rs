//! `scanopy_setup_daemon`.

use std::net::IpAddr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, anyhow, bail};
use directories_next::BaseDirs;
use rmcp::schemars::{self, JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use serde_json::{Value, json};
use strum::VariantNames;
use uuid::Uuid;

use super::{key_file, save_until_seen};
use crate::daemon::shared::config::DAEMON_API_KEY_VAR;
use crate::installer::mcp::connection::Server;
use crate::installer::report::SetupTarget;
use crate::server::credentials::r#impl::mapping::IntegrationTarget;
use crate::server::daemons::r#impl::api::{ProvisionDaemonRequest, ProvisionDaemonResponse};
use crate::server::daemons::r#impl::base::{DaemonBase, DaemonMode, DaemonOs};
use crate::server::daemons::r#impl::install_artifacts::{
    API_KEY_PLACEHOLDER, CliSource, DOCKER_INSTALL_DIR, InstallArtifacts, quote_for_shell,
};
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::mcp::tools::id_schema;

pub fn os_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "string", "enum": DaemonOs::VARIANTS })
}

/// Where the daemon uses a credential.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaemonCredential {
    #[schemars(schema_with = "id_schema")]
    pub credential_id: Uuid,
    /// The IP addresses to use it on. 127.0.0.1 alone is the daemon's own host. Leave it out to
    /// try it on every host of the site.
    #[serde(default)]
    pub addresses: Vec<String>,
}

impl DaemonCredential {
    fn target(&self) -> anyhow::Result<IntegrationTarget> {
        let credential_id = self.credential_id;
        let ips = self
            .addresses
            .iter()
            .map(|ip| {
                ip.parse()
                    .with_context(|| format!("{ip} isn't an IP address"))
            })
            .collect::<anyhow::Result<Vec<IpAddr>>>()?;
        Ok(match ips.as_slice() {
            [] => IntegrationTarget::Site { credential_id },
            [ip] if ip.is_loopback() => IntegrationTarget::DaemonHost { credential_id },
            _ => IntegrationTarget::Hosts { credential_id, ips },
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupDaemonArgs {
    /// The site the daemon scans. scanopy_query lists the sites.
    #[schemars(schema_with = "id_schema")]
    pub site_id: Uuid,
    /// The daemon's name, such as the name of its host.
    pub name: String,
    /// The operating system of the daemon's host. Defaults to this machine's. Required with
    /// ssh_host.
    #[serde(default)]
    #[schemars(schema_with = "os_schema")]
    pub os: Option<DaemonOs>,
    /// Install on this machine over SSH, as host or user@host. Leave it out to install on the
    /// machine you run on.
    #[serde(default)]
    pub ssh_host: Option<String>,
    /// Run the daemon in Docker instead of as a system service. Linux only.
    #[serde(default)]
    pub docker: bool,
    #[serde(default)]
    pub credentials: Vec<DaemonCredential>,
    /// Only when the daemon can't reach the Scanopy server but the server can reach the daemon:
    /// the address the server calls, such as https://10.0.4.12:60073.
    #[serde(default)]
    pub server_calls_daemon_at: Option<String>,
    /// Only when a reverse proxy answers HTTPS at server_calls_daemon_at: the port the daemon itself
    /// listens on behind the proxy, such as 60073. Without a proxy, leave it out: the daemon serves
    /// HTTPS at that address itself.
    #[serde(default)]
    pub listen_port: Option<u16>,
    /// A daemon from an earlier call that never connected. Gives it a new key instead of creating
    /// another daemon.
    #[serde(default)]
    #[schemars(schema_with = "id_schema")]
    pub daemon_id: Option<Uuid>,
}

pub async fn set_up(server: Arc<Server>, args: SetupDaemonArgs) -> anyhow::Result<Value> {
    let ssh_host = args.ssh_host.as_deref();
    let os = target_os(args.os, ssh_host)?;
    if args.docker && os != DaemonOs::Linux {
        bail!("A daemon runs in Docker only on Linux. Leave out docker");
    }
    if args.docker && !args.credentials.is_empty() {
        bail!(
            "A daemon in Docker can't read the files on its host that hold a credential's secrets. Leave out docker, or leave out credentials"
        );
    }
    if args.listen_port.is_some() && args.server_calls_daemon_at.is_none() {
        let port = if args.docker {
            "add SCANOPY_DAEMON_PORT to the environment in the compose file without printing the file, since it holds the key, and run docker compose up -d again"
        } else {
            "add --daemon-port to the install command"
        };
        bail!(
            "listen_port is only for a daemon behind a reverse proxy, with server_calls_daemon_at. Leave it out. When the daemon's port is taken on its host, {port}"
        );
    }
    let mode = match args.server_calls_daemon_at {
        Some(_) => DaemonMode::ServerPoll,
        None => DaemonMode::DaemonPoll,
    };
    // The server checks this only for a new daemon, and ignores the port for one it has.
    let url = args.server_calls_daemon_at.as_deref().unwrap_or_default();
    DaemonBase::check_listen_port(mode, url, args.listen_port)?;
    // Checked before the daemon is created: its key is shown once.
    if args.docker && ssh_host.is_none() {
        let file = compose_file()?;
        let own = args.daemon_id.map(compose_marker);
        let is_own = |text: String| own.is_some_and(|own| text.contains(&own));
        if file.exists() && !std::fs::read_to_string(&file).is_ok_and(is_own) {
            bail!(
                "{} is another daemon's compose file. Remove that daemon first, or leave out docker",
                file.display()
            );
        }
    }
    let credentials = args
        .credentials
        .iter()
        .map(DaemonCredential::target)
        .collect::<anyhow::Result<Vec<_>>>()?;

    let request = ProvisionDaemonRequest {
        name: Some(args.name),
        site_id: Some(args.site_id),
        mode,
        url: args.server_calls_daemon_at,
        listen_port: args.listen_port,
        seed_credential_refs: credentials,
        os: Some(os),
        daemon_id: args.daemon_id,
    };
    let created: ProvisionDaemonResponse = server
        .api(ToolRoute::ProvisionDaemon, None, &[], Some(&json!(request)))
        .await?;
    let id = created.daemon.id;
    let key = created.daemon_api_key;

    let install = async {
        let query = [("purpose", "install".to_string())];
        let artifacts: InstallArtifacts = server
            .api(ToolRoute::DaemonInstallCommand, Some(id), &query, None)
            .await?;
        if args.docker {
            let compose = artifacts.docker.compose;
            compose_command(server.clone(), id, &key, compose, ssh_host).await
        } else {
            let command = artifacts.command(os, false, CliSource::Script);
            service_command(server.clone(), id, &key, command, ssh_host).await
        }
    };
    let command = install.await.with_context(|| {
        format!(
            "The daemon was created but has no install command. Call this again with daemon_id {id}"
        )
    })?;
    Ok(json!({
        "daemon_id": id,
        "needs": key_file::needs(ssh_host, args.docker),
        "command": command,
        "runs_on": ssh_host.unwrap_or("this machine"),
        "next": format!("Run the command. Then call scanopy_get for daemon {id} until last_seen has a value: the daemon is connected and its first scan starts. {}", super::WHAT_ELSE),
    }))
}

/// Gives a daemon a new key and returns the command that installs it on the daemon's host.
pub async fn replace_key(
    server: Arc<Server>,
    id: Uuid,
    os: Option<DaemonOs>,
    ssh_host: Option<&str>,
    docker: bool,
) -> anyhow::Result<Value> {
    let os = target_os(os, ssh_host)?;
    let daemon: Value = server.api(ToolRoute::Daemon, Some(id), &[], None).await?;
    let own_key: Option<Uuid> = serde_json::from_value(daemon["api_key_id"].clone())?;
    let query = [("purpose", "rekey".to_string())];
    let artifacts: InstallArtifacts = server
        .api(ToolRoute::DaemonInstallCommand, Some(id), &query, None)
        .await?;
    let command = artifacts.command(os, false, CliSource::Script);
    // The old key of a daemon with its own stops working at once, so what this machine can check comes
    // first. Over SSH the command checks the compose file, and can run again within the hour.
    let compose = match (docker, ssh_host) {
        (true, None) => {
            let file = compose_file()?;
            let compose = std::fs::read_to_string(&file).with_context(|| {
                format!("Can't read the daemon's compose file {}", file.display())
            })?;
            with_key(&compose, id, "")?;
            Some((file, compose))
        }
        (true, Some(_)) => None,
        (false, _) => {
            read_key_from(command, Path::new("key"), ssh_host)?;
            None
        }
    };
    let key = match own_key {
        Some(own_key) => {
            server
                .api(ToolRoute::RotateDaemonKey, Some(own_key), &[], None)
                .await?
        }
        // An older daemon shares its site's key, which stays valid. This gives it one of its own.
        None => {
            let body = json!({ "daemon_id": id });
            let provisioned: ProvisionDaemonResponse = server
                .api(ToolRoute::ProvisionDaemon, None, &[], Some(&body))
                .await?;
            provisioned.daemon_api_key
        }
    };
    let command = match (compose, ssh_host) {
        (Some((file, compose)), _) => {
            key_file::write(&file, &with_key(&compose, id, &key)?)?;
            start_compose(&file)
        }
        (None, Some(host)) if docker => {
            let file = save_until_connected(server, id, &key).await?;
            let replace_and_start = format!("{} && docker compose up -d", replace_compose_key(id));
            key_file::then_delete(&key_file::over_ssh(host, &replace_and_start, &file), &file)
        }
        _ => service_command(server, id, &key, command, ssh_host).await?,
    };
    Ok(json!({
        "needs": key_file::needs(ssh_host, docker),
        "command": command,
        "runs_on": ssh_host.unwrap_or("this machine"),
        "next": format!("Run the command now. A daemon that had its own key can't connect until it has the new one. If the command fails, fix what it names and run it again within the hour. Then call scanopy_get for daemon {id} until last_seen moves on."),
    }))
}

/// The OS the command is for. Without SSH it runs here, so it is this machine's.
pub fn target_os(os: Option<DaemonOs>, ssh_host: Option<&str>) -> anyhow::Result<DaemonOs> {
    let here = DaemonOs::current();
    let Some(host) = ssh_host else {
        return match os {
            Some(os) if os != here => bail!(
                "This machine runs {}. Set ssh_host to install on another machine",
                <&str>::from(here)
            ),
            _ => Ok(here),
        };
    };
    key_file::check_ssh_host(host)?;
    match os {
        None => bail!("Set os to the operating system of {host}. uname -s over SSH prints it"),
        Some(DaemonOs::Windows) => bail!(
            "Installing over SSH works on Linux, macOS and FreeBSD. On Windows, set up this MCP server on that machine and call this there"
        ),
        Some(os) => Ok(os),
    }
}

/// The command that installs the daemon as a service.
async fn service_command(
    server: Arc<Server>,
    id: Uuid,
    key: &str,
    command: Option<&str>,
    ssh_host: Option<&str>,
) -> anyhow::Result<String> {
    let file = save_until_connected(server, id, key).await?;
    read_key_from(command, &file, ssh_host)
}

fn read_key_from(
    command: Option<&str>,
    file: &Path,
    ssh_host: Option<&str>,
) -> anyhow::Result<String> {
    let command =
        command.ok_or_else(|| anyhow!("Scanopy has no install command for this system"))?;
    key_file::read_from_file(
        command,
        "--daemon-api-key",
        API_KEY_PLACEHOLDER,
        file,
        ssh_host,
    )
}

/// The command that starts the daemon from a compose file. Compose keeps the file, which holds the
/// key, so only its owner can read it.
async fn compose_command(
    server: Arc<Server>,
    id: Uuid,
    key: &str,
    compose: Option<String>,
    ssh_host: Option<&str>,
) -> anyhow::Result<String> {
    let compose = compose
        .ok_or_else(|| anyhow!("Scanopy has no compose file for this daemon"))?
        .replace(API_KEY_PLACEHOLDER, key);
    let marker = compose_marker(id);
    let compose = format!("{marker}\n{compose}\n");
    if let Some(host) = ssh_host {
        let file = save_until_connected(server, id, &compose).await?;
        let write_and_start = format!("{} && docker compose up -d", write_compose(&marker));
        let command = key_file::over_ssh(host, &write_and_start, &file);
        return Ok(key_file::then_delete(&command, &file));
    }
    let file = compose_file()?;
    key_file::write(&file, &compose)?;
    Ok(start_compose(&file))
}

fn start_compose(file: &Path) -> String {
    format!(
        "docker compose -f {} up -d",
        quote_for_shell(&file.to_string_lossy())
    )
}

const COMPOSE_MARKER: &str = "# Scanopy daemon ";

/// The compose file's first line, which tells this daemon's file from another daemon's. A file
/// written from the app's own command has none.
fn compose_marker(id: Uuid) -> String {
    format!("{COMPOSE_MARKER}{id}")
}

/// `compose` with the daemon's key replaced and the rest as the user left it. Refuses another
/// daemon's file, and one that doesn't hold exactly one key.
fn with_key(compose: &str, id: Uuid, key: &str) -> anyhow::Result<String> {
    let marker = compose_marker(id);
    if compose
        .lines()
        .any(|line| line.starts_with(COMPOSE_MARKER) && line != marker)
    {
        bail!("The compose file is another daemon's");
    }
    let mut found = 0;
    let replaced = compose
        .split_inclusive('\n')
        .map(|line| match key_in(line) {
            Some(old) => {
                found += 1;
                format!("{}{key}{}", &line[..old.start], &line[old.end..])
            }
            None => line.to_string(),
        })
        .collect();
    match found {
        0 => bail!(
            "The compose file doesn't hold the daemon's key in {DAEMON_API_KEY_VAR}. The user puts the new key where the daemon reads it, from the app"
        ),
        1 => Ok(replaced),
        _ => bail!(
            "The compose file holds more than one daemon key. The user puts the new key in the right place, from the app"
        ),
    }
}

/// Where a compose file's line holds the daemon's key itself. A comment, a `${VARIABLE}` and
/// another variable such as `SCANOPY_DAEMON_API_KEY_FILE` hold none.
fn key_in(line: &str) -> Option<Range<usize>> {
    if line.trim_start().starts_with('#') {
        return None;
    }
    let (_, after_name) = line.split_once(DAEMON_API_KEY_VAR)?;
    let assigned = after_name
        .trim_start_matches(['"', '\'', ' '])
        .strip_prefix(['=', ':'])?;
    let value = assigned.trim_start_matches(['"', '\'', ' ']);
    let rest = value.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "_-".contains(c));
    (rest.len() < value.len()).then(|| line.len() - value.len()..line.len() - rest.len())
}

/// Writes the compose file from standard input, readable only by its owner. Leaves another daemon's
/// file alone.
fn write_compose(marker: &str) -> String {
    format!(
        "mkdir -p {DOCKER_INSTALL_DIR} && cd {DOCKER_INSTALL_DIR} && if [ -e docker-compose.yml ] && ! grep -qxF '{marker}' docker-compose.yml; then echo '{DOCKER_INSTALL_DIR}/docker-compose.yml is another daemon'\\''s compose file. Remove that daemon first.' >&2; exit 1; fi && umask 077 && rm -f docker-compose.yml && cat > docker-compose.yml"
    )
}

/// [`with_key`] for the compose file on another machine, with the key on standard input. Leaves a
/// file it can't change as it is, and never names the key in a command.
fn replace_compose_key(id: Uuid) -> String {
    let marker = compose_marker(id);
    // `\047` is a single quote.
    let set_key = format!("{DAEMON_API_KEY_VAR}[\"\\047 ]*[=:][\"\\047 ]*");
    format!(
        "cd {DOCKER_INSTALL_DIR} && if grep '^{COMPOSE_MARKER}' docker-compose.yml | grep -qvxF '{marker}'; then echo '{DOCKER_INSTALL_DIR}/docker-compose.yml is another daemon'\\''s compose file.' >&2; exit 1; fi && umask 077 && if ! awk 'NR == FNR {{ key = $0; next }} !/^[ \\t]*#/ && match($0, /{set_key}/) {{ end = RSTART + RLENGTH; rest = substr($0, end); if (sub(/^[A-Za-z0-9_-]+/, key, rest)) {{ found++; $0 = substr($0, 1, end - 1) rest }} }} {{ print }} END {{ exit found != 1 }}' - docker-compose.yml > docker-compose.yml.new; then rm -f docker-compose.yml.new; echo '{DOCKER_INSTALL_DIR}/docker-compose.yml does not hold exactly one daemon key.' >&2; exit 1; fi && mv docker-compose.yml.new docker-compose.yml"
    )
}

/// Where the compose file goes on this machine.
fn compose_file() -> anyhow::Result<PathBuf> {
    let dirs = BaseDirs::new().ok_or_else(|| anyhow!("This user has no home directory"))?;
    Ok(dirs
        .home_dir()
        .join(DOCKER_INSTALL_DIR)
        .join("docker-compose.yml"))
}

async fn save_until_connected(
    server: Arc<Server>,
    id: Uuid,
    secret: &str,
) -> anyhow::Result<PathBuf> {
    save_until_seen(server, SetupTarget::Daemon, id, secret).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Here and over SSH, only the key changes in a compose file the user may have edited.
    #[cfg(unix)]
    #[test]
    fn a_new_key_leaves_the_rest_of_the_compose_file() {
        use std::io::Write;
        let id = Uuid::new_v4();
        let over_ssh = |compose: &str| {
            let home = tempfile::tempdir().unwrap();
            let folder = home.path().join(DOCKER_INSTALL_DIR);
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("docker-compose.yml");
            std::fs::write(&file, compose).unwrap();
            let mut shell = std::process::Command::new("sh")
                .arg("-c")
                .arg(replace_compose_key(id))
                .current_dir(home.path())
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            // A refusal can end the shell before it reads the key.
            let _ = shell.stdin.take().unwrap().write_all(b"scp_d_new");
            let replaced = shell.wait().unwrap().success();
            let after = std::fs::read_to_string(&file).unwrap();
            assert!(replaced || after == compose);
            replaced.then_some(after)
        };
        let own = compose_marker(id);
        let other = compose_marker(Uuid::new_v4());
        for (compose, expected) in [
            (
                "    environment:\n      - SCANOPY_DAEMON_API_KEY=scp_d_old\n      - MINE=1\n"
                    .to_string(),
                Some(
                    "    environment:\n      - SCANOPY_DAEMON_API_KEY=scp_d_new\n      - MINE=1\n"
                        .to_string(),
                ),
            ),
            (
                format!("{own}\n  SCANOPY_DAEMON_API_KEY: \"0a1b\"\n"),
                Some(format!("{own}\n  SCANOPY_DAEMON_API_KEY: \"scp_d_new\"\n")),
            ),
            (
                format!("{other}\n- SCANOPY_DAEMON_API_KEY=scp_d_old\n"),
                None,
            ),
            ("- SCANOPY_DAEMON_API_KEY=${KEY}\n".to_string(), None),
            (
                "- SCANOPY_DAEMON_API_KEY_FILE=/run/secrets/daemon_api_key\n".to_string(),
                None,
            ),
            ("# SCANOPY_DAEMON_API_KEY is set below\n".to_string(), None),
            (
                "# - SCANOPY_DAEMON_API_KEY=old\n- 'SCANOPY_DAEMON_API_KEY=scp_d_old'\n"
                    .to_string(),
                Some(
                    "# - SCANOPY_DAEMON_API_KEY=old\n- 'SCANOPY_DAEMON_API_KEY=scp_d_new'\n"
                        .to_string(),
                ),
            ),
            (
                "  SCANOPY_DAEMON_API_KEY: 'scp_d_old' # mine\n".to_string(),
                Some("  SCANOPY_DAEMON_API_KEY: 'scp_d_new' # mine\n".to_string()),
            ),
            ("services:\n".to_string(), None),
            (
                "- SCANOPY_DAEMON_API_KEY=one\n- SCANOPY_DAEMON_API_KEY=two\n".to_string(),
                None,
            ),
        ] {
            assert_eq!(
                with_key(&compose, id, "scp_d_new").ok(),
                expected,
                "{compose}"
            );
            assert_eq!(over_ssh(&compose), expected, "{compose}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_compose_file_replaces_only_its_own_daemons() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let written = home
            .path()
            .join(DOCKER_INSTALL_DIR)
            .join("docker-compose.yml");
        let write = |id: Uuid, body: &str| {
            let input = home.path().join("input");
            std::fs::write(&input, format!("{}\n{body}", compose_marker(id))).unwrap();
            std::process::Command::new("sh")
                .arg("-c")
                .arg(write_compose(&compose_marker(id)))
                .current_dir(home.path())
                .stdin(std::fs::File::open(&input).unwrap())
                .status()
                .unwrap()
                .success()
        };
        let (daemon, other) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(write(daemon, "first"));
        std::fs::set_permissions(&written, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(write(daemon, "second"));
        assert!(!write(other, "third"));
        assert!(
            std::fs::read_to_string(&written)
                .unwrap()
                .ends_with("second")
        );
        let mode = std::fs::metadata(&written).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }

    #[test]
    fn a_command_is_for_this_machine_unless_ssh_names_another() {
        let here = DaemonOs::current();
        assert_eq!(target_os(None, None).unwrap(), here);
        assert_eq!(target_os(Some(here), None).unwrap(), here);
        assert!(target_os(Some(DaemonOs::FreeBsd), None).is_err());

        let linux = Some(DaemonOs::Linux);
        // Installing over SSH works from Linux and macOS only.
        assert_eq!(
            target_os(linux, Some("a@b")).ok(),
            cfg!(unix).then_some(DaemonOs::Linux)
        );
        assert!(target_os(None, Some("a@b")).is_err());
        assert!(target_os(linux, Some("-oProxyCommand=x")).is_err());
        assert!(target_os(Some(DaemonOs::Windows), Some("a@b")).is_err());
    }

    #[test]
    fn a_credential_goes_to_the_site_the_daemons_host_or_named_hosts() {
        let target = |addresses: &[&str]| {
            DaemonCredential {
                credential_id: Uuid::nil(),
                addresses: addresses.iter().map(ToString::to_string).collect(),
            }
            .target()
        };
        assert!(matches!(
            target(&[]).unwrap(),
            IntegrationTarget::Site { .. }
        ));
        assert!(matches!(
            target(&["127.0.0.1"]).unwrap(),
            IntegrationTarget::DaemonHost { .. }
        ));
        assert!(matches!(
            target(&["10.0.0.1"]).unwrap(),
            IntegrationTarget::Hosts { .. }
        ));
        assert!(target(&["switch-1"]).is_err());
    }
}

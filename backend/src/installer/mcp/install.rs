//! `scanopy mcp install`: checks an MCP key, saves it, and adds `scanopy mcp` to the AI clients on
//! this machine.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, anyhow, bail};
use clap::{Args, ValueEnum};
use directories_next::BaseDirs;
use rmcp::model::ListToolsResult;
use serde_json::{Map, Value, json};
use strum::IntoEnumIterator;

use super::connection::Connection;
use crate::installer::runner::Platform;
use crate::installer::server::download::write_private;
use crate::server::license::service::CLOUD_BASE_URL;

/// The name the AI clients list Scanopy under.
const ENTRY: &str = "scanopy";

#[derive(Args)]
#[command(group(clap::ArgGroup::new("key_source").required(true).args(["key_file", "key"])))]
pub struct McpInstallArgs {
    /// The MCP key, created under API Keys in Scanopy. Saved in a file only you can read. Your
    /// shell's history keeps this command: --key-file avoids that.
    #[arg(
        long,
        required_unless_present = "key_file",
        conflicts_with = "key_file"
    )]
    pub key: Option<String>,
    /// A file holding the MCP key, or - to read it from standard input.
    #[arg(long)]
    pub key_file: Option<PathBuf>,
    /// Your Scanopy server.
    #[arg(long, default_value = CLOUD_BASE_URL)]
    pub server_url: String,
    /// An AI client to add Scanopy to. Repeat for several. Every one found on this machine when
    /// left out.
    #[arg(long = "client", value_enum)]
    pub clients: Vec<AiClient>,
    /// Send the key to an http:// server, unencrypted.
    #[arg(long)]
    pub allow_insecure_http: bool,
    /// Accept the server's self-signed certificate.
    #[arg(long)]
    pub allow_self_signed_certs: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, strum::EnumIter)]
pub enum AiClient {
    ClaudeCode,
    ClaudeDesktop,
    Cursor,
}

pub async fn run(args: McpInstallArgs) -> anyhow::Result<()> {
    // sudo may keep the user's home folder, and then root would own the key file and settings there.
    if Platform::current().elevated && std::env::var_os("SUDO_UID").is_some() {
        bail!(
            "Run scanopy mcp install without sudo. It sets up the AI clients of the user who runs it."
        );
    }
    let key = match (args.key, args.key_file) {
        (Some(key), _) => key,
        (None, Some(file)) if file == Path::new("-") => {
            std::io::read_to_string(std::io::stdin()).context("Can't read the key")?
        }
        (None, Some(file)) => std::fs::read_to_string(&file)
            .with_context(|| format!("Can't read {}", file.display()))?,
        (None, None) => bail!("Add --key or --key-file"),
    };
    let connection = Connection {
        server_url: args.server_url,
        key: key.trim().to_string(),
        allow_insecure_http: args.allow_insecure_http,
        allow_self_signed_certs: args.allow_self_signed_certs,
    };
    connection.check()?;
    let server = connection.open()?;
    let _: ListToolsResult = server.call("tools/list", json!({})).await?;
    let saved = server.connection.save()?;
    println!(
        "Connected to {}. The key is saved in {}.",
        server.connection.server_url,
        saved.display()
    );

    let launch = Launch::current()?;
    let clients = if args.clients.is_empty() {
        AiClient::iter().filter(|c| c.is_installed()).collect()
    } else {
        args.clients
    };
    let mut failed = false;
    for client in &clients {
        match client.add(&launch) {
            Ok(()) => println!("Added Scanopy to {}. {}", client.name(), client.next_step()),
            Err(error) => {
                failed = true;
                println!("Couldn't add Scanopy to {}: {error:#}", client.name());
            }
        }
    }
    if clients.is_empty() {
        println!("Found no Claude Code, Claude Desktop or Cursor on this machine.");
    }
    if clients.is_empty() || failed {
        let entry = json!({ "mcpServers": { ENTRY: launch.entry() } });
        println!(
            "Add this to your AI client's MCP settings:\n{}",
            serde_json::to_string_pretty(&entry)?
        );
    }
    if failed {
        bail!("Scanopy wasn't added to every client");
    }
    Ok(())
}

/// The command an AI client starts.
struct Launch {
    command: String,
    args: Vec<String>,
}

impl Launch {
    /// This binary, by its full path: an AI client doesn't search the user's shell path. A copy
    /// npx downloaded is in a cache npm clears, so npx starts it again.
    fn current() -> anyhow::Result<Self> {
        let exe = std::env::current_exe().context("Can't find the scanopy binary")?;
        Ok(Self::for_exe(&exe))
    }

    fn for_exe(exe: &Path) -> Self {
        let (command, args): (String, &[&str]) =
            if !exe.components().any(|c| c.as_os_str() == "_npx") {
                (exe.display().to_string(), &["mcp"])
            } else if cfg!(windows) {
                ("cmd".to_string(), &["/c", "npx", "-y", "scanopy", "mcp"])
            } else {
                ("npx".to_string(), &["-y", "scanopy", "mcp"])
            };
        Self {
            command,
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }

    fn entry(&self) -> Value {
        json!({ "command": self.command, "args": self.args })
    }
}

impl AiClient {
    fn name(self) -> &'static str {
        match self {
            AiClient::ClaudeCode => "Claude Code",
            AiClient::ClaudeDesktop => "Claude Desktop",
            AiClient::Cursor => "Cursor",
        }
    }

    fn next_step(self) -> &'static str {
        match self {
            AiClient::ClaudeCode => "Start a new session to use it.",
            AiClient::ClaudeDesktop | AiClient::Cursor => "Restart it to use Scanopy.",
        }
    }

    /// The client's settings file. Claude Code has its own command instead.
    fn settings(self) -> Option<PathBuf> {
        let dirs = BaseDirs::new()?;
        match self {
            AiClient::ClaudeCode => None,
            AiClient::ClaudeDesktop => Some(
                dirs.config_dir()
                    .join("Claude")
                    .join("claude_desktop_config.json"),
            ),
            AiClient::Cursor => Some(dirs.home_dir().join(".cursor").join("mcp.json")),
        }
    }

    fn is_installed(self) -> bool {
        match self.settings() {
            Some(settings) => settings.parent().is_some_and(Path::is_dir),
            None => claude(&["--version"]).is_ok(),
        }
    }

    fn add(self, launch: &Launch) -> anyhow::Result<()> {
        let Some(settings) = self.settings() else {
            let mut args = vec![
                "mcp",
                "add",
                "--scope",
                "user",
                ENTRY,
                "--",
                &launch.command,
            ];
            args.extend(launch.args.iter().map(String::as_str));
            // `mcp add` refuses a name that exists. Only then is there an entry to take out first.
            let Err(refused) = claude(&args) else {
                return Ok(());
            };
            if claude(&["mcp", "remove", "--scope", "user", ENTRY]).is_err() {
                return Err(refused);
            }
            return claude(&args).with_context(|| {
                format!(
                    "the earlier Scanopy entry was removed and the new one wasn't added. Run: claude {}",
                    args.join(" ")
                )
            });
        };
        let text = match std::fs::read_to_string(&settings) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(anyhow!("can't read {}: {e}", settings.display())),
        };
        let text = with_entry(&text, launch)
            .with_context(|| format!("{} isn't plain JSON", settings.display()))?;
        if let Some(folder) = settings.parent() {
            std::fs::create_dir_all(folder)?;
        }
        replace(&settings, &text).with_context(|| format!("can't write {}", settings.display()))
    }
}

/// Replaces a settings file in one step, so an interrupted write can't leave half of it. Follows a
/// link to the file it names, and keeps that file's permissions.
fn replace(file: &Path, text: &str) -> anyhow::Result<()> {
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".scanopy-new");
    let new = file.with_file_name(name);
    let written = write_private(&new, text.as_bytes())
        .map_err(|(_, e)| e)
        .and_then(|()| match std::fs::metadata(&file) {
            Ok(old) => std::fs::set_permissions(&new, old.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| std::fs::rename(&new, &file));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    Ok(written?)
}

/// The settings with Scanopy's entry added or replaced, and everything else as it was.
fn with_entry(settings: &str, launch: &Launch) -> anyhow::Result<String> {
    let mut settings: Map<String, Value> = if settings.trim().is_empty() {
        Map::new()
    } else {
        serde_json::from_str(settings)?
    };
    settings
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| anyhow!("mcpServers isn't an object"))?
        .insert(ENTRY.to_string(), launch.entry());
    Ok(serde_json::to_string_pretty(&settings)?)
}

/// Runs Claude Code's own command. On Windows npm installs it as a script, which only `cmd` runs.
fn claude(args: &[&str]) -> anyhow::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/c", "claude"]);
        command
    } else {
        Command::new("claude")
    };
    let output = command.args(args).stdin(Stdio::null()).output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(anyhow!(
        "{}",
        String::from_utf8_lossy(&output.stderr).trim().to_string()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_scanopy_keeps_the_users_other_settings() {
        let launch = Launch::for_exe(Path::new("/usr/local/bin/scanopy"));
        let before = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"},"scanopy":{"command":"old"}}}"#;
        let after: Value = serde_json::from_str(&with_entry(before, &launch).unwrap()).unwrap();
        assert_eq!(after["theme"], "dark");
        assert_eq!(after["mcpServers"]["other"]["command"], "x");
        assert_eq!(after["mcpServers"]["scanopy"], launch.entry());

        assert!(with_entry("// comment\n{}", &launch).is_err());
        assert!(with_entry("", &launch).is_ok());
    }

    #[test]
    #[cfg(unix)]
    fn replacing_settings_keeps_a_link_and_the_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().unwrap();
        let (real, link) = (
            folder.path().join("real.json"),
            folder.path().join("link.json"),
        );
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o640)).unwrap();
        symlink(&real, &link).unwrap();

        replace(&link, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        assert!(link.is_symlink());
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_copy_in_npms_cache_is_started_through_npx() {
        let cached = "/home/a/.npm/_npx/1a2b/node_modules/@scanopy/cli-linux-x64/bin/scanopy";
        let launch = Launch::for_exe(Path::new(cached));
        assert!(!launch.command.contains("_npx"));
        assert!(launch.args.contains(&"scanopy".to_string()));
    }
}

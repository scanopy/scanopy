//! `scanopy mcp install`: checks an MCP key, saves it, adds `scanopy mcp` to an AI agent on this
//! machine and, when asked to, starts the agent on a setup.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, anyhow, bail};
use clap::Args;
use directories_next::BaseDirs;
use rmcp::model::ListToolsResult;
use rustls::CertificateError;
use serde_json::{Map, Value, json};
use strum::IntoEnumIterator;

use super::certificate;
use super::connection::{Connection, Server};
use crate::installer::report::InstallTarget;
use crate::installer::runner::Platform;
use crate::installer::server::download::replace_private;
use crate::server::daemons::r#impl::install_artifacts::quote_for_shell;
use crate::server::license::service::CLOUD_BASE_URL;
use crate::server::mcp::tools::KEY_LEVEL;
use crate::server::shared::trusted_ca::certificate_error;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// The name the AI agents list Scanopy under.
const ENTRY: &str = "scanopy";

/// The app shows this command with everything in it. Whatever else the install has to know, it asks.
#[derive(Args)]
pub struct McpInstallArgs {
    /// The MCP key from the command Scanopy shows. Leave it out to use the key saved on this
    /// computer. Your shell's history keeps a command with a key in it.
    #[arg(long)]
    pub key: Option<String>,
    /// Your Scanopy server, when it isn't Scanopy Cloud.
    #[arg(long, requires = "key")]
    pub server_url: Option<String>,
    /// Start your AI agent on setting up a daemon or a server.
    #[arg(long, value_enum)]
    pub set_up: Option<InstallTarget>,
}

#[derive(Clone, Copy, PartialEq, Eq, strum::EnumIter)]
enum AiClient {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
    VsCode,
}

pub async fn run(args: McpInstallArgs) -> anyhow::Result<()> {
    // sudo may keep the user's home folder, and then root would own the key file and settings there.
    if Platform::current().elevated && std::env::var_os("SUDO_UID").is_some() {
        bail!(
            "Run scanopy mcp install without sudo. It sets up the AI agent of the user who runs it."
        );
    }
    let connection = match args.key {
        Some(key) => Connection {
            server_url: args
                .server_url
                .unwrap_or_else(|| CLOUD_BASE_URL.to_string()),
            key: key.trim().to_string(),
            accepted_certificate: None,
        },
        None => Connection::load()?,
    };
    connection.check()?;
    if connection.is_unencrypted() {
        println!(
            "Warning: {} has no HTTPS, so your key travels to it unencrypted.",
            connection.server_url
        );
    }
    let is_terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let (server, tools) = connect(connection, is_terminal).await?;
    if let Some(target) = args.set_up {
        check_level(&tools, target)?;
    }
    let saved = server.connection.save()?;
    println!(
        "Connected to {}. The key is saved in {}.",
        server.connection.server_url,
        saved.display()
    );

    let launch = Launch::current()?;
    let found: Vec<AiClient> = AiClient::iter().filter(|c| c.is_installed()).collect();
    let chosen = if found.len() > 1 && is_terminal {
        choose(&found, args.set_up)?
    } else {
        found
    };
    let mut failed = false;
    for client in &chosen {
        match client.add(&launch) {
            Ok(()) => println!("Added Scanopy to {}.", client.name()),
            Err(error) => {
                failed = true;
                println!("Couldn't add Scanopy to {}: {error:#}", client.name());
            }
        }
    }
    if chosen.is_empty() || failed {
        let entry = json!({ "mcpServers": { ENTRY: launch.entry() } });
        println!(
            "Add this to your AI agent's MCP settings:\n{}",
            serde_json::to_string_pretty(&entry)?
        );
    }
    if failed {
        bail!("Scanopy wasn't added to every agent");
    }
    match (args.set_up, chosen.as_slice()) {
        (Some(target), [client]) if is_terminal => client.start(prompt(target)),
        (Some(target), _) => {
            println!(
                "Start a new session in your agent and give it this: {}",
                prompt(target)
            );
            Ok(())
        }
        (None, _) => {
            println!("Restart your agent, or start a new session in it, to use Scanopy.");
            Ok(())
        }
    }
}

/// The task the agent starts with. `setup::INSTRUCTIONS` tells it how.
fn prompt(target: InstallTarget) -> &'static str {
    match target {
        InstallTarget::Daemon => "Use Scanopy to set up a daemon.",
        InstallTarget::Server => "Use Scanopy to set up a self-hosted Scanopy server.",
    }
}

/// Reaches the server with the key. A certificate this machine doesn't trust is the user's to
/// accept, except from Scanopy Cloud, whose certificate is always a public one.
async fn connect(
    mut connection: Connection,
    is_terminal: bool,
) -> anyhow::Result<(Server, ListToolsResult)> {
    loop {
        let server = connection.open()?;
        let url = server.connection.server_url.clone();
        let refused = match server.call("tools/list", json!({})).await {
            Ok(tools) => return Ok((server, tools)),
            Err(refused) => refused,
        };
        let untrusted = certificate_error(refused.as_ref()).map(|problem| match problem {
            // `Other` is what a self-signed certificate made with openssl's defaults gets: it is marked
            // as an issuer, and shown as a server's own.
            CertificateError::UnknownIssuer | CertificateError::Other(_) => format!(
                "This computer can't tell who issued the certificate of {url}. That is normal for a self-signed certificate."
            ),
            CertificateError::ApplicationVerificationFailure => {
                format!("The certificate of {url} isn't the one you accepted before.")
            }
            problem => format!("The certificate of {url} isn't valid: {problem}."),
        });
        let (Some(problem), true) = (untrusted, is_terminal && url != CLOUD_BASE_URL) else {
            return Err(refused);
        };
        let Some(fingerprint) = certificate::shown_by(&url).await? else {
            return Err(refused);
        };
        let answer = ask(&format!(
            "{problem}\nIts SHA-256 fingerprint is {fingerprint}.\nType yes to accept this certificate, and no other: "
        ))?;
        if answer != "yes" {
            return Err(refused);
        }
        connection = Connection {
            accepted_certificate: Some(fingerprint),
            ..server.connection
        };
    }
}

/// Refuses a setup the key's level is too low for, before the agent starts on it.
fn check_level(tools: &ListToolsResult, target: InstallTarget) -> anyhow::Result<()> {
    let level = tools
        .meta
        .as_ref()
        .and_then(|meta| meta.get(KEY_LEVEL))
        .and_then(|level| serde_json::from_value::<UserOrgPermissions>(level.clone()).ok());
    let (needed, page) = match target {
        InstallTarget::Daemon => (UserOrgPermissions::Admin, "Daemons"),
        InstallTarget::Server => (UserOrgPermissions::Owner, "Servers"),
    };
    // A server that doesn't say leaves it to the setup tools, which are refused by the same rule.
    if let Some(level) = level
        && !needed.grants().is_subset_of(&level.grants())
    {
        bail!(
            "This setup needs a key with {needed} access, and this one has {level} access. Copy a new command in Scanopy: open the {page} page, start a setup and pick Set up with AI."
        );
    }
    Ok(())
}

fn ask(question: &str) -> anyhow::Result<String> {
    print!("{question}");
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .context("Can't read your answer")?;
    Ok(answer.trim().to_string())
}

/// A setup starts one agent. Without one, Enter adds Scanopy to all of them.
fn choose(found: &[AiClient], set_up: Option<InstallTarget>) -> anyhow::Result<Vec<AiClient>> {
    println!("AI agents on this computer:");
    for (index, client) in found.iter().enumerate() {
        println!("  {}. {}", index + 1, client.name());
    }
    let question = match set_up {
        Some(_) => "Which one should do the setup? Type its number: ",
        None => "Which one should use Scanopy? Type its number, or press Enter for all: ",
    };
    loop {
        let answer = ask(question)?;
        if answer.is_empty() && set_up.is_none() {
            return Ok(found.to_vec());
        }
        let picked = answer.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        match picked.and_then(|index| found.get(index)) {
            Some(client) => return Ok(vec![*client]),
            // An input that has ended would be asked forever.
            None if answer.is_empty() => bail!("No agent was chosen. Run the command again"),
            None => println!("Type a number from 1 to {}.", found.len()),
        }
    }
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
            AiClient::Codex => "Codex",
            AiClient::Cursor => "Cursor",
            AiClient::VsCode => "VS Code",
        }
    }

    /// The client's own command.
    fn command(self) -> Option<&'static str> {
        match self {
            AiClient::ClaudeCode => Some("claude"),
            AiClient::Codex => Some("codex"),
            AiClient::VsCode => Some("code"),
            AiClient::ClaudeDesktop | AiClient::Cursor => None,
        }
    }

    /// The client's settings file. Claude Code and Codex change theirs through their own command.
    fn settings(self) -> Option<PathBuf> {
        let dirs = BaseDirs::new()?;
        match self {
            AiClient::ClaudeCode | AiClient::Codex => None,
            AiClient::ClaudeDesktop => Some(
                dirs.config_dir()
                    .join("Claude")
                    .join("claude_desktop_config.json"),
            ),
            AiClient::Cursor => Some(dirs.home_dir().join(".cursor").join("mcp.json")),
            AiClient::VsCode => Some(
                std::env::var_os("COPILOT_HOME")
                    .map_or_else(|| dirs.home_dir().join(".copilot"), PathBuf::from)
                    .join("mcp-config.json"),
            ),
        }
    }

    fn is_installed(self) -> bool {
        match self.command() {
            Some(command) => run_command(command, &["--version"]).is_ok(),
            None => self
                .settings()
                .is_some_and(|settings| settings.parent().is_some_and(Path::is_dir)),
        }
    }

    /// Scanopy's entry in the client's settings file.
    fn entry(self, launch: &Launch) -> Value {
        let mut entry = launch.entry();
        if self == AiClient::VsCode {
            entry["type"] = json!("stdio");
            entry["tools"] = json!(["*"]);
        }
        entry
    }

    fn add(self, launch: &Launch) -> anyhow::Result<()> {
        if let Some(settings) = self.settings() {
            return self.add_to_file(&settings, launch);
        }
        let command = self.command().context("it has no command")?;
        let scope: &[&str] = match self {
            AiClient::ClaudeCode => &["--scope", "user"],
            _ => &[],
        };
        let mut add = [&["mcp", "add"], scope, &[ENTRY, "--", &launch.command]].concat();
        add.extend(launch.args.iter().map(String::as_str));
        // `mcp add` can refuse a name that exists. Only then is there an entry to take out first.
        let Err(refused) = run_command(command, &add) else {
            return Ok(());
        };
        if run_command(command, &[&["mcp", "remove"], scope, &[ENTRY]].concat()).is_err() {
            return Err(refused);
        }
        run_command(command, &add).with_context(|| {
            let add: Vec<String> = add.iter().map(|arg| quote_for_shell(arg)).collect();
            format!(
                "the earlier Scanopy entry was removed and the new one wasn't added. Run: {command} {}",
                add.join(" ")
            )
        })
    }

    fn add_to_file(self, settings: &Path, launch: &Launch) -> anyhow::Result<()> {
        let text = match std::fs::read_to_string(settings) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(anyhow!("can't read {}: {e}", settings.display())),
        };
        let text = with_entry(&text, self.entry(launch))
            .with_context(|| format!("{} isn't plain JSON", settings.display()))?;
        if let Some(folder) = settings.parent() {
            std::fs::create_dir_all(folder)?;
        }
        replace(settings, &text).with_context(|| format!("can't write {}", settings.display()))
    }

    /// What opens the client with `prompt` given. None when there is no way to.
    #[cfg(unix)]
    fn opened_with(self, prompt: &str) -> Option<(&'static str, Vec<String>)> {
        let prompt = prompt.to_string();
        match self {
            AiClient::ClaudeCode => Some(("claude", vec![prompt])),
            AiClient::Codex => Some(("codex", vec![prompt])),
            AiClient::VsCode => Some(("code", vec!["chat".to_string(), prompt])),
            AiClient::Cursor => {
                let opener = if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                let link = format!(
                    "cursor://anysphere.cursor-deeplink/prompt?text={}",
                    urlencoding::encode(&prompt)
                );
                Some((opener, vec![link]))
            }
            AiClient::ClaudeDesktop => None,
        }
    }

    /// Opens the client with `prompt`, in place of this process. This process's arguments hold the
    /// key, and other users of the machine could read them for as long as it ran. Windows
    /// can't replace a process, so there the user starts the agent.
    fn start(self, prompt: &str) -> anyhow::Result<()> {
        #[cfg(unix)]
        if let Some((program, args)) = self.opened_with(prompt) {
            use std::os::unix::process::CommandExt;
            println!("Opening {}.", self.name());
            let error = Command::new(program).args(args).exec();
            println!("Couldn't open {}: {error}", self.name());
        }
        println!(
            "Restart {}, or start a new session in it, and give it this: {prompt}",
            self.name()
        );
        Ok(())
    }
}

/// Replaces a settings file. Follows a link to the file it names, and keeps that file's permissions.
fn replace(file: &Path, text: &str) -> anyhow::Result<()> {
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let permissions = std::fs::metadata(&file).ok().map(|old| old.permissions());
    Ok(replace_private(&file, text.as_bytes(), permissions)?)
}

/// The settings with Scanopy's entry added or replaced, and everything else as it was.
fn with_entry(settings: &str, entry: Value) -> anyhow::Result<String> {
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
        .insert(ENTRY.to_string(), entry);
    Ok(serde_json::to_string_pretty(&settings)?)
}

/// The file `program` names on `path`. Windows also looks in the current folder, and before PATH,
/// where any file of that name would run as an administrator.
#[cfg(any(windows, test))]
fn on_path(program: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| ["exe", "cmd", "bat"].map(|end| folder.join(format!("{program}.{end}"))))
        .find(|file| file.is_file())
}

#[cfg(windows)]
fn agent_command(program: &str) -> anyhow::Result<Command> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let file = on_path(program, &path).ok_or_else(|| anyhow!("{program} isn't installed"))?;
    let mut command = Command::new(file);
    // npm installs a script, which starts Node by name. This keeps `cmd` out of the current folder.
    command.env("NoDefaultCurrentDirectoryInExePath", "1");
    Ok(command)
}

#[cfg(not(windows))]
fn agent_command(program: &str) -> anyhow::Result<Command> {
    Ok(Command::new(program))
}

/// Runs an agent's own command.
fn run_command(program: &str, args: &[&str]) -> anyhow::Result<()> {
    let output = agent_command(program)?
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(anyhow!(
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a full folder on PATH is searched, so no file of the current folder runs.
    #[test]
    fn an_agent_is_found_only_in_a_full_folder_on_path() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("code.cmd");
        std::fs::write(&file, "").unwrap();
        let relative = [Path::new(""), Path::new("."), Path::new("bin")];
        let path = std::env::join_paths(relative).unwrap();
        assert_eq!(on_path("code", &path), None);
        let path = std::env::join_paths([Path::new("."), folder.path()]).unwrap();
        assert_eq!(on_path("code", &path), Some(file));
        assert_eq!(on_path("codex", &path), None);
    }

    #[test]
    fn adding_scanopy_keeps_the_users_other_settings() {
        let launch = Launch::for_exe(Path::new("/usr/local/bin/scanopy"));
        let before = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"},"scanopy":{"command":"old"}}}"#;
        let after: Value =
            serde_json::from_str(&with_entry(before, launch.entry()).unwrap()).unwrap();
        assert_eq!(after["theme"], "dark");
        assert_eq!(after["mcpServers"]["other"]["command"], "x");
        assert_eq!(after["mcpServers"]["scanopy"], launch.entry());

        assert!(with_entry("// comment\n{}", launch.entry()).is_err());
        assert!(with_entry("", launch.entry()).is_ok());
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
    fn a_key_too_low_for_the_setup_is_refused_before_an_agent_starts() {
        let tools = |level: UserOrgPermissions| -> ListToolsResult {
            serde_json::from_value(json!({ "tools": [], "_meta": { KEY_LEVEL: level } })).unwrap()
        };
        let admin = tools(UserOrgPermissions::Admin);
        assert!(check_level(&admin, InstallTarget::Daemon).is_ok());
        assert!(check_level(&admin, InstallTarget::Server).is_err());
        assert!(check_level(&tools(UserOrgPermissions::Owner), InstallTarget::Server).is_ok());
        assert!(check_level(&tools(UserOrgPermissions::Viewer), InstallTarget::Daemon).is_err());
    }

    #[test]
    fn a_copy_in_npms_cache_is_started_through_npx() {
        let cached = "/home/a/.npm/_npx/1a2b/node_modules/@scanopy/cli-linux-x64/bin/scanopy";
        let launch = Launch::for_exe(Path::new(cached));
        assert!(!launch.command.contains("_npx"));
        assert!(launch.args.contains(&"scanopy".to_string()));
    }
}

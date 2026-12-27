//! `scanopy mcp install`: checks an MCP key, saves it, adds `scanopy mcp` to an AI agent on this
//! machine and, when asked to, starts the agent on a setup.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, anyhow, bail};
use async_trait::async_trait;
use clap::Args;
use directories_next::BaseDirs;
use reqwest::StatusCode;
use rmcp::model::ListToolsResult;
use rustls::CertificateError;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use strum::IntoEnumIterator;

use super::connection::{Connection, ErrorAnswer, Server, cloud};
use crate::installer::cli::is_npx_copy;
use crate::installer::daemon::place_binary_from;
use crate::installer::network::NetworkProblem;
use crate::installer::report::{InstallFailure, InstallStage, InstallTarget, SetupTarget};
use crate::installer::runner::{Install, InstallContext, InstallStep, Platform, StepError};
use crate::installer::server::download::replace_private;
use crate::server::daemons::r#impl::install_artifacts::quote_for_shell;
use crate::server::mcp::tools::KEY_LEVEL;
use crate::server::shared::pinned_certificate;
use crate::server::shared::trusted_ca::certificate_error;
use crate::server::shared::types::metadata::TypeMetadataProvider;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// The name the AI agents list Scanopy under.
const ENTRY: &str = "scanopy";

/// The subcommand an AI agent starts.
const MCP: &str = "mcp";

/// Where the AI agents' settings files list MCP servers.
const SERVERS: &str = "mcpServers";

/// The app shows this command with everything in it. Whatever else the install has to know, it asks.
#[derive(Args)]
pub struct McpInstallArgs {
    /// The MCP key from the command Scanopy shows. Leave it out to use the key saved on this
    /// computer. Your shell's history keeps a command with a key in it.
    #[arg(long)]
    pub key: Option<String>,
    /// Your Scanopy server, when it isn't Scanopy Cloud.
    #[arg(long, requires = "key")]
    pub server_url: Option<reqwest::Url>,
    /// Start your AI agent on setting up a daemon or a server.
    #[arg(long, value_enum)]
    pub set_up: Option<SetupTarget>,
}

impl McpInstallArgs {
    /// The key in the command, or the one saved on this computer.
    fn connection(&self) -> anyhow::Result<Connection> {
        let Some(key) = &self.key else {
            return Connection::load();
        };
        let connection = Connection {
            server_url: self.server_url.clone().unwrap_or_else(cloud),
            key: key.trim().to_string(),
            accepted_certificate: None,
        };
        connection.check()?;
        Ok(connection)
    }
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
    let platform = Platform::current();
    // sudo may keep the user's home folder, and then root would own the key file and settings there.
    #[allow(clippy::disallowed_methods, reason = "Set by sudo")]
    if platform.elevated && std::env::var_os("SUDO_UID").is_some() {
        bail!(
            "Run `{}` without sudo. It sets up the AI agent of the user who runs it.",
            crate::installer::cli::command("mcp install")
        );
    }
    let settings = AgentInstall {
        args,
        launch: Launch::current()?,
        server: None,
        found: Vec::new(),
        added: Vec::new(),
        refused: Vec::new(),
    };
    let install = AgentInstall::steps();
    let mut ctx = InstallContext {
        settings,
        platform: Platform {
            // The questions go to stdout.
            interactive: std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
            ..platform
        },
        reporter: None,
    };
    let result = install.run(&mut ctx).await;
    let settings = &ctx.settings;
    if let Err(err) = result {
        if err.failure.stage() == InstallStage::AddToAgent {
            println!("\n{}", settings.by_hand()?);
        }
        bail!("The install stopped: {}.", err.failure.name());
    }
    match (settings.args.set_up, settings.added.as_slice()) {
        (Some(target), [client]) if ctx.platform.interactive => client.start(prompt(target)),
        (set_up, _) => println!("{}", next_step(set_up)),
    }
    Ok(())
}

/// What `scanopy mcp install` was given and found out.
struct AgentInstall {
    args: McpInstallArgs,
    launch: Launch,
    /// The server the key was checked with.
    server: Option<Server>,
    /// The agents on this computer.
    found: Vec<AiClient>,
    added: Vec<AiClient>,
    refused: Vec<AiClient>,
}

impl AgentInstall {
    /// The key is saved before the search for agents, so an agent the user connects by hand finds it.
    fn steps() -> Install<Self> {
        Install {
            target: InstallTarget::Agent,
            steps: vec![
                Box::new(CheckKey),
                Box::new(SaveKey),
                Box::new(FindAgents),
                Box::new(AddToAgent),
            ],
        }
    }

    /// How the user connects the agents Scanopy couldn't, then carries on.
    fn by_hand(&self) -> anyhow::Result<String> {
        let mut lines = Vec::new();
        for client in &self.refused {
            match (client.add_command(&self.launch), client.settings()) {
                (Some((command, args)), _) => {
                    let args: Vec<String> = args.iter().map(|arg| quote_for_shell(arg)).collect();
                    lines.push(format!(
                        "Run this to add Scanopy to {}:\n{command} {}",
                        client.name(),
                        args.join(" ")
                    ));
                }
                (None, Some(settings)) => lines.push(format!(
                    "Add this to {}:\n{}",
                    settings.display(),
                    mcp_servers(client.entry(&self.launch))?
                )),
                (None, None) => {}
            }
        }
        if lines.is_empty() {
            lines.push(format!(
                "Add this to your AI agent's MCP settings:\n{}",
                mcp_servers(self.launch.entry())?
            ));
        }
        lines.push(next_step(self.args.set_up));
        if self.args.set_up.is_some() {
            lines.push("No AI agent? Pick \"Set up manually\" in Scanopy.".to_string());
        }
        Ok(lines.join("\n\n"))
    }
}

fn mcp_servers(entry: Value) -> anyhow::Result<String> {
    let settings = json!({ SERVERS: { ENTRY: entry } });
    Ok(serde_json::to_string_pretty(&settings)?)
}

/// What the user does in an agent this command didn't open.
fn next_step(set_up: Option<SetupTarget>) -> String {
    match set_up {
        Some(target) => format!(
            "Start a new session in your agent and give it this: {}",
            prompt(target)
        ),
        None => "Restart your agent, or start a new session in it, to use Scanopy.".to_string(),
    }
}

/// `error` with the causes under it, for the terminal.
fn step_error(failure: InstallFailure, error: &anyhow::Error) -> StepError {
    StepError::new(failure, format!("{error:#}"))
}

struct CheckKey;

#[async_trait]
impl InstallStep<AgentInstall> for CheckKey {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking your key"
    }
    async fn run(&self, ctx: &mut InstallContext<AgentInstall>) -> Result<(), StepError> {
        let connection = ctx
            .settings
            .args
            .connection()
            .map_err(|e| step_error(InstallFailure::CommandInvalid, &e))?;
        if connection.is_unencrypted() {
            println!(
                "    Warning: {} has no HTTPS, so your key travels to it unencrypted.",
                connection.address()
            );
        }
        let (server, tools) = connect(connection, ctx.platform.interactive)
            .await
            .map_err(|e| step_error(connection_failure(&e), &e))?;
        if let Some(target) = ctx.settings.args.set_up {
            check_level(&tools, target).map_err(|e| step_error(InstallFailure::KeyRejected, &e))?;
        }
        println!("    Connected to {}.", server.connection.address());
        ctx.settings.server = Some(server);
        Ok(())
    }
}

struct SaveKey;

#[async_trait]
impl InstallStep<AgentInstall> for SaveKey {
    fn stage(&self) -> InstallStage {
        InstallStage::WriteConfig
    }
    fn describe(&self) -> &'static str {
        "Saving your key"
    }
    async fn run(&self, ctx: &mut InstallContext<AgentInstall>) -> Result<(), StepError> {
        let server = ctx
            .settings
            .server
            .as_ref()
            .expect("the key check runs before the key is saved");
        let saved = server
            .connection
            .save()
            .map_err(|e| step_error(InstallFailure::WriteFailed, &e))?;
        println!("    Saved in {}.", saved.display());
        ctx.settings
            .launch
            .keep()
            .map_err(|e| step_error(InstallFailure::WriteFailed, &e))?;
        Ok(())
    }
}

struct FindAgents;

#[async_trait]
impl InstallStep<AgentInstall> for FindAgents {
    fn stage(&self) -> InstallStage {
        InstallStage::AddToAgent
    }
    fn describe(&self) -> &'static str {
        "Looking for AI agents"
    }
    async fn run(&self, ctx: &mut InstallContext<AgentInstall>) -> Result<(), StepError> {
        let found: Vec<AiClient> = AiClient::iter().filter(|c| c.is_installed()).collect();
        if found.is_empty() {
            return Err(StepError::new(
                InstallFailure::AgentMissing,
                format!("Scanopy supports {}.", names(AiClient::iter())),
            ));
        }
        println!("    Found {}.", names(found.iter().copied()));
        ctx.settings.found = found;
        Ok(())
    }
}

struct AddToAgent;

#[async_trait]
impl InstallStep<AgentInstall> for AddToAgent {
    fn stage(&self) -> InstallStage {
        InstallStage::AddToAgent
    }
    fn describe(&self) -> &'static str {
        "Adding Scanopy to your agent"
    }
    async fn run(&self, ctx: &mut InstallContext<AgentInstall>) -> Result<(), StepError> {
        let interactive = ctx.platform.interactive;
        let install = &mut ctx.settings;
        let mut left = install.found.clone();
        let mut chosen = if left.len() > 1 && interactive {
            choose(&left, install.args.set_up)
                .map_err(|e| step_error(InstallFailure::AgentNotChosen, &e))?
        } else {
            left.clone()
        };
        loop {
            let mut refusals = Vec::new();
            for client in &chosen {
                match client.add(&install.launch) {
                    Ok(()) => {
                        println!("    Added Scanopy to {}.", client.name());
                        install.added.push(*client);
                    }
                    Err(error) => {
                        refusals.push(format!("{}: {error:#}", client.name()));
                        install.refused.push(*client);
                    }
                }
            }
            if refusals.is_empty() {
                return Ok(());
            }
            let refused = StepError::new(InstallFailure::AgentRefused, refusals.join("\n    "));
            left.retain(|client| !chosen.contains(client));
            if left.is_empty() || !interactive {
                return Err(refused);
            }
            println!("    Couldn't add Scanopy to {refused}");
            let another = pick(
                &left,
                "Use another agent? Type its number, or press Enter to stop: ",
            )
            .map_err(|e| step_error(InstallFailure::AgentNotChosen, &e))?;
            match another {
                Some(client) => chosen = vec![client],
                None => return Err(refused),
            }
        }
    }
}

/// Why the server didn't accept the key.
fn connection_failure(error: &anyhow::Error) -> InstallFailure {
    if let Some(answer) = error.downcast_ref::<ErrorAnswer>() {
        return match answer.status {
            StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN => {
                InstallFailure::KeyRejected
            }
            status if status.is_redirection() => InstallFailure::CommandInvalid,
            status => InstallFailure::Unreachable(NetworkProblem::from_status(status)),
        };
    }
    InstallFailure::Unreachable(match error.downcast_ref::<reqwest::Error>() {
        // Something other than Scanopy answered.
        Some(error) if error.is_decode() => NetworkProblem::Proxy,
        Some(error) => NetworkProblem::from_transport(error),
        None if error.is::<serde_json::Error>() => NetworkProblem::Proxy,
        // The server answered the call with an MCP error.
        None => NetworkProblem::ServerError,
    })
}

fn names(clients: impl Iterator<Item = AiClient>) -> String {
    clients.map(AiClient::name).collect::<Vec<_>>().join(", ")
}

/// The task the agent starts with. `setup::INSTRUCTIONS` tells it how.
fn prompt(target: SetupTarget) -> &'static str {
    match target {
        SetupTarget::Daemon => "Use Scanopy to set up a daemon.",
        SetupTarget::Server => "Use Scanopy to set up a self-hosted Scanopy server.",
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
        let url = server.connection.address().to_string();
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
        let (Some(problem), true) = (untrusted, is_terminal && !server.connection.is_cloud())
        else {
            return Err(refused);
        };
        let Some(fingerprint) = pinned_certificate::shown_by(&url).await? else {
            return Err(refused);
        };
        let answer = ask(&format!(
            "{problem}\nIts SHA-256 fingerprint is {fingerprint}.\nType yes to accept this certificate, and no other: "
        ));
        // An answer that can't be read accepts nothing.
        if !answer.is_ok_and(|answer| answer == "yes") {
            return Err(refused);
        }
        connection = Connection {
            accepted_certificate: Some(fingerprint),
            ..server.connection
        };
    }
}

/// Refuses a setup the key's level is too low for, before the agent starts on it.
fn check_level(tools: &ListToolsResult, target: SetupTarget) -> anyhow::Result<()> {
    let level = tools
        .meta
        .as_ref()
        .and_then(|meta| meta.get(KEY_LEVEL))
        .and_then(|level| serde_json::from_value::<UserOrgPermissions>(level.clone()).ok());
    let (needed, page) = match target {
        SetupTarget::Daemon => (UserOrgPermissions::Admin, "Daemons"),
        SetupTarget::Server => (UserOrgPermissions::Owner, "Servers"),
    };
    // A server that doesn't say leaves it to the setup tools, which are refused by the same rule.
    if let Some(level) = level
        && !needed.grants().is_subset_of(&level.grants())
    {
        bail!(
            "This setup needs a key with {needed} access, and this one has {level} access. Copy a new command in Scanopy: open the {page} page, start a setup, pick Set up with AI and then \"Get a command with a new key\"."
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
fn choose(found: &[AiClient], set_up: Option<SetupTarget>) -> anyhow::Result<Vec<AiClient>> {
    let question = match set_up {
        Some(_) => "Which one should do the setup? Type its number: ",
        None => "Which one should use Scanopy? Type its number, or press Enter for all: ",
    };
    match pick(found, question)? {
        Some(client) => Ok(vec![client]),
        None if set_up.is_none() => Ok(found.to_vec()),
        None => bail!("No agent was chosen"),
    }
}

/// The agent the user types the number of. None for Enter, or when the input has ended.
fn pick(clients: &[AiClient], question: &str) -> anyhow::Result<Option<AiClient>> {
    for (index, client) in clients.iter().enumerate() {
        println!("      {}. {}", index + 1, client.name());
    }
    loop {
        let answer = ask(question)?;
        if answer.is_empty() {
            return Ok(None);
        }
        let picked = answer.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        match picked.and_then(|index| clients.get(index)) {
            Some(client) => return Ok(Some(*client)),
            None => println!("Type a number from 1 to {}.", clients.len()),
        }
    }
}

/// The command an AI client starts.
struct Launch {
    command: String,
    /// The copy in npm's cache that `command` is made from.
    npx_copy: Option<PathBuf>,
}

impl Launch {
    /// This binary, by its full path: an AI client doesn't search the user's shell path, so it can't
    /// find npx either when Node.js came from a version manager. A copy npx downloaded is in a cache
    /// npm clears, so the client starts one kept next to the key.
    fn current() -> anyhow::Result<Self> {
        let exe = std::env::current_exe().context("Can't find the scanopy binary")?;
        Ok(Self::for_exe(exe, &Connection::folder()?))
    }

    fn for_exe(exe: PathBuf, folder: &Path) -> Self {
        match exe.file_name() {
            Some(name) if is_npx_copy(&exe) => Self {
                command: folder.join(name).display().to_string(),
                npx_copy: Some(exe),
            },
            _ => Self {
                command: exe.display().to_string(),
                npx_copy: None,
            },
        }
    }

    /// Puts the binary where `command` starts it. An agent can be running the one it replaces.
    fn keep(&self) -> anyhow::Result<()> {
        match &self.npx_copy {
            Some(copy) => place_binary_from(copy, Path::new(&self.command)),
            None => Ok(()),
        }
    }

    fn entry(&self) -> Value {
        json!({ "command": self.command, "args": [MCP] })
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
            AiClient::VsCode => {
                #[allow(clippy::disallowed_methods, reason = "Copilot's own variable")]
                let copilot_home = std::env::var_os("COPILOT_HOME");
                Some(
                    copilot_home
                        .map_or_else(|| dirs.home_dir().join(".copilot"), PathBuf::from)
                        .join("mcp-config.json"),
                )
            }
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

    /// Claude Code keeps an entry for one folder unless told otherwise.
    fn scope(self) -> &'static [&'static str] {
        match self {
            AiClient::ClaudeCode => &["--scope", "user"],
            AiClient::ClaudeDesktop | AiClient::Codex | AiClient::Cursor | AiClient::VsCode => &[],
        }
    }

    /// The client's own command that adds Scanopy, for a client without a settings file to change.
    fn add_command(self, launch: &Launch) -> Option<(&'static str, Vec<&str>)> {
        if self.settings().is_some() {
            return None;
        }
        let start = [ENTRY, "--", &launch.command, MCP];
        let add = [&["mcp", "add"], self.scope(), &start].concat();
        Some((self.command()?, add))
    }

    fn add(self, launch: &Launch) -> anyhow::Result<()> {
        if let Some(settings) = self.settings() {
            return self.add_to_file(&settings, launch);
        }
        let (command, add) = self.add_command(launch).context("it has no command")?;
        // `mcp add` can refuse a name that exists. Only then is there an entry to take out first.
        let Err(refused) = run_command(command, &add) else {
            return Ok(());
        };
        let remove = [&["mcp", "remove"], self.scope(), &[ENTRY]].concat();
        if run_command(command, &remove).is_err() {
            return Err(refused);
        }
        run_command(command, &add)
            .context("the earlier Scanopy entry was removed and the new one wasn't added")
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
    fn start(self, prompt: &str) {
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
    }
}

/// Replaces a settings file. Follows a link to the file it names, and keeps that file's permissions.
fn replace(file: &Path, text: &str) -> anyhow::Result<()> {
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let permissions = std::fs::metadata(&file).ok().map(|old| old.permissions());
    Ok(replace_private(&file, text.as_bytes(), permissions)?)
}

/// The settings with Scanopy's entry added or replaced, and the rest of the text as it was.
fn with_entry(settings: &str, entry: Value) -> anyhow::Result<String> {
    if settings.trim().is_empty() {
        return Ok(serde_json::to_string_pretty(
            &json!({ SERVERS: { ENTRY: entry } }),
        )?);
    }
    let members: BTreeMap<String, &RawValue> = serde_json::from_str(settings)?;
    let Some(servers) = members.get(SERVERS).map(|servers| servers.get()) else {
        return Ok(with_member(settings, SERVERS, &json!({ ENTRY: entry })));
    };
    let entries: BTreeMap<String, &RawValue> =
        serde_json::from_str(servers).map_err(|_| anyhow!("{SERVERS} isn't an object"))?;
    Ok(match entries.get(ENTRY).map(|old| old.get()) {
        Some(old) if serde_json::from_str::<Value>(old)? == entry => settings.to_string(),
        Some(old) => with_part(settings, old, &entry.to_string()),
        None => with_part(settings, servers, &with_member(servers, ENTRY, &entry)),
    })
}

/// `text` with `part`, a slice of it, replaced.
fn with_part(text: &str, part: &str, new: &str) -> String {
    let start = part.as_ptr() as usize - text.as_ptr() as usize;
    let end = start + part.len();
    format!("{}{new}{}", &text[..start], &text[end..])
}

/// The JSON object `object` with a member added at its end, spaced like its first one.
fn with_member(object: &str, name: &str, value: &Value) -> String {
    let inside = object.trim_start();
    let inside = inside.strip_prefix('{').unwrap_or(inside);
    let spacing = &inside[..inside.len() - inside.trim_start().len()];
    let members = object.trim_end();
    let members = members.strip_suffix('}').unwrap_or(members).trim_end();
    let comma = if members.ends_with('{') { "" } else { "," };
    let end = &object[members.len()..];
    format!("{members}{comma}{spacing}{}: {value}{end}", json!(name))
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
    #[allow(clippy::disallowed_methods, reason = "A variable of the host")]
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
        let launch = Launch::for_exe("/usr/local/bin/scanopy".into(), Path::new("/keys"));
        let before = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"},"scanopy":{"command":"old"}}}"#;
        let after: Value =
            serde_json::from_str(&with_entry(before, launch.entry()).unwrap()).unwrap();
        assert_eq!(after["theme"], "dark");
        assert_eq!(after["mcpServers"]["other"]["command"], "x");
        assert_eq!(after["mcpServers"]["scanopy"], launch.entry());

        // Outside Scanopy's entry, the text is the user's own: its order, spacing and numbers.
        let own = "{\n\t\"z\": 1.50,\n\t\"mcpServers\": {\n\t\t\"b\": {\"command\": \"x\"},\n\t\t\"a\": {}\n\t},\n\t\"a\": [1,2]\n}\n";
        let after = with_entry(own, launch.entry()).unwrap();
        let mut rest = after.as_str();
        for part in [
            "{\n\t\"z\": 1.50,\n\t\"mcpServers\": {\n\t\t\"b\": {\"command\": \"x\"},\n\t\t\"a\": {}",
            "\"scanopy\"",
            "\n\t},\n\t\"a\": [1,2]\n}\n",
        ] {
            let at = rest
                .find(part)
                .unwrap_or_else(|| panic!("{part:?} in {after}"));
            rest = &rest[at + part.len()..];
        }

        // An entry goes into any settings, and adding it again changes nothing.
        for before in [
            "",
            "{}",
            "{ }\n",
            r#"{"a":1}"#,
            r#"{"mcpServers":{}}"#,
            own,
            before,
        ] {
            let once = with_entry(before, launch.entry()).unwrap();
            let read: Value = serde_json::from_str(&once).unwrap();
            assert_eq!(read["mcpServers"]["scanopy"], launch.entry(), "{once}");
            assert_eq!(with_entry(&once, launch.entry()).unwrap(), once);
        }
        assert!(with_entry(r#"{"mcpServers":[]}"#, launch.entry()).is_err());

        assert!(with_entry("// comment\n{}", launch.entry()).is_err());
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
        assert!(check_level(&admin, SetupTarget::Daemon).is_ok());
        assert!(check_level(&admin, SetupTarget::Server).is_err());
        assert!(check_level(&tools(UserOrgPermissions::Owner), SetupTarget::Server).is_ok());
        assert!(check_level(&tools(UserOrgPermissions::Viewer), SetupTarget::Daemon).is_err());
    }

    /// Claude Code and Codex don't read a settings block, and Cursor has no command.
    #[test]
    fn a_refused_agent_is_connected_by_hand_the_way_it_can_be() {
        let by_hand = |refused: Vec<AiClient>, set_up| {
            let install = AgentInstall {
                args: McpInstallArgs {
                    key: None,
                    server_url: None,
                    set_up,
                },
                launch: Launch::for_exe("/usr/local/bin/scanopy".into(), Path::new("/keys")),
                server: None,
                found: Vec::new(),
                added: Vec::new(),
                refused,
            };
            install.by_hand().unwrap()
        };
        let codex = by_hand(vec![AiClient::Codex], None);
        assert!(codex.contains("codex mcp add scanopy") && !codex.contains("mcpServers"));
        let cursor = by_hand(vec![AiClient::Cursor], None);
        assert!(cursor.contains("mcpServers") && !cursor.contains("mcp add"));

        // The app offers the manual steps only during a setup.
        let daemon = by_hand(Vec::new(), Some(SetupTarget::Daemon));
        assert!(daemon.contains(prompt(SetupTarget::Daemon)));
        assert!(daemon.contains("Set up manually") && !cursor.contains("Set up manually"));
    }

    #[test]
    fn a_refused_key_and_an_unusable_server_fail_differently() {
        let failure = |status| {
            let answer = ErrorAnswer {
                status,
                message: String::new(),
            };
            connection_failure(&anyhow::Error::new(answer))
        };
        assert_eq!(
            failure(StatusCode::UNAUTHORIZED),
            InstallFailure::KeyRejected
        );
        assert_eq!(failure(StatusCode::FOUND), InstallFailure::CommandInvalid);
        assert_eq!(
            failure(StatusCode::BAD_GATEWAY),
            InstallFailure::Unreachable(NetworkProblem::ServerError)
        );
    }

    #[test]
    fn an_agent_starts_a_kept_copy_once_npms_cache_is_gone() {
        let (cache, keys) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let cached = cache.path().join("_npx").join("scanopy");
        std::fs::create_dir(cached.parent().unwrap()).unwrap();
        for release in ["old", "new"] {
            std::fs::write(&cached, release).unwrap();
            let launch = Launch::for_exe(cached.clone(), keys.path());
            launch.keep().unwrap();
            assert_eq!(std::fs::read_to_string(&launch.command).unwrap(), release);
            assert!(!is_npx_copy(Path::new(&launch.command)));
        }
    }
}

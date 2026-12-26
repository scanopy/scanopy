//! `scanopy-daemon install` / `uninstall` / `restart` / `list` — a single install engine shared across all
//! desktop operating systems.
//!
//! One config model, one engine. The **only** configuration input is the same connection/identity
//! flags the daemon already parses ([`DaemonArgs`](crate::daemon::shared::config::DaemonArgs)); the
//! installer feeds them straight to [`AppConfig::load`] and persists the result with
//! [`ConfigStore::persist`]. There is no blob and no second config store.
//!
//! Install performs three steps, in order:
//! 1. **Place the binary** — copy the running executable to the platform location.
//! 2. **Write `config.json`** — the full merged config, including secrets.
//! 3. **Register a system service** — systemd / launchd / Windows SCM.
//!
//! The registered service runs `<binary> --config-dir <dir> --log-file <file>` and reads everything
//! else from `config.json`, so credentials never land in a unit file, plist, or process arguments.
//!
//! ## Slots
//!
//! A host can run several daemons. Each install owns a **slot** — a config directory plus the
//! service id derived from it — allocated once and never renamed. The first install on a host takes
//! the default slot (`scanopy-daemon`, the paths every single-daemon host has always used);
//! additional installs take `scanopy-daemon-2`, `-3`, … A slot is deliberately *not* the daemon's
//! name: the name is assigned by the server and only known after the handshake (at which point the
//! daemon caches it, along with its server-assigned id, into the slot's `config.json`), and it can
//! be changed in the UI afterwards. Slots stay put; names are what we show and match on.
//!
//! Because the install command carries no identity, the installer resolves which slot a command
//! means: an explicit `--instance`, else the slot already holding that api key, else the only slot,
//! else it asks. Nothing here overwrites an existing daemon without a selector, a key match, or an
//! answer — a non-interactive shell allocates a new slot rather than guessing.
//!
//! Uninstall reverses install (service → config → binary) and is idempotent: removing a daemon that
//! was never installed succeeds with a "nothing to remove" message.
//!
//! Restart restarts one install's service, so it runs whatever binary is now on disk. The server's
//! upgrade command uses it with `--instance <daemon id>` after downloading the new binary.

use anyhow::{Context, Result};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::daemon::shared::config::{
    AppConfig, ConfigStore, DaemonCommand, InstallArgs, RestartArgs, UninstallArgs,
    config_file_with_site_names,
};
use crate::server::daemons::r#impl::base::DaemonMode;

mod connect;
pub mod diagnose;
pub mod download;
pub mod install;
mod port_report;
mod prompt;
pub mod upgrade;
use prompt::{ambiguous_target_prompt, installed_summary};

mod restart;
#[cfg(test)]
pub(crate) use restart::restart_target;
use restart::run_restart;

pub(crate) mod uninstall;
use uninstall::run_uninstall;
#[cfg(test)]
use uninstall::uninstall_targets;

use crate::installer::service_manager::{self as platform, ServiceSpec};

/// The default slot; kept unnamespaced for backward compatibility (see
/// [`AppConfig::get_config_path_for_name`]).
const DEFAULT_NAME: &str = "scanopy-daemon";

#[cfg(target_family = "windows")]
const BINARY_FILE_NAME: &str = "scanopy-daemon.exe";
#[cfg(not(target_family = "windows"))]
const BINARY_FILE_NAME: &str = "scanopy-daemon";

/// One Scanopy daemon installed on this host, as discovered on disk.
#[derive(Debug, Clone)]
pub struct Installed {
    /// Config directory name — the slot. See the module docs.
    pub slot: String,
    /// The `config.json` this was discovered from.
    pub config_path: PathBuf,
    /// Server-assigned daemon name, cached into the config after the handshake. `None` until the
    /// daemon has successfully registered.
    pub name: Option<String>,
    /// Server-assigned daemon id, cached after the handshake. Nil/absent until then.
    pub daemon_id: Option<Uuid>,
    /// The api key this install holds, used to recognise a re-install of the same daemon.
    pub api_key: Option<String>,
    /// The port this install's daemon listens on. Every daemon runs an HTTP listener, so two on
    /// one host must not share a port.
    pub daemon_port: Option<u16>,
}

/// The fields of a daemon `config.json` the installer needs to identify an install. Deliberately
/// its own all-optional struct rather than [`AppConfig`]: a config written by an older version (or
/// half-written by an interrupted install) must still be discoverable, and deserializing the full
/// struct would fail on any missing required field.
#[derive(serde::Deserialize)]
struct InstalledConfig {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    id: Option<Uuid>,
    #[serde(default)]
    daemon_api_key: Option<String>,
    #[serde(default)]
    daemon_port: Option<u16>,
}

impl Installed {
    fn read(slot: String, config_path: PathBuf) -> Self {
        let parsed = config_file_with_site_names(&config_path)
            .ok()
            .and_then(|c| serde_json::from_str::<InstalledConfig>(&c).ok());
        let (name, daemon_id, api_key, daemon_port) = match parsed {
            Some(c) => (
                c.name,
                c.id.filter(|id| !id.is_nil()),
                c.daemon_api_key,
                c.daemon_port,
            ),
            None => (None, None, None, None),
        };
        Self {
            slot,
            config_path,
            name,
            daemon_id,
            api_key,
            daemon_port,
        }
    }

    pub fn service_id(&self) -> String {
        service_id(&self.slot)
    }

    /// What to call this daemon in output: its server-assigned name once it has connected.
    ///
    /// Keyed on the cached id rather than the name, because an install that has not completed a
    /// handshake yet still carries the *default* name — reporting that would name a daemon the
    /// operator never chose, and read as though the wrong install were being touched.
    pub(crate) fn label(&self) -> String {
        match (&self.name, self.daemon_id) {
            (Some(name), Some(_)) => name.clone(),
            _ => format!("{} (not yet connected)", self.slot),
        }
    }

    /// Whether `selector` — a daemon name, slot, service id, or daemon id — names this install.
    fn matches(&self, selector: &str) -> bool {
        let selector = selector.trim();
        let eq = |candidate: &str| candidate.eq_ignore_ascii_case(selector);
        eq(&self.slot)
            || eq(&self.service_id())
            || self.name.as_deref().is_some_and(eq)
            || self.has_id(selector)
    }

    fn has_id(&self, selector: &str) -> bool {
        self.daemon_id.is_some() && Uuid::parse_str(selector.trim()).ok() == self.daemon_id
    }

    /// Whether an install command puts a different daemon in this one's slot. A command without a
    /// key reconfigures this daemon. One that names it by id changes its key, and it stays the same
    /// daemon: forgetting the id would leave nothing for that command to find when it runs again.
    fn is_replaced_by(&self, selector: Option<&str>, command_key: Option<&str>) -> bool {
        command_key.is_some_and(|key| !key.is_empty() && self.api_key.as_deref() != Some(key))
            && !selector.is_some_and(|selector| self.has_id(selector))
    }
}

/// Which slot an `install` command is for.
#[derive(Debug, PartialEq, Eq)]
enum SlotTarget {
    /// An install that already exists, by index into the discovered list.
    Existing(usize),
    /// A slot that does not exist yet.
    New(String),
}

/// The outcome of resolving an `install` command against what is already installed. `Ambiguous`
/// means the command could equally be a second daemon or a re-key of an existing one — only the
/// operator knows which, so the caller asks (or, with nowhere to ask, takes the non-destructive
/// route).
#[derive(Debug, PartialEq, Eq)]
enum Resolution {
    Resolved(SlotTarget),
    Ambiguous,
}

/// Decide which slot an install command targets, without touching the filesystem or the terminal.
///
/// Ordered so that the destructive outcome is never reached by inference: an explicit selector
/// wins, then an exact api-key match (the same daemon being re-installed or upgraded), then the
/// trivial case of a host with nothing installed. Anything left is genuinely ambiguous.
fn resolve_install_target(
    installed: &[Installed],
    selector: Option<&str>,
    name: Option<&str>,
    api_key: Option<&str>,
) -> Result<Resolution> {
    // A selector names the install to act on *if it is here*. It is not an assertion that it is:
    // the same command reinstalls a daemon onto a rebuilt host, where nothing matches yet and
    // refusing would leave the operator with a command they cannot run. So an unmatched selector
    // falls through to the ordinary resolution below (the caller reports it) rather than failing.
    if let Some(selector) = selector
        && let Some(index) = installed.iter().position(|i| i.matches(selector))
    {
        return Ok(Resolution::Resolved(SlotTarget::Existing(index)));
    }

    // Back-compat: installs predating slots took their `--name` as the slot. While a name like
    // that still identifies an install here, a command carrying it means *that* install — without
    // this, a provisioning script that has always passed `--name` would stack up a new slot every
    // time its key was rotated. `--name` is not a selector for anything else: a name matching no
    // slot (any first install, since the command no longer carries one) just falls through.
    if let Some(name) = name
        && let Some(index) = installed.iter().position(|i| i.slot == name)
    {
        return Ok(Resolution::Resolved(SlotTarget::Existing(index)));
    }

    if let Some(key) = api_key.filter(|k| !k.is_empty())
        && let Some(index) = installed
            .iter()
            .position(|i| i.api_key.as_deref() == Some(key))
    {
        return Ok(Resolution::Resolved(SlotTarget::Existing(index)));
    }

    if installed.is_empty() {
        return Ok(Resolution::Resolved(SlotTarget::New(
            DEFAULT_NAME.to_string(),
        )));
    }

    Ok(Resolution::Ambiguous)
}

/// The next unused slot: the default one if free, else `scanopy-daemon-2`, `-3`, …
fn next_free_slot(installed: &[Installed]) -> String {
    let taken = |slot: &str| installed.iter().any(|i| i.slot == slot);
    if !taken(DEFAULT_NAME) {
        return DEFAULT_NAME.to_string();
    }
    (2..)
        .map(|n| format!("{DEFAULT_NAME}-{n}"))
        .find(|slot| !taken(slot))
        .expect("an unused slot always exists")
}

/// The port another install on this host has already claimed, if any.
///
/// Every daemon runs an HTTP listener, and the default bind is `0.0.0.0`, so the first daemon on a
/// host claims its port on every address — a second one binding the same port exits with "Address
/// already in use" and its service crash-loops. The install itself succeeds, so the failure only
/// shows up as a daemon that never connects.
fn port_conflict(installed: &[Installed], slot: &str, port: u16) -> bool {
    installed
        .iter()
        .any(|i| i.slot != slot && i.daemon_port == Some(port))
}

/// The lowest port at or above the daemon default that no other install has claimed.
fn next_free_port(installed: &[Installed], slot: &str) -> u16 {
    let default = AppConfig::default().daemon_port;
    (default..)
        .find(|port| !port_conflict(installed, slot, *port))
        .expect("a free port always exists below u16::MAX")
}

/// A trailing summary of what is installed, for error messages. Empty when nothing is.
fn describe_installed(installed: &[Installed]) -> String {
    if installed.is_empty() {
        return " No Scanopy daemons are installed here.".to_string();
    }
    let mut out = String::from("\nInstalled on this host:");
    for entry in installed {
        out.push_str(&format!(
            "\n  {} (service {})",
            entry.label(),
            entry.service_id()
        ));
    }
    out.push_str("\nRun `scanopy-daemon list` for details.");
    out
}

/// Dispatch an `install`/`uninstall`/`restart`/`list`/`licenses` subcommand.
pub async fn run_command(command: DaemonCommand) -> Result<()> {
    match command {
        DaemonCommand::Install(args) => install::run_install(args, None).await,
        DaemonCommand::Uninstall(args) => run_uninstall(args).await,
        DaemonCommand::Restart(args) => run_restart(args),
        DaemonCommand::List => run_list(),
        DaemonCommand::Licenses => {
            // Bare binaries (get.scanopy.net, install.sh, the standalone .exe) ship with no other
            // file, so the notices travel inside the binary. `make third-party-notices` writes it.
            print!(
                "{}",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/THIRD-PARTY-NOTICES.txt"
                ))
            );
            Ok(())
        }
    }
}

fn run_list() -> Result<()> {
    let installed = installed_daemons();
    if installed.is_empty() {
        println!("No Scanopy daemons are installed on this host.");
        return Ok(());
    }

    println!("Scanopy daemons installed on this host:\n");
    for entry in &installed {
        println!("  {}", entry.label());
        println!("    Service: {}", entry.service_id());
        println!("    Config:  {}", entry.config_path.display());
        if let Some(id) = entry.daemon_id {
            println!("    ID:      {id}");
        }
    }
    println!(
        "\nTarget one with `install --instance <name>`, `restart --instance <name>` or \
         `uninstall --name <name>`.\
         \nA name, service id, or daemon id all work."
    );
    Ok(())
}

/// Ask which daemon an ambiguous install command is for: an additional daemon alongside the
/// existing install(s), or a replacement for one of them. With no terminal to ask on, take the
/// only non-destructive option — a new slot — and say so, since the alternative would silently
/// overwrite a working daemon's credentials.
fn choose_ambiguous_target(installed: &[Installed], interactive: bool) -> Result<String> {
    if !interactive {
        let slot = next_free_slot(installed);
        println!(
            "{}\n\nThe API key in this command is for a different daemon, so it is installed as an \
             additional daemon in slot '{slot}'.\n\
             To replace an existing daemon instead, re-run the command with \
             `--instance <name>` (see `scanopy-daemon list`).",
            installed_summary(installed).trim_end()
        );
        return Ok(slot);
    }

    print!("{}", ambiguous_target_prompt(installed));
    std::io::stdout().flush().ok();

    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .context("Failed to read your choice")?;
    let answer = answer.trim();

    if answer.is_empty() || answer.eq_ignore_ascii_case("n") {
        return Ok(next_free_slot(installed));
    }
    let choice: usize = answer
        .parse()
        .ok()
        .filter(|c| (1..=installed.len()).contains(c))
        .with_context(|| {
            format!("'{answer}' is not one of the choices. Type n or a number from the list above.")
        })?;
    Ok(installed[choice - 1].slot.clone())
}

/// Delete a file that a service may only just have released.
///
/// Deregistering a service asks the platform to stop it and returns before it necessarily has:
/// `sc stop` is asynchronous. Windows refuses to delete an image while a process still runs it, so
/// removing the binary immediately after can fail purely on timing — a race that would otherwise
/// fail the whole uninstall. Retry briefly rather than reporting a failure the user can fix by
/// running the same command again a second later. A file that is already gone is a success. Up to 10
/// seconds: a server, with its database pool and listeners to close, takes longer to exit than a
/// daemon.
pub(crate) fn remove_file_when_released(path: &Path) -> std::io::Result<()> {
    const ATTEMPTS: u32 = 50;
    for attempt in 0..ATTEMPTS {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if attempt + 1 < ATTEMPTS => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!("the loop returns on its final attempt")
}

/// Where to move a binary that a running daemon may still execute. Every daemon on a host runs the
/// one binary and keeps the image it started from, so an earlier retired copy can itself still be
/// running, and Windows refuses to replace a file in use. Each retirement therefore gets its own
/// name; [`remove_retired_binaries`] clears them once nothing runs them.
fn retired_binary_path(bin_path: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    bin_path.with_extension(format!("{stamp}.old"))
}

/// Delete every retired copy of the daemon's or server's binary beside `bin_path`
/// (`scanopy-daemon*.old`, which includes the single `scanopy-daemon.old` older installers used). A
/// copy a process still executes cannot be deleted on Windows and is left for a later install or
/// restart; those are returned.
pub(crate) fn remove_retired_binaries(bin_path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (
        bin_path.parent(),
        bin_path.file_stem().and_then(|s| s.to_str()),
    ) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(stem) && n.ends_with(".old"))
        })
        .filter(|path| std::fs::remove_file(path).is_err())
        .collect()
}

/// Copy the running executable to `dest`, with an already-in-place fast path. Idempotent.
///
/// The binary is staged beside `dest` and renamed into place rather than copied over it. Every
/// daemon on a host shares one binary, so by the time a second one is installed — or an existing
/// one is upgraded from a freshly downloaded copy — `dest` is the image a running service is
/// executing. Writing to it directly fails there: `ETXTBSY` on Unix, a sharing violation on
/// Windows. Renaming swaps the directory entry instead, which both platforms allow: the running
/// daemon keeps the inode it started from and picks the new binary up when it next restarts.
pub(crate) fn place_binary(dest: &Path) -> Result<()> {
    let src = std::env::current_exe().context("Failed to locate the running executable")?;
    place_binary_from(&src, dest)
}

/// Install `src`, such as a binary the installer just downloaded, at `dest`, the same way as
/// [`place_binary`].
pub(crate) fn place_binary_from(src: &Path, dest: &Path) -> Result<()> {
    if let (Ok(s), Ok(d)) = (src.canonicalize(), dest.canonicalize())
        && s == d
    {
        println!("Binary already in place at {}.", dest.display());
        return Ok(());
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }

    // Stage in the destination directory, so the rename below is same-filesystem (and therefore
    // atomic) rather than a cross-device copy.
    let staged = dest.with_extension("new");
    copy_to_new_file(src, &staged)
        .with_context(|| format!("Failed to copy binary to {}", staged.display()))?;

    // Windows refuses to *replace* a file that is currently executing, but it will let it be
    // renamed out of the way first. The retired copy can only be deleted once nothing is running
    // it, so clearing it below is best-effort.
    #[cfg(target_family = "windows")]
    if dest.exists() {
        std::fs::rename(dest, retired_binary_path(dest)).with_context(|| {
            format!(
                "Failed to move the running binary aside at {}",
                dest.display()
            )
        })?;
    }

    std::fs::rename(&staged, dest)
        .with_context(|| format!("Failed to move binary into place at {}", dest.display()))?;

    remove_retired_binaries(dest);

    println!("Installed binary to {}.", dest.display());
    Ok(())
}

/// Copy the program `src` to `dest`, as a file this call creates. Another account may be able to write
/// to the folder: a link it left at `dest` would lead an administrator to overwrite another file, and
/// a pipe would block.
fn copy_to_new_file(src: &Path, dest: &Path) -> std::io::Result<()> {
    let mut program = std::fs::File::open(src)?;
    match std::fs::remove_file(dest) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = std::fs::File::create_new(dest)?;
    std::io::copy(&mut program, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Bail with the platform-specific elevated re-invocation hint when not running as root/admin.
fn require_elevation(action: &str) -> Result<()> {
    if platform::is_elevated() {
        return Ok(());
    }
    eprintln!("{}", platform::elevation_hint());
    anyhow::bail!("Insufficient privileges: re-run the {action} command with elevated permissions")
}

/// The service an installed slot runs as, at the platform's default binary location.
fn system_service_spec(slot: &str) -> ServiceSpec {
    ServiceSpec {
        service_id: service_id(slot),
        display_name: display_name(slot),
        bin_path: platform::default_bin_dir().join(BINARY_FILE_NAME),
        launchd_label: launchd_label(slot),
        config_dir: system_config_dir(slot),
        log_file: AppConfig::default_system_log_path(slot),
    }
}

/// Service/unit identifier for a slot. The default slot keeps its bare id for backward
/// compatibility; every other slot is namespaced under the `scanopy-daemon-` prefix — which the
/// allocated `scanopy-daemon-2`, `-3`, … already carry, so they are their own service id.
///
/// The server calls this too, to name the service of a daemon installed before slots, whose slot
/// is its name.
pub(crate) fn service_id(slot: &str) -> String {
    if slot == DEFAULT_NAME || is_numbered(slot) {
        slot.to_string()
    } else {
        format!("scanopy-daemon-{slot}")
    }
}

/// Whether `slot` is one of the installer-allocated `scanopy-daemon-<n>` slots. A pre-slot install
/// named after its daemon (`scanopy-daemon-edge`) is *not* one, and keeps the doubled service id it
/// was registered under, so it stays removable.
fn is_numbered(slot: &str) -> bool {
    slot.strip_prefix(&format!("{DEFAULT_NAME}-"))
        .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
}

/// launchd label (reverse-DNS) for a slot. The default slot keeps the bare label; every other slot
/// is suffixed with it. Defined here rather than in the macOS module so the server can name a
/// pre-slot daemon's job, as it does with [`service_id`].
pub(crate) fn launchd_label(slot: &str) -> String {
    if slot == DEFAULT_NAME {
        "com.scanopy.daemon".to_string()
    } else {
        format!("com.scanopy.daemon.{slot}")
    }
}

fn display_name(slot: &str) -> String {
    if slot == DEFAULT_NAME {
        "Scanopy Daemon".to_string()
    } else {
        let suffix = slot
            .strip_prefix(&format!("{DEFAULT_NAME}-"))
            .unwrap_or(slot);
        format!("Scanopy Daemon ({suffix})")
    }
}

/// The system config directory for a slot — a fixed, profile-independent location
/// (`{default_system_config_dir}/{slot}`) that a system service can always resolve. Baked into the
/// service via `--config-dir`, this replaces the old `$HOME`-pinning approach and works uniformly
/// across systemd/launchd/rc.d and the Windows LocalSystem service (which has no `$HOME` lever).
fn system_config_dir(slot: &str) -> std::path::PathBuf {
    AppConfig::default_system_config_dir().join(slot)
}

/// The per-user config directory for a slot, used by `--no-service` installs (the user runs the
/// daemon themselves, under their own profile).
fn profile_config_dir(slot: &str) -> Result<PathBuf> {
    let (_, path) = AppConfig::get_config_path_for_name(Some(slot), None)?;
    path.parent()
        .map(Path::to_path_buf)
        .context("Failed to determine the per-user config directory")
}

/// Every Scanopy daemon installed on this host, ordered with the default slot first.
///
/// Both bases are scanned: the system one that service installs use, and the per-user one that
/// `--no-service` and manual installs use. A slot present in both is reported once (the system
/// config wins, being the one a registered service actually reads).
fn installed_daemons() -> Vec<Installed> {
    let mut found: Vec<Installed> = Vec::new();
    let profile_base = AppConfig::get_config_path_for_name(None, None)
        .ok()
        .and_then(|(_, path)| path.parent().map(Path::to_path_buf));

    for base in [Some(AppConfig::default_system_config_dir()), profile_base]
        .into_iter()
        .flatten()
    {
        for entry in installed_in(&base) {
            if !found.iter().any(|f| f.slot == entry.slot) {
                found.push(entry);
            }
        }
    }

    found.sort_by_key(|entry| (entry.slot != DEFAULT_NAME, entry.slot.clone()));
    found
}

/// The server's integrated daemon on this host, if it has one: the installed daemon listening on
/// the port of the server's `SCANOPY_INTEGRATED_DAEMON_URL`. Its slot and name come from how it
/// was installed and what the server named it, so neither identifies it; the server's own
/// setting does. A server uninstall, upgrade and diagnose all find it here.
pub(crate) fn integrated_daemon() -> Option<Installed> {
    let env = std::fs::read_to_string(crate::installer::server::server_env_file()?).ok()?;
    integrated_daemon_among(&env, installed_daemons())
}

/// The selector an install command means. The server install names its daemon
/// [`INTEGRATED_DAEMON_SELECTOR`], which stops matching once the daemon lands in the default slot
/// and the server renames it; a re-run of that install then means the integrated daemon the
/// server's settings name (`integrated`), so it updates that one instead of asking to add another.
fn install_selector(
    selector: String,
    installed: &[Installed],
    integrated: Option<Installed>,
) -> String {
    use crate::server::license::install_artifacts::INTEGRATED_DAEMON_SELECTOR;
    match integrated {
        Some(daemon)
            if selector == INTEGRATED_DAEMON_SELECTOR
                && !installed.iter().any(|i| i.matches(&selector)) =>
        {
            daemon.slot
        }
        _ => selector,
    }
}

/// The daemon in `installed` on the port the server env file `env` dials its integrated daemon
/// on. None when the server runs without one. Two daemons on one host never share a port, so a
/// daemon installed separately is never taken for it.
fn integrated_daemon_among(env: &str, installed: Vec<Installed>) -> Option<Installed> {
    let port = env
        .lines()
        .find_map(|l| l.trim().strip_prefix("SCANOPY_INTEGRATED_DAEMON_URL="))
        .and_then(|url| url::Url::parse(url.trim().trim_matches('"')).ok())?
        .port_or_known_default()?;
    let default_port = AppConfig::default().daemon_port;
    installed
        .into_iter()
        .find(|i| i.daemon_port.unwrap_or(default_port) == port)
}

/// The installs discoverable under one config base: `<base>/<slot>/config.json`, plus the
/// un-namespaced `<base>/config.json` that the default slot has always used in a user profile.
fn installed_in(base: &Path) -> Vec<Installed> {
    let mut found = Vec::new();

    let default_config = base.join("config.json");
    if default_config.is_file() {
        found.push(Installed::read(DEFAULT_NAME.to_string(), default_config));
    }

    let Ok(entries) = std::fs::read_dir(base) else {
        return found;
    };
    for entry in entries.flatten() {
        let config_path = entry.path().join("config.json");
        if !config_path.is_file() {
            continue;
        }
        let Some(slot) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !found.iter().any(|f: &Installed| f.slot == slot) {
            found.push(Installed::read(slot, config_path));
        }
    }

    found
}

#[cfg(test)]
mod tests;

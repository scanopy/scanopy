//! `install`: the daemon's install as runner steps, each reporting its stage to the daemon's
//! server.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;

use super::connect::{DaemonConnects, DaemonStarts, ServerAccepts};
use super::port_report::{PortReport, PortReporter};
use super::*;
use crate::daemon::shared::config::{DAEMON_API_KEY_VAR, DaemonArgs};
use crate::installer::cli::{KeepCli, runs_through_npx};
use crate::installer::data_folder::{LimitDataFolder, limit_data_folder};
use crate::installer::diagnostics::Diagnostics;
use crate::installer::download::ReleaseSource;
use crate::installer::key_file::read_key;
use crate::installer::preflight::{self, Elevated, ServiceManagerPresent};
use crate::installer::report::{InstallFailure, InstallReportRequest, InstallStage, InstallTarget};
use crate::installer::runner::{
    Install, InstallContext, InstallStep, Platform, Reporter, StepError, StepResultExt,
};
use crate::server::daemons::r#impl::install_artifacts::{UNIX_DAEMON, WINDOWS_DAEMON};
use crate::server::shared::env_file::EnvSettings;
use crate::server::shared::trusted_ca::TrustedCaBundle;

/// The path the daemon's server takes install reports on.
pub const INSTALL_REPORT_PATH: &str = "/api/daemons/install-report";

/// What the daemon install steps read and fill in.
pub struct DaemonInstall {
    pub args: DaemonArgs,
    pub no_service: bool,
    pub bin_dir: Option<PathBuf>,
    /// Where to download the daemon binary from. `None` installs the running binary, as
    /// `scanopy-daemon install` does.
    pub download: Option<ReleaseSource>,
    /// The downloaded binary, once the download step has run.
    binary: Option<PathBuf>,
    download_dir: Option<tempfile::TempDir>,
    plan: Option<Plan>,
    /// Offers a ServerPoll install's reports on the daemon's port for the server to collect.
    /// `None` when the command names a server to send them to, or has no key.
    pub(super) port_report: Option<Arc<PortReport>>,
    /// The daemon log's length before this install started the service. A failure prints only what
    /// came after it, since an earlier install's lines stay in a kept log.
    pub(super) log_start: u64,
}

/// What resolving the command against this host settled.
struct Plan {
    slot: String,
    installed: Vec<Installed>,
    config: AppConfig,
    config_dir: PathBuf,
}

impl DaemonInstall {
    pub fn new(args: InstallArgs, download: Option<ReleaseSource>) -> Self {
        let port_report = match (&args.args.server_url, &args.args.daemon_api_key) {
            (None, Some(key)) => Some(Arc::new(PortReport::new(key))),
            _ => None,
        };
        // A ServerPoll command names the port the server dials, so a failure before the command
        // resolves still has somewhere to wait for the server.
        if let (Some(port_report), Some(port)) = (&port_report, args.args.daemon_port) {
            port_report.offer_port(port);
        }
        Self {
            args: args.args,
            no_service: args.no_service,
            bin_dir: args.bin_dir,
            download,
            binary: None,
            download_dir: None,
            plan: None,
            port_report,
            log_start: 0,
        }
    }

    fn plan(&self) -> &Plan {
        self.plan
            .as_ref()
            .expect("the resolve step runs before every step that reads the plan")
    }

    fn bin_path(&self) -> PathBuf {
        self.bin_dir
            .clone()
            .unwrap_or_else(platform::default_bin_dir)
            .join(BINARY_FILE_NAME)
    }

    /// Save what this host recorded about the failed install for a bug report. The service's log
    /// and record exist only once the install got as far as registering it.
    fn save_diagnostics(&self, err: &StepError) {
        let mut diagnostics = Diagnostics::new(InstallTarget::Daemon);
        diagnostics.failure(err);
        if self.plan.is_some() && !self.no_service && err.failure.stage() >= InstallStage::Service {
            let spec = self.spec();
            diagnostics.log(&spec.log_file, self.log_start);
            diagnostics.service(&spec.service_id, &spec.launchd_label);
        }
        let stored = self
            .plan
            .as_ref()
            .and_then(|p| p.config.daemon_api_key.as_deref());
        let keys = [self.args.daemon_api_key.as_deref(), stored];
        diagnostics.save_and_print(&keys.map(Option::unwrap_or_default));
    }

    pub(super) fn spec(&self) -> ServiceSpec {
        let plan = self.plan();
        ServiceSpec {
            service_id: service_id(&plan.slot),
            display_name: display_name(&plan.slot),
            launchd_label: launchd_label(&plan.slot),
            bin_path: self.bin_path(),
            config_dir: plan.config_dir.clone(),
            log_file: AppConfig::default_system_log_path(&plan.slot),
        }
    }

    /// The steps, in order. The download step runs only for the installer CLI, and the service
    /// steps only when a service is registered.
    pub fn steps(&self) -> Install<Self> {
        let mut steps: Vec<Box<dyn InstallStep<Self>>> = vec![
            Box::new(Elevated),
            Box::new(preflight::OsVersionSupported {
                target: InstallTarget::Daemon,
            }),
            Box::new(ResolveTarget),
            Box::new(DaemonPortFree),
        ];
        if cfg!(windows) && !self.no_service {
            // Before the target step reads the settings an earlier install left there.
            steps.insert(1, Box::new(LimitDataFolder));
        }
        if runs_through_npx() {
            steps.insert(1, Box::new(KeepCli));
        }
        if !self.no_service {
            steps.push(Box::new(ServiceManagerPresent));
        }
        steps.push(Box::new(preflight::RemoteReachable {
            request: |s: &DaemonInstall| s.server_request("/api/health"),
        }));
        steps.push(Box::new(ServerAccepts));
        if self.download.is_some() {
            steps.push(Box::new(Download));
        }
        steps.push(Box::new(PlaceBinary));
        steps.push(Box::new(WriteConfig));
        steps.push(Box::new(RegisterService));
        steps.push(Box::new(DaemonStarts));
        steps.push(Box::new(DaemonConnects));
        Install {
            target: InstallTarget::Daemon,
            steps,
        }
    }

    /// A request to the daemon's server with the client the daemon itself would use. `None`
    /// for a ServerPoll daemon, which the server dials instead.
    fn server_request(&self, path: &str) -> Option<reqwest::RequestBuilder> {
        self.server_url_request(reqwest::Method::GET, path)
    }

    /// The key the daemon connects with: the command's, or the one its config has. `None` for the
    /// server install's own daemon, whose key its server gives it: a server that was just
    /// reinstalled can be new or still starting, and must not fail its own install here.
    fn connection_key(&self) -> Option<&str> {
        let stored = || {
            let plan = self.plan.as_ref().filter(|_| !self.is_integrated())?;
            let polls = plan.config.mode == DaemonMode::DaemonPoll;
            plan.config.daemon_api_key.as_deref().filter(|_| polls)
        };
        self.args.daemon_api_key.as_deref().or_else(stored)
    }

    /// Whether this is the server install's own command for its daemon.
    fn is_integrated(&self) -> bool {
        self.args.instance.as_deref() == Some(INTEGRATED_DAEMON_SELECTOR)
    }

    /// A POST to the daemon's server with the daemon's key, as the daemon sends its own requests.
    /// `None` for a daemon its server dials, and without a [`Self::connection_key`].
    pub(super) fn server_post(&self, path: &str) -> Option<reqwest::RequestBuilder> {
        let key = self.connection_key()?;
        Some(
            self.server_url_request(reqwest::Method::POST, path)?
                .bearer_auth(key)
                .header("X-Daemon-Version", env!("CARGO_PKG_VERSION")),
        )
    }

    fn server_url_request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> Option<reqwest::RequestBuilder> {
        let config = self.plan.as_ref().map(|p| &p.config)?;
        let base = config.server_url.as_deref()?.trim_end_matches('/');
        let client = server_client(config.allow_self_signed_certs, config.trusted_ca.as_deref())?;
        Some(client.request(method, format!("{base}{path}")))
    }

    /// The port the installed daemon listens on.
    pub(super) fn daemon_port(&self) -> u16 {
        self.plan().config.daemon_port
    }

    /// Sends reports to the server named in the command, with the command's key, or offers them
    /// on the daemon's port for a ServerPoll server to collect. `None` when the command has no key.
    ///
    /// Install reports paused: `None` for every command until the Terms of Service update that
    /// allows install reports. To bring them back, return `self.sending_reporter()`.
    pub fn reporter(&self) -> Option<Box<dyn Reporter>> {
        None
    }

    // Install reports paused: kept compiled, and its tests running, so the reports come back by
    // calling it from `reporter` above.
    #[allow(dead_code)]
    fn sending_reporter(&self) -> Option<Box<dyn Reporter>> {
        if let Some(port_report) = &self.port_report {
            return Some(Box::new(PortReporter(port_report.clone())));
        }
        let trusted_ca = self
            .args
            .trusted_ca_bundle
            .as_deref()
            .and_then(|path| TrustedCaBundle::load(path).ok());
        server_reporter(
            self.args.server_url.as_deref()?,
            self.args.daemon_api_key.as_deref()?,
            self.args.allow_self_signed_certs.unwrap_or(false),
            trusted_ca.as_ref(),
        )
    }
}

/// Posts reports to the daemon's server at `server_url` with the daemon's `key`. `None` with an
/// empty key.
pub(crate) fn server_reporter(
    server_url: &str,
    key: &str,
    allow_self_signed_certs: bool,
    trusted_ca: Option<&TrustedCaBundle>,
) -> Option<Box<dyn Reporter>> {
    if key.is_empty() {
        return None;
    }
    let client = server_client(allow_self_signed_certs, trusted_ca)?;
    Some(Box::new(ServerReporter {
        client,
        url: format!("{}{INSTALL_REPORT_PATH}", server_url.trim_end_matches('/')),
        key: key.to_string(),
        gate: Default::default(),
    }))
}

fn server_client(
    allow_self_signed_certs: bool,
    trusted_ca: Option<&TrustedCaBundle>,
) -> Option<reqwest::Client> {
    TrustedCaBundle::apply(
        trusted_ca,
        crate::server::shared::outbound::local_client()
            .danger_accept_invalid_certs(allow_self_signed_certs)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(15)),
    )
    .build()
    .ok()
}

/// Posts each report to the daemon's server with its key. The server takes the daemon's identity
/// from the key, so the report carries none.
struct ServerReporter {
    client: reqwest::Client,
    url: String,
    key: String,
    gate: crate::installer::runner::ReportGate,
}

#[async_trait]
impl Reporter for ServerReporter {
    async fn report(&self, report: InstallReportRequest) {
        if self.gate.closed() {
            return;
        }
        let sent = self
            .client
            .post(&self.url)
            .bearer_auth(&self.key)
            .header("X-Daemon-Version", env!("CARGO_PKG_VERSION"))
            .json(&report)
            .send()
            .await;
        self.gate
            .record(sent.ok().map(|r| r.status()), "the server");
    }
}

/// The key an install command has: from its flag, its key file or the environment. An empty one is
/// none.
fn command_key(args: &mut InstallArgs) -> Result<Option<String>> {
    if let Some(file) = args.daemon_api_key_file.take() {
        return read_key(&file).map(Some);
    }
    let given = |key: &String| !key.is_empty();
    if let Some(key) = args.args.daemon_api_key.take().filter(given) {
        return Ok(Some(key));
    }
    let settings = EnvSettings::read::<AppConfig>()?;
    Ok(settings.var(DAEMON_API_KEY_VAR).filter(given))
}

/// Install a daemon on this host: `scanopy-daemon install`, or `scanopy daemon install` with a
/// download source.
pub async fn run_install(mut args: InstallArgs, download: Option<ReleaseSource>) -> Result<()> {
    args.args.daemon_api_key = command_key(&mut args)?;
    let settings = DaemonInstall::new(args, download);
    let install = settings.steps();
    let reporter = settings.reporter();
    let mut ctx = InstallContext {
        settings,
        platform: Platform::current(),
        reporter,
    };
    let result = install.run(&mut ctx).await;
    if let Err(err) = &result {
        ctx.settings.save_diagnostics(err);
        if let Some(port_report) = &ctx.settings.port_report {
            port_report.wait_for_collection().await;
        }
    }
    result.map_err(|err| {
        anyhow::anyhow!("The install stopped: {}.", {
            use crate::server::shared::types::metadata::TypeMetadataProvider;
            err.failure.name()
        })
    })?;
    println!("Scanopy daemon installed successfully.");
    Ok(())
}

/// Which slot the command is for, and the config it installs.
struct ResolveTarget;

#[async_trait]
impl InstallStep<DaemonInstall> for ResolveTarget {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Reading the install command"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let server_env = if settings.is_integrated() {
            server_env().or_fail(InstallFailure::CommandInvalid)?
        } else {
            None
        };
        let plan = settings.resolve(
            installed_daemons(),
            server_env.as_ref(),
            ctx.platform.interactive,
        )?;
        if plan.config.mode == DaemonMode::ServerPoll
            && let Some(port_report) = &settings.port_report
        {
            port_report.target(plan.config.daemon_port, plan.config_dir.clone());
        }
        settings.plan = Some(plan);
        Ok(())
    }
}

impl DaemonInstall {
    /// The slot the command is for among the `installed` daemons, and the config it installs there.
    /// Writes nothing. `server_env` has the settings of a server installed on this host.
    fn resolve(
        &self,
        installed: Vec<Installed>,
        server_env: Option<&SettingsFile>,
        interactive: bool,
    ) -> Result<Plan, StepError> {
        let mut daemon_args = self.args.clone();

        // Which daemon on this host is this command for? Resolved before anything is read or
        // written, since every path below hangs off the answer.
        let selector = daemon_args.instance.take().map(|s| {
            install_selector(s, &installed, server_env, daemon_args.server_url.as_deref())
        });
        let resolution = resolve_install_target(
            &installed,
            selector.as_deref(),
            daemon_args.name.as_deref(),
            daemon_args.daemon_api_key.as_deref(),
        )
        .or_fail(InstallFailure::CommandInvalid)?;
        let is_unmatched = |s: &&String| !installed.iter().any(|i| i.matches(s));
        let mut unmatched = selector.as_ref().filter(is_unmatched);
        let slot = match resolution {
            Resolution::Resolved(SlotTarget::Existing(index)) => installed[index].slot.clone(),
            Resolution::Resolved(SlotTarget::New(slot)) => slot,
            Resolution::Ambiguous => {
                if let Some(selector) = unmatched.take() {
                    println!("No daemon matching '{selector}' is installed on this host.");
                }
                choose_ambiguous_target(&installed, interactive)
                    .or_fail(InstallFailure::CommandInvalid)?
            }
        };

        let existing = installed.iter().find(|i| i.slot == slot);
        // The only daemon here, taken without anything that names it: a `--name` that isn't its slot
        // named no daemon, and must not rename this one.
        if existing.is_some()
            && selector.is_none()
            && daemon_args.daemon_api_key.is_none()
            && daemon_args.name.as_deref() != Some(slot.as_str())
        {
            daemon_args.name = None;
        }

        // Whether the operator pinned a port. A ServerPoll command always carries one (the
        // server dials that exact port), so it must never be second-guessed below.
        let port_was_requested = daemon_args.daemon_port.is_some();

        // Point the config load at the slot's own config.json, so re-running install against an
        // existing daemon (the reconfigure command) layers over what is already there instead of
        // rebuilding from defaults, which would blank its api key and cached identity. An
        // explicit --config-dir still wins.
        if daemon_args.config_dir.is_none() {
            daemon_args.config_dir = Some(if self.no_service {
                profile_config_dir(&slot).or_fail(InstallFailure::WriteFailed)?
            } else {
                system_config_dir(&slot)
            });
        }
        let config_dir = daemon_args
            .config_dir
            .clone()
            .expect("config_dir was just set");

        // Same config layering the daemon itself uses.
        let identity_args = daemon_args.clone();
        let mut config = AppConfig::load(daemon_args).or_fail(InstallFailure::CommandInvalid)?;

        // Replacing an installed daemon with another daemon's key: the slot's cached identity is
        // the old daemon's, and the server rejects it alongside the new key. Re-running install
        // with the same key keeps it.
        if let Some(existing) = existing
            && existing.is_replaced_by(selector.as_deref(), identity_args.daemon_api_key.as_deref())
        {
            config.forget_server_identity(&identity_args);
        }

        refuse_unconnectable(&config, &identity_args, &config_dir, existing)?;
        if selector.as_deref() == Some(INTEGRATED_DAEMON_SELECTOR)
            && let Some(other) = port_conflict(&installed, &slot, config.daemon_port)
        {
            let free_port = next_free_port(&installed, &slot);
            return Err(integrated_port_taken(other, config.daemon_port, free_port));
        }

        // Keep this daemon off a port another daemon on this host already listens on. A port the
        // operator asked for is left alone: for ServerPoll it is the port the server dials.
        if !port_was_requested && port_conflict(&installed, &slot, config.daemon_port).is_some() {
            config.daemon_port = next_free_port(&installed, &slot);
            println!(
                "Port {} is already used by another daemon on this host; this one will listen on {}.",
                AppConfig::default().daemon_port,
                config.daemon_port
            );
        }

        if let Some(existing) = existing {
            println!("Reconfiguring installed daemon '{}'.", existing.label());
        } else if let Some(selector) = unmatched {
            println!(
                "No daemon matching '{selector}' is installed here yet. Continuing as a fresh install.{}",
                describe_installed(&installed)
            );
        }

        Ok(Plan {
            slot,
            installed,
            config,
            config_dir,
        })
    }
}

/// Refuses a daemon that could never connect. This asks the loaded `config`, which `args` are
/// merged into: the daemon the command means (`existing`) can have its own in another folder than
/// `config_dir`, as with `--no-service`.
fn refuse_unconnectable(
    config: &AppConfig,
    args: &DaemonArgs,
    config_dir: &Path,
    existing: Option<&Installed>,
) -> Result<(), StepError> {
    let has_server = config.server_url.is_some() || config.server_target.is_some();
    // Only DaemonPoll dials out and needs a server URL. ServerPoll is dialed by the server.
    let dials = config.mode == DaemonMode::DaemonPoll;
    let detail = match &config.daemon_api_key {
        // A server gives a key only to a DaemonPoll daemon that waits for it, as the server
        // install's own does.
        None if !(dials && has_server) => {
            let missing = if has_server || args.mode == Some(DaemonMode::ServerPoll) {
                "--daemon-api-key"
            } else {
                "--server-url and --daemon-api-key"
            };
            let elsewhere = existing
                .filter(|i| i.config_path.parent() != Some(config_dir))
                .map(|i| {
                    format!(
                        "\nThe daemon '{}' has its configuration in {}, and this command uses {}.",
                        i.label(),
                        i.config_path.display(),
                        config_dir.join("config.json").display()
                    )
                })
                .unwrap_or_default();
            format!(
                "Missing {missing}: a new daemon needs the key Scanopy shows when you create it. \
                 Run the install command from Discovery > Daemons in Scanopy.{elsewhere}"
            )
        }
        Some(_) if dials && !has_server => format!(
            "Missing --server-url: a DaemonPoll daemon needs a server URL to connect to. Re-run: {}",
            crate::installer::cli::command(
                "daemon install --server-url <url> --daemon-api-key <key>"
            )
        ),
        _ => return Ok(()),
    };
    Err(StepError::new(InstallFailure::CommandInvalid, detail))
}

/// The server dials its own daemon on the port in the command, so the `other` daemon there has to
/// move to `free_port`, also when it is stopped now.
fn integrated_port_taken(other: &Installed, port: u16, free_port: u16) -> StepError {
    // The other daemon's install put `scanopy-daemon` on this host. The `scanopy` CLI can be
    // missing: an offline server install runs without it.
    let program = if cfg!(windows) {
        WINDOWS_DAEMON
    } else {
        UNIX_DAEMON
    };
    let daemon_url = if other.mode == Some(DaemonMode::ServerPoll) {
        "\nChange its Daemon URL in Scanopy to the new port too."
    } else {
        ""
    };
    StepError::new(
        InstallFailure::PortInUse,
        format!(
            "The daemon '{}' on this host uses port {port}, which this server's own daemon needs. \
             Move it to another port, then run the server install again: \
             {program} install --instance {} --daemon-port {free_port}{daemon_url}",
            other.label(),
            other.slot,
        ),
    )
}

/// No process other than this slot's own daemon listens on its port.
struct DaemonPortFree;

#[async_trait]
impl InstallStep<DaemonInstall> for DaemonPortFree {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the daemon's port is free"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        let plan = ctx.settings.plan();
        let port = plan.config.daemon_port;
        // Reinstalling a running daemon: it holds its own port, which the restart frees.
        let held_by_this_slot = plan
            .installed
            .iter()
            .any(|i| i.slot == plan.slot && i.daemon_port == port);
        if !held_by_this_slot && preflight::port_in_use(port) {
            return Err(StepError::new(
                InstallFailure::PortInUse,
                format!(
                    "another process listens on port {port}. Stop it, or pass --daemon-port with a free port."
                ),
            ));
        }
        Ok(())
    }
}

/// The asset name of the daemon binary for this OS and architecture.
pub fn daemon_asset() -> Result<String, StepError> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os @ ("linux" | "windows" | "freebsd") => os,
        other => {
            return Err(StepError::new(
                InstallFailure::UnsupportedPlatform,
                format!("no daemon release for {other}"),
            ));
        }
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => {
            return Err(StepError::new(
                InstallFailure::UnsupportedPlatform,
                format!("no daemon release for {other}"),
            ));
        }
    };
    let ext = if os == "windows" { ".exe" } else { "" };
    Ok(format!("scanopy-daemon-{os}-{arch}{ext}"))
}

struct Download;

#[async_trait]
impl InstallStep<DaemonInstall> for Download {
    fn stage(&self) -> InstallStage {
        InstallStage::Download
    }
    fn describe(&self) -> &'static str {
        "Downloading the daemon"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        let settings = &mut ctx.settings;
        let Some(source) = settings.download.clone() else {
            return Ok(());
        };
        let asset = daemon_asset()?;
        let dir = tempfile::tempdir().or_fail(InstallFailure::WriteFailed)?;
        let path = source.fetch(&asset, dir.path()).await?;
        settings.binary = Some(path);
        settings.download_dir = Some(dir);
        Ok(())
    }
}

struct PlaceBinary;

#[async_trait]
impl InstallStep<DaemonInstall> for PlaceBinary {
    fn stage(&self) -> InstallStage {
        InstallStage::Place
    }
    fn describe(&self) -> &'static str {
        "Installing the daemon binary"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        let dest = ctx.settings.bin_path();
        match &ctx.settings.binary {
            Some(src) => place_binary_from(src, &dest),
            None => place_binary(&dest),
        }
        .or_fail(InstallFailure::WriteFailed)
    }
}

struct WriteConfig;

#[async_trait]
impl InstallStep<DaemonInstall> for WriteConfig {
    fn stage(&self) -> InstallStage {
        InstallStage::WriteConfig
    }
    fn describe(&self) -> &'static str {
        "Writing the daemon's configuration"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        // A registered service runs under a different profile than this installer, so its config
        // lives at a fixed system path it can always resolve. `--no-service` installs keep the
        // per-user path, since the user runs the daemon themselves.
        let plan = ctx.settings.plan();
        let config_path = plan.config_dir.join("config.json");
        if !ctx.settings.no_service {
            // Again, since the download can take minutes.
            limit_data_folder().or_fail(InstallFailure::WriteFailed)?;
        }
        ConfigStore::new(config_path.clone(), plan.config.clone())
            .persist()
            .await
            .or_fail(InstallFailure::WriteFailed)?;
        println!("    Wrote config to {}", config_path.display());
        Ok(())
    }
}

struct RegisterService;

#[async_trait]
impl InstallStep<DaemonInstall> for RegisterService {
    fn stage(&self) -> InstallStage {
        InstallStage::Service
    }
    fn describe(&self) -> &'static str {
        "Registering the system service"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        let spec = ctx.settings.spec();
        if ctx.settings.no_service {
            println!(
                "    Skipping service registration (--no-service). Start the daemon manually with:\n      {} --config-dir {}",
                spec.bin_path.display(),
                spec.config_dir.display()
            );
            return Ok(());
        }
        // The daemon binds its port when the service starts.
        ctx.settings.log_start = std::fs::metadata(&spec.log_file).map_or(0, |m| m.len());
        if let Some(port_report) = &ctx.settings.port_report {
            port_report.release().await;
        }
        platform::register_service(&spec).or_fail(InstallFailure::ServiceRegisterFailed)?;
        let plan = ctx.settings.plan();
        let started = if plan.installed.iter().any(|i| i.slot == plan.slot) {
            "restarted"
        } else {
            "started"
        };
        println!(
            "    Registered and {started} service '{}'.",
            spec.service_id
        );
        println!(
            "      Config: {}",
            spec.config_dir.join("config.json").display()
        );
        println!("      Logs:   {}", spec.log_file.display());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::shared::config::DaemonCli;
    use crate::server::license::install_artifacts::NATIVE_DAEMON_INSTALL;
    use clap::Parser;
    use serial_test::serial;

    /// A host with these daemons, by slot, port and server address. Each has a key and a name.
    struct Host {
        base: tempfile::TempDir,
        installed: Vec<Installed>,
    }

    const EDGE: (&str, u16, Option<&str>) =
        ("scanopy-daemon", 60073, Some("https://app.scanopy.net"));
    const OFFICE: (&str, u16, Option<&str>) = ("scanopy-daemon-2", 60074, None);

    impl Host {
        fn with(daemons: &[(&str, u16, Option<&str>)]) -> Self {
            let base = tempfile::tempdir().unwrap();
            for (slot, port, server_url) in daemons {
                let mut config = AppConfig::default();
                config.id = Uuid::new_v4();
                config.name = format!("name of {slot}");
                config.daemon_api_key = Some(format!("key of {slot}"));
                config.daemon_port = *port;
                config.server_url = server_url.map(str::to_string);
                config.mode = match server_url {
                    Some(_) => DaemonMode::DaemonPoll,
                    None => DaemonMode::ServerPoll,
                };
                std::fs::create_dir(base.path().join(slot)).unwrap();
                std::fs::write(
                    base.path().join(slot).join("config.json"),
                    serde_json::to_string(&config).unwrap(),
                )
                .unwrap();
            }
            let mut installed = installed_in(base.path());
            installed.sort_by_key(|i| i.slot.clone());
            Self { base, installed }
        }

        /// `install <flags>`, with the config of `slot` as the one it loads.
        fn command(&self, slot: &str, flags: &str) -> DaemonInstall {
            let line = ["scanopy-daemon", "install"].into_iter().chain(
                flags
                    .split_whitespace()
                    .map(|f| if f == "''" { "" } else { f }),
            );
            let Some(DaemonCommand::Install(mut args)) = DaemonCli::parse_from(line).command else {
                panic!("not an install command: {flags}");
            };
            args.args.daemon_api_key = command_key(&mut args).unwrap();
            args.args.config_dir = Some(self.base.path().join(slot));
            DaemonInstall::new(args, None)
        }

        /// What `install <flags>` resolves to here.
        fn install_into(&self, slot: &str, flags: &str) -> Result<Plan, StepError> {
            self.command(slot, flags)
                .resolve(self.installed.clone(), None, false)
        }

        fn refusal(&self, flags: &str) -> StepError {
            match self.install_into("new", flags) {
                Ok(plan) => panic!("{flags} installs into {}", plan.slot),
                Err(refusal) => refusal,
            }
        }
    }

    /// The reported bug: a setting without a key added a second daemon. It changes the only one
    /// here, which keeps its key, server and name. A `--name` that names no slot changes nothing.
    #[test]
    #[serial]
    fn a_command_without_a_key_changes_the_only_daemon() {
        let host = Host::with(&[EDGE]);
        for flags in ["--interfaces eth0", "--interfaces eth0 --name other"] {
            let plan = host.install_into(EDGE.0, flags).unwrap();
            assert_eq!(plan.slot, EDGE.0);
            assert_eq!(plan.config.interfaces, ["eth0"]);
            assert_eq!(plan.config.id, host.installed[0].daemon_id.unwrap());
            assert_eq!(plan.config.name, "name of scanopy-daemon");
            assert_eq!(plan.config.daemon_api_key, host.installed[0].api_key);
            assert_eq!(plan.config.server_url.as_deref(), EDGE.2);
        }
    }

    #[test]
    #[serial]
    fn a_command_without_a_key_that_fits_no_single_daemon_lists_them() {
        for (daemons, flags) in [
            (&[EDGE, OFFICE][..], "--interfaces eth0"),
            (&[EDGE, OFFICE][..], "--interfaces eth0 --instance nope"),
            (&[EDGE][..], "--interfaces eth0 --instance nope"),
        ] {
            let refusal = Host::with(daemons).refusal(flags);
            assert_eq!(refusal.failure, InstallFailure::CommandInvalid);
            for (slot, ..) in daemons {
                assert!(refusal.detail.contains(slot), "{flags}: {refusal}");
            }
            assert!(!refusal.detail.contains("API key"), "{flags}: {refusal}");
        }
    }

    /// A MSI repair passes an empty key and server address with the default slot's name.
    #[test]
    #[serial]
    fn empty_values_keep_the_daemons_key_and_server() {
        let host = Host::with(&[EDGE]);
        let repair = "--name scanopy-daemon --daemon-api-key '' --server-url '' --mode daemon_poll";
        let plan = host.install_into(EDGE.0, repair).unwrap();
        assert_eq!(plan.slot, EDGE.0);
        assert_eq!(plan.config.daemon_api_key, host.installed[0].api_key);
        assert_eq!(plan.config.server_url.as_deref(), EDGE.2);
    }

    #[test]
    #[serial]
    fn a_new_daemon_that_could_never_connect_is_refused() {
        let host = Host::with(&[]);
        for flags in [
            "--interfaces eth0",
            "--mode server_poll --daemon-port 60073",
            "--mode server_poll --server-url https://scanopy.lan",
            "--mode daemon_poll --daemon-api-key ''",
        ] {
            let refusal = host.refusal(flags);
            assert_eq!(refusal.failure, InstallFailure::CommandInvalid, "{flags}");
            assert!(refusal.detail.contains("--daemon-api-key"), "{refusal}");
        }
        for flags in [
            NATIVE_DAEMON_INSTALL,
            "--server-url https://scanopy.lan",
            "--daemon-api-key key",
        ] {
            assert_eq!(host.install_into("new", flags).unwrap().slot, DEFAULT_NAME);
        }

        // The daemon the command means has its config in another folder than the one it loads.
        let host = Host::with(&[EDGE]);
        let refusal = host.refusal("--interfaces eth0");
        let config_path = host.installed[0].config_path.display().to_string();
        assert!(refusal.detail.contains(&config_path), "{refusal}");
    }

    /// The server install adds its own daemon next to another one, unless that one has its port.
    /// Nothing listens here, so the refusal comes from the other daemon's config.
    #[test]
    #[serial]
    fn the_integrated_daemon_gets_its_own_slot_and_port() {
        let plan = Host::with(&[OFFICE]).install_into("new", NATIVE_DAEMON_INSTALL);
        let plan = plan.unwrap();
        assert_eq!(
            (plan.slot.as_str(), plan.config.daemon_port),
            (DEFAULT_NAME, 60073)
        );

        let refusal = Host::with(&[EDGE]).refusal(NATIVE_DAEMON_INSTALL);
        assert_eq!(refusal.failure, InstallFailure::PortInUse);
        assert!(
            refusal.detail.contains("name of scanopy-daemon"),
            "{refusal}"
        );
        assert!(
            refusal
                .detail
                .contains("--instance scanopy-daemon --daemon-port 60074"),
            "{refusal}"
        );
    }

    /// Only a daemon that its server dials has a Daemon URL to change, whether or not its config
    /// has a server address.
    #[test]
    fn only_a_daemon_its_server_dials_is_told_to_change_its_daemon_url() {
        let refusal = |mode: DaemonMode, server_url: Option<&str>| {
            let mut other = Host::with(&[EDGE]).installed.remove(0);
            other.mode = Some(mode);
            other.server_url = server_url.map(str::to_string);
            integrated_port_taken(&other, 60073, 60074).detail
        };
        assert!(refusal(DaemonMode::ServerPoll, EDGE.2).contains("Daemon URL"));
        assert!(!refusal(DaemonMode::DaemonPoll, None).contains("Daemon URL"));
    }

    /// A key in the environment picks the daemon that has it, as the flag does, and an unknown one
    /// is another daemon's. An empty one is none.
    #[test]
    #[serial]
    fn a_key_from_the_environment_is_the_commands_key() {
        let host = Host::with(&[EDGE, OFFICE]);
        let slot_for = |key: &str, dir: &str| {
            let mut slot = None;
            figment::Jail::expect_with(|jail| {
                jail.set_env(DAEMON_API_KEY_VAR, key);
                slot = host
                    .install_into(dir, "--interfaces eth0")
                    .ok()
                    .map(|p| p.slot);
                Ok(())
            });
            slot
        };
        assert_eq!(
            slot_for("key of scanopy-daemon-2", OFFICE.0).as_deref(),
            Some(OFFICE.0)
        );
        assert_eq!(
            slot_for("unknown", "new").as_deref(),
            Some("scanopy-daemon-3")
        );
        assert_eq!(slot_for("", "new"), None);
    }

    /// A setting changed without a key is checked with the key the daemon has. The settings are
    /// saved by the time the connection fails, and the failure says so. The server install's own
    /// daemon isn't checked: its server can be new, or still starting.
    #[tokio::test(start_paused = true)]
    #[serial]
    async fn a_command_without_a_key_is_checked_with_the_stored_one() {
        const UNREACHABLE: (&str, u16, Option<&str>) =
            ("scanopy-daemon", 60073, Some("http://127.0.0.1:9"));
        let host = Host::with(&[UNREACHABLE]);
        let planned = |installed: Vec<Installed>, flags: &str| {
            let mut settings = host.command(UNREACHABLE.0, flags);
            settings.plan = Some(settings.resolve(installed, None, false).unwrap());
            settings
        };

        let mut ctx = InstallContext {
            settings: planned(host.installed.clone(), "--interfaces eth0"),
            platform: Platform::current(),
            reporter: None,
        };
        let failure = DaemonConnects.run(&mut ctx).await.unwrap_err();
        let config_path = host.installed[0].config_path.display().to_string();
        assert!(failure.detail.contains(&config_path), "{failure}");

        let mut integrated = host.installed.clone();
        integrated[0].name = Some(INTEGRATED_DAEMON_SELECTOR.to_string());
        let settings = planned(integrated, NATIVE_DAEMON_INSTALL);
        assert!(settings.server_post("/").is_none());
    }
}

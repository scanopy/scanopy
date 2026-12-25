use axum::{
    Router,
    http::{HeaderValue, Method},
    middleware,
};
use clap::Parser;
use scanopy::{
    daemon::runtime::service::StartupOutcome,
    daemon::shared::api_client::{ConnectionError, connection_problem, record_connection_problem},
    daemon::{
        runtime::{crash_log, types::DaemonAppState},
        shared::{
            config::{AppConfig, ConfigStore, DaemonArgs, DaemonCli},
            handlers::create_router,
            listener::HttpsOrHttpListener,
            middleware::capture_fixtures_middleware,
        },
        utils::base::{DaemonUtils, PlatformDaemonUtils},
    },
    installer::daemon::run_command,
    server::daemons::r#impl::{base::DaemonMode, tls::DaemonTlsKey},
};
use std::{sync::Arc, time::Duration};
use tower::ServiceBuilder;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

fn main() -> anyhow::Result<()> {
    // Parse CLI. The `install`/`uninstall`/`list`/`licenses` subcommands short-circuit here (own logging to
    // stdout); with no subcommand we fall through to running the daemon.
    let cli = DaemonCli::parse();
    if let Some(command) = cli.command {
        return build_runtime()?.block_on(run_command(command));
    }

    // On Windows, when the Service Control Manager launched us (signalled by the hidden `--service`
    // marker that `daemon install` bakes into the service binPath), run under the service control
    // dispatcher: it reports RUNNING/STOPPED to the SCM and maps the STOP control to shutdown. We
    // gate on the marker rather than always probing the SCM, because StartServiceCtrlDispatcher
    // blocks for ~30s before failing when not launched by the SCM — which would stall every
    // foreground run. If the dispatcher unexpectedly reports we're not under the SCM, fall through.
    #[cfg(windows)]
    if cli.service {
        use scanopy::installer::service_manager::windows_scm::{Dispatch, try_dispatch};
        // The service binPath carries the daemon flags (--config-dir, --log-file, ...), so the
        // service re-parses them from the process command line.
        let dispatch = try_dispatch("scanopy-daemon", |shutdown| {
            run_on_runtimes(DaemonCli::parse().run_args, async move {
                let _ = shutdown.await;
            })
        });
        match dispatch {
            Dispatch::RanAsService(result) => return result,
            Dispatch::NotUnderScm => {}
        }
    }

    // Foreground/console: run the daemon, shutting down on Ctrl+C.
    run_on_runtimes(cli.run_args, async {
        let _ = tokio::signal::ctrl_c().await;
    })
}

/// Raise the process open-file-descriptor soft limit toward its hard limit so discovery
/// deep-scan concurrency isn't clamped (macOS' 256 default soft limit leaves too few FDs
/// after reserves, forcing concurrency to 1). Best-effort: logs and continues on failure.
/// No-op on Windows (handle-based, no RLIMIT_NOFILE).
#[cfg(unix)]
fn raise_fd_limit() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    // Generous cap. macOS clamps setrlimit at kern.maxfilesperproc and rejects
    // RLIM_INFINITY, so request min(hard, TARGET) rather than "unlimited".
    const TARGET: u64 = scanopy::daemon::utils::base::TARGET_FD_LIMIT as u64;
    // `None` is no limit. The log shows it as the number the system uses for that.
    #[allow(clippy::unnecessary_cast, reason = "`rlim_t` is signed on FreeBSD")]
    let logged = |limit: Option<u64>| limit.unwrap_or(libc::RLIM_INFINITY as u64);
    let Rlimit {
        current: soft,
        maximum: hard,
    } = getrlimit(Resource::Nofile);
    let desired = hard.map_or(TARGET, |hard| TARGET.min(hard));
    if soft.is_none_or(|soft| soft >= desired) {
        tracing::debug!(
            soft = logged(soft),
            hard = logged(hard),
            "FD limit already sufficient"
        );
        return;
    }
    let raised = Rlimit {
        current: Some(desired),
        maximum: hard,
    };
    match setrlimit(Resource::Nofile, raised) {
        Ok(()) => tracing::info!(
            old_soft = logged(soft),
            new_soft = desired,
            hard = logged(hard),
            "Raised open-file-descriptor limit for scan concurrency"
        ),
        Err(_) => tracing::warn!(
            attempted = desired,
            hard = logged(hard),
            "Failed to raise FD soft limit; deep-scan concurrency may stay low"
        ),
    }
}

#[cfg(not(unix))]
fn raise_fd_limit() {}

/// Start a new or empty log file with a UTF-8 byte-order mark on Windows. Without one, Windows
/// PowerShell's `Get-Content` decodes the file as ANSI and shows the banner's `━` separators (and
/// any other non-ASCII text) as mojibake. An existing file with content is left alone, so the BOM
/// never lands mid-file.
#[cfg(windows)]
fn mark_new_log_file_utf8(path: &std::path::Path) {
    use std::io::Write;
    let is_empty = std::fs::metadata(path)
        .map(|m| m.len() == 0)
        .unwrap_or(true);
    if is_empty
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = file.write_all("\u{FEFF}".as_bytes());
    }
}

#[cfg(not(windows))]
fn mark_new_log_file_utf8(_path: &std::path::Path) {}

fn build_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(4 * 1024 * 1024) // 4MB stack for deep async scanning
        .enable_all()
        .build()?)
}

/// The runtime discovery sessions run on. Kept apart from the control runtime, which serves the
/// API, polls the server and runs the session watchdog, so a session stuck in synchronous code
/// holds only these workers.
fn build_scan_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(4 * 1024 * 1024) // 4MB stack for deep async scanning
        .thread_name("scanopy-scan")
        .enable_all()
        .build()?)
}

/// How long a stop waits for blocking work already started, such as a settings write. A name lookup
/// can take longer, and nothing needs its result any more.
const CONTROL_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Run the daemon on the control runtime, with sessions on the scan runtime, until `shutdown`
/// resolves, also while it is still connecting. The foreground path passes Ctrl+C; the Windows
/// service path passes the SCM stop signal.
fn run_on_runtimes<F: std::future::Future<Output = ()>>(
    run_args: DaemonArgs,
    shutdown: F,
) -> anyhow::Result<()> {
    let control = build_runtime()?;
    let scan = build_scan_runtime()?;
    let result = control.block_on(async {
        tokio::select! {
            result = run_daemon(run_args, scan.handle().clone()) => result,
            () = shutdown => {
                tracing::info!("Shutdown signal received");
                tracing::info!("Daemon stopped");
                Ok(())
            }
        }
    });
    // A session stuck in synchronous code never yields its worker, so exit without waiting on it.
    scan.shutdown_background();
    control.shutdown_timeout(CONTROL_STOP_TIMEOUT);
    result
}

/// Run the daemon. Returns only when it can't start.
async fn run_daemon(
    run_args: DaemonArgs,
    scan_runtime: tokio::runtime::Handle,
) -> anyhow::Result<()> {
    // Load config from the daemon run flags
    let config = AppConfig::load(run_args)?;

    // Initialize tracing with stdout + optional file appender
    let mut log_path = config.resolve_log_path();
    let env_filter = tracing_subscriber::EnvFilter::new(format!(
        "scanopy={lvl},daemon={lvl},events={lvl},pnet_datalink={lvl}",
        lvl = config.log_level
    ));

    // A daemon installed as a Windows service keeps its settings in the data folder. Checked before
    // the log opens, since the check can replace the log.
    let in_data_folder = config
        .config_path
        .as_deref()
        .is_some_and(scanopy::installer::data_folder::in_data_folder);
    let limited = if in_data_folder {
        scanopy::installer::data_folder::limit_data_folder_at_start()
    } else {
        Ok(())
    };

    log_path = log_path.filter(|path| scanopy::installer::data_folder::may_log_to(path, &limited));

    // A log file the daemon can't create falls back to stdout instead of panicking: in a
    // container with `restart: unless-stopped` the panic became a restart loop that never
    // reached the server.
    let mut log_file_error = None;
    let file_appender = log_path.as_ref().and_then(|path| {
        // Create parent directory if it doesn't exist
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        mark_new_log_file_utf8(path);
        let log_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        let log_filename = path
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("scanopy-daemon.log"));
        // Written synchronously, not through `tracing_appender::non_blocking`: its queue is only
        // flushed when its guard drops, which never happens on a crash, an abort or
        // `process::exit`, so the lines just before the process ended were the ones lost.
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::NEVER)
            .filename_prefix(log_filename.to_string_lossy())
            .build(log_dir)
            .map_err(|e| log_file_error = Some((path.clone(), e)))
            .ok()
    });

    tracing_subscriber::registry()
        .with(env_filter)
        .with(
            tracing_subscriber::fmt::layer()
                .fmt_fields(scanopy::server::logging::format::LabelFields)
                .with_ansi(scanopy::server::logging::format::supports_ansi()),
        )
        .with(file_appender.map(|appender| {
            tracing_subscriber::fmt::layer()
                .fmt_fields(scanopy::server::logging::format::LabelFields)
                .with_writer(appender)
                .with_ansi(false)
        }))
        .init();

    if let Some((path, e)) = log_file_error {
        tracing::warn!(
            "Can't write log file {}: {}. Logging to stdout only. Make the folder writable by \
             the daemon, or set --log-file / SCANOPY_LOG_FILE to a writable path.",
            path.display(),
            e
        );
        log_path = None;
    }

    if let Err(e) = limited {
        tracing::error!(
            "Scanopy's data folder isn't limited to administrators: {e:#} Then restart the daemon."
        );
    }

    // From here on, a panic or a native fault leaves "Daemon crashed: ..." in the log.
    crash_log::install(log_path.clone());

    // Raise the open-file-descriptor soft limit before anything opens FDs, so discovery's
    // deep-scan concurrency isn't starved (macOS defaults the soft limit to 256, which
    // forces deep-scan concurrency down to 1 on large scans — every host scans serially).
    raise_fd_limit();

    // Use the path AppConfig::load already resolved (honors --config-dir); don't re-derive, which
    // would re-read $HOME and could point somewhere the config wasn't written.
    let path = config
        .config_path
        .clone()
        .ok_or_else(|| anyhow::anyhow!("config path was not resolved during load"))?;
    let path_str = path.to_str().unwrap_or("<invalid path>");

    // Initialize unified storage with full config
    let config_store = Arc::new(ConfigStore::new(path.clone(), config.clone()));
    let utils = PlatformDaemonUtils::new();

    let daemon_id = config_store.get_id().await?;
    let daemon_name = config_store.get_name().await?;
    // ServerPoll daemons have no server URL (the server dials them), so this must not
    // hard-fail — a `?` here would crash-loop a ServerPoll daemon under the service's
    // KeepAlive before the mode is even checked. It's only needed for the DaemonPoll
    // connect path (guaranteed present there by mode inference) and the banner.
    let server_addr = config_store.get_server_url().await.ok();
    let site_id = config_store.get_site_id().await?;
    let api_key = config_store.get_api_key().await?;
    let mode = config_store.get_mode().await?;
    let interval_secs = config_store.get_heartbeat_interval().await?;
    let interval = Duration::from_secs(interval_secs);
    // Startup banner
    tracing::info!("");
    tracing::info!("   _____                                   ");
    tracing::info!("  / ___/_________ _____  ____  ____  __  __");
    tracing::info!("  \\__ \\/ ___/ __ `/ __ \\/ __ \\/ __ \\/ / / /");
    tracing::info!(" ___/ / /__/ /_/ / / / / /_/ / /_/ / /_/ / ");
    tracing::info!("/____/\\___/\\__,_/_/ /_/\\____/ .___/\\__, /  ");
    tracing::info!("                           /_/    /____/   ");
    tracing::info!("");
    tracing::info!("Scanopy Daemon v{}", env!("CARGO_PKG_VERSION"));
    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    // A daemon that has not completed its handshake has no identity yet — the stored id is
    // `Uuid::nil()` and the server assigns the real one at first contact. Printing the
    // all-zeros UUID reads as a real id, and operators have chased it as one.
    if daemon_id.is_nil() {
        tracing::info!("  Daemon ID:       pending (assigned by the server at first contact)");
    } else {
        tracing::info!("  Daemon ID:       {}", daemon_id);
    }
    tracing::info!("  Name:            {}", daemon_name);
    match &site_id {
        Some(nid) => tracing::info!("  Site ID:         {}", nid),
        None => {
            tracing::info!("  Site ID:         pending (assigned by the server at first contact)")
        }
    }
    tracing::info!("  Config file:     {}", path_str);
    match &log_path {
        Some(p) => tracing::info!("  Log file:        {}", p.display()),
        None => tracing::info!("  Log file:        disabled (stdout only)"),
    }
    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    let state = DaemonAppState::new(config_store.clone(), utils, scan_runtime).await?;
    // Before the HTTP server and the DaemonPoll startup announcement: a scan result saved by a
    // process that exited over a stuck scan reaches the server while it still has the scan running.
    state
        .services
        .discovery_service
        .deliver_pending_terminal()
        .await;
    let runtime_service = state.services.runtime_service.clone();

    // Create HTTP server with config values
    let api_router = create_router(state.clone(), mode).with_state(state);

    // Restrict CORS to server URL origin (defense-in-depth against exposed daemon ports)
    let cors = {
        let server_origin = config_store
            .get_server_url()
            .await
            .ok()
            .and_then(|url| url::Url::parse(&url).ok())
            .map(|u| format!("{}://{}", u.scheme(), u.authority()))
            .and_then(|o| o.parse::<HeaderValue>().ok());

        if let Some(origin) = server_origin {
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
                .allow_headers(Any)
        } else {
            // Fallback: no CORS (same-origin only)
            CorsLayer::new()
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
                .allow_headers(Any)
        }
    };

    let app = Router::new().merge(api_router).layer(
        ServiceBuilder::new()
            .layer(TraceLayer::new_for_http())
            .layer(cors)
            .layer(middleware::from_fn(capture_fixtures_middleware)),
    );

    let bind_addr = format!("{}:{}", config.bind_address, config.daemon_port);
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;

    // Spawn server in background. A ServerPoll daemon also answers HTTPS on this port, with the
    // certificate its server derives from the same key.
    match (mode, &api_key) {
        (DaemonMode::ServerPoll, Some(api_key)) => {
            let tls = DaemonTlsKey::from_api_key(api_key).server_config()?;
            let listener = HttpsOrHttpListener::new(listener, tls)?;
            tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
        }
        _ => {
            tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
        }
    }

    // Configuration summary: how this daemon operates. Every line below is gated on the mode
    // it is actually true for — a DaemonPoll daemon dials out and is never dialled, so a bind
    // address or a URL for it describes nothing it does.
    tracing::info!("Configuration:");
    tracing::info!("  Mode:            {:?}", mode);
    match mode {
        DaemonMode::DaemonPoll => {
            if let Some(addr) = &server_addr {
                tracing::info!("  Connects to:     {}", addr);
            }
        }
        DaemonMode::ServerPoll => {
            tracing::info!("  Listens on:      {}", bind_addr);
            // Only the configured URL is a fact: it is captured on the daemon record at
            // provisioning time, which is the URL the server actually dials — the daemon never
            // self-reports one (`register_with_server` sends `url: None`). The fallback the
            // daemon can compute is its own IP and port over plain http, which a proxy, NAT or
            // TLS terminator makes wrong, so it is not printed as if the server used it. An
            // invented URL here is what sent one operator hunting an empty `daemons.url`
            // column that is empty by design (GH #611).
            if let Some(daemon_url) = config_store.get_daemon_url().await? {
                tracing::info!("  Daemon URL:      {}", daemon_url);
            }
        }
    }
    let ip_addresses = config_store.get_interfaces().await.unwrap_or_default();
    if ip_addresses.is_empty() {
        tracing::info!("  Interfaces:      all (no restriction)");
    } else {
        tracing::info!("  Interfaces:      {}", ip_addresses.join(", "));
    }

    // Deprecation warnings for config values that have moved to server-side settings
    if config.docker_proxy.is_some() {
        tracing::warn!(
            "Deprecated config: docker_proxy, docker_proxy_ssl_cert, docker_proxy_ssl_key, docker_proxy_ssl_chain"
        );
        tracing::warn!("  Docker proxy config will no longer be read from daemon in v0.16.0.");
        tracing::warn!("  Migrate by creating a DockerProxy credential in the Scanopy UI.");
        tracing::warn!("  See: https://scanopy.net/docs/using-scanopy/discovery/");
    }

    if config.use_npcap_arp {
        tracing::warn!(
            "Deprecated config: --use-npcap-arp / SCANOPY_USE_NPCAP_ARP has no effect. Set Use Npcap ARP (Windows) on the scan's Performance tab."
        );
    }

    {
        use scanopy::server::discovery::r#impl::scan_settings::defaults;
        let has_deprecated_scan_settings = config.arp_retries != defaults::arp_retries()
            || config.arp_rate_pps != defaults::arp_rate_pps()
            || config.scan_rate_pps != defaults::scan_rate_pps()
            || config.port_scan_batch_size != defaults::port_scan_batch_size();
        if has_deprecated_scan_settings {
            tracing::warn!(
                "Deprecated config: arp_retries, arp_rate_pps, scan_rate_pps, port_scan_batch_size"
            );
            tracing::warn!(
                "  Scan settings are now configured per-discovery on the server and will no longer be read from daemon in v0.16.0."
            );
            tracing::warn!("  See: https://scanopy.net/docs/using-scanopy/discovery/");
        }
    }

    // Initialize services based on mode
    /// Log a connection error with prescriptive guidance if available.
    fn log_connection_error(e: &anyhow::Error) {
        tracing::warn!("{e}");
        // If the error chain contains a ConnectionError, log its guidance
        if let Some(conn_err) = e.downcast_ref::<ConnectionError>() {
            tracing::warn!("{}", conn_err.cause_and_fix());
        }
    }

    let startup_result: Result<(), ()> = match mode {
        DaemonMode::DaemonPoll => {
            if let Some(api_key) = api_key {
                // A server-provisioned daemon starts with just a 1:1 key and no
                // site id — the server derives its identity from the key and
                // returns it (cached on the register response). Use nil as a
                // placeholder site id; a legacy daemon still passes its own.
                let effective_site_id = site_id.unwrap_or_else(uuid::Uuid::nil);
                tracing::info!(
                    "Connecting to server at {}...",
                    server_addr.as_deref().unwrap_or("<server url>")
                );
                let mut result = runtime_service
                    .initialize_services(effective_site_id, api_key.clone())
                    .await?;

                if let StartupOutcome::ConnectionFailed(ref e) = result {
                    log_connection_error(e);
                    record_connection_problem(config_store.dir(), connection_problem(e));
                    tracing::info!("Retrying connection...");

                    const RETRY_DELAYS: &[u64] = &[5, 10, 20, 40, 60];
                    for (i, &delay) in RETRY_DELAYS.iter().enumerate() {
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                        tracing::info!(
                            "Connection attempt {}/{}...",
                            i + 2,
                            RETRY_DELAYS.len() + 1
                        );
                        result = runtime_service
                            .initialize_services(effective_site_id, api_key.clone())
                            .await?;
                        match &result {
                            StartupOutcome::Ok => {
                                tracing::info!("Connected successfully");
                                break;
                            }
                            StartupOutcome::ConnectionFailed(e) => {
                                tracing::warn!("Still unreachable: {e}");
                                record_connection_problem(
                                    config_store.dir(),
                                    connection_problem(e),
                                );
                                if let Some(conn_err) = e.downcast_ref::<ConnectionError>() {
                                    tracing::warn!("{}", conn_err.cause_and_fix());
                                }
                            }
                            StartupOutcome::AuthFailed(_)
                            | StartupOutcome::VersionRejected(_)
                            | StartupOutcome::OsRejected(_) => {
                                break;
                            }
                        }
                    }
                }

                match result {
                    StartupOutcome::Ok => {
                        record_connection_problem(config_store.dir(), None);
                        Ok(())
                    }
                    StartupOutcome::ConnectionFailed(_) => Err(()),
                    StartupOutcome::AuthFailed(e) => {
                        // Terminal, server-reachable rejection (bad/regenerated key, or the
                        // daemon isn't provisioned). Surface the server's actual reason and let
                        // it speak for itself — it already carries any remedy.
                        tracing::error!("Registration rejected by the server: {e}");
                        Err(())
                    }
                    StartupOutcome::VersionRejected(e) => {
                        // The server rejected this daemon's version as unsupported. This is
                        // terminal — exit non-zero so the service manager surfaces a failure
                        // instead of the process parking 'active (running)' forever. With
                        // Restart=always this becomes a visible restart loop until updated.
                        tracing::error!(
                            "This daemon's version is no longer supported and was rejected by the \
                             server: {e}. Update the daemon binary to the latest version from the \
                             Scanopy UI under Discover > Daemons, then restart. The daemon will not \
                             run until it is updated."
                        );
                        std::process::exit(1);
                    }
                    StartupOutcome::OsRejected(e) => {
                        // Terminal, like a version rejection: the same binary on the same OS will
                        // be refused again, so exit non-zero rather than park.
                        tracing::error!(
                            "The server refused this daemon: {e} Create daemons in the Scanopy UI under \
                             Discover > Daemons. The daemon will not run until this is resolved."
                        );
                        std::process::exit(1);
                    }
                }
            } else if site_id.is_some() {
                tracing::error!(
                    "Daemon is missing an API key. Fix: re-run the install command from the Scanopy UI. Server: {}",
                    server_addr.as_deref().unwrap_or("<server url>")
                );
                Err(())
            } else {
                tracing::info!("Missing site ID — waiting for server to hit /api/initialize...");
                Ok(())
            }
        }
        DaemonMode::ServerPoll => {
            if api_key.is_none() {
                tracing::error!(
                    "ServerPoll daemon has no API key configured. \
                     Configure with the key from provision response."
                );
                Err(())
            } else {
                Ok(())
            }
        }
    };

    // Mode-specific ready message and runtime loop
    match mode {
        DaemonMode::ServerPoll => {
            tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
            tracing::info!("Daemon ready [ServerPoll mode]");
            tracing::info!("  Waiting for the server to poll for status and discovery work");
            tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        }
        DaemonMode::DaemonPoll => {
            tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
            if startup_result.is_ok() {
                tracing::info!("Daemon ready [DaemonPoll mode]");
                tracing::info!(
                    "  Polling the server for discovery work every {}s",
                    interval_secs
                );
            } else {
                tracing::error!(
                    "Daemon NOT ready — fix the issue above and restart the daemon (Ctrl+C to stop)"
                );
            }
            tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

            // Only start polling once successfully connected
            if startup_result.is_ok() {
                tokio::spawn(async move {
                    loop {
                        if let Err(e) = runtime_service.request_work().await {
                            tracing::warn!(
                                "Polling failed: {}. Retrying in {}s...",
                                e,
                                interval_secs
                            );
                            tokio::time::sleep(interval).await;
                        }
                    }
                });
            }
        }
    }

    // Keep the process alive until the caller's shutdown signal ends this.
    std::future::pending().await
}

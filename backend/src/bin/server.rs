use std::{
    collections::HashSet,
    future::Future,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Extension, Router,
    http::{HeaderValue, Method},
    middleware,
};
use clap::Parser;
use reqwest::header::{self, HeaderName};
use scanopy::installer::data_folder::{in_data_folder, limit_data_folder_at_start, may_log_to};
use scanopy::server::metrics::db::DbTimingLayer;
use scanopy::server::shared::outbound::{CspDirective, csp_sources};
use scanopy::server::{
    auth::middleware::{
        demo_mode::demo_mode_middleware, logging::request_logging_middleware,
        rate_limit::rate_limit_middleware, session_gate::session_gate_middleware,
    },
    billing::plans::get_purchasable_plans,
    config::{AppState, DeploymentType, ServerCli, ServerConfig, get_deployment_type},
    daemons::r#impl::install_artifacts::{daemon_bundle_dir, refuse_daemon_bundle},
    github::latest_release::run_latest_release_checks,
    launch::{
        SERVICE_LOG_FILE, ServerCommand, ServerLaunch, enter_env_file, record_startup_error,
        run_install,
    },
    license::middleware::license_guard_middleware,
    organizations::r#impl::base::Organization,
    shared::handlers::factory::{create_public_share_routes, create_router},
    shared::web_assets::{self, WebUi},
    shared::{services::traits::CrudService, storage::filter::StorableFilter},
    shares::handlers::{ShareIndexHtml, share_html_handler},
};
use tower::ServiceBuilder;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};

/// Log target for consistent server logging output
pub const LOG_TARGET: &str = "server";

/// Worker threads get 8 MB of stack instead of tokio's 2 MB, as the daemon's get 4 MB. An unoptimized
/// build lays out each awaited future in the frame of every caller above it, and the ServerPoll
/// poller is the deepest chain the server runs: polling loop, each daemon's poll, drain, entity
/// and progress processing, session update. At 2 MB a debug server aborted with a stack overflow
/// on its first ServerPoll results.
const WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;

fn main() -> anyhow::Result<()> {
    let launch = ServerLaunch::parse();
    if let Some(ServerCommand::Install(args)) = &launch.command {
        return run_install(args);
    }
    // Under the SCM stdout goes nowhere, so a service also logs to a file in its folder.
    let log_file = launch.service.then(|| PathBuf::from(SERVICE_LOG_FILE));
    match &launch.env_file {
        Some(env_file) => {
            if let Err(err) = enter_env_file(env_file) {
                // The folder may not be entered yet, so the log goes beside the env file.
                let beside = env_file.with_file_name(SERVICE_LOG_FILE);
                let may_log = launch.service && may_log_to(&beside, &limit_data_folder_at_start());
                record_startup_error(may_log.then_some(beside.as_path()), &err);
                return Err(err);
            }
        }
        None => {
            let _ = dotenvy::dotenv();
        }
    }

    // On Windows, when the Service Control Manager launched the binary (signalled by `--service`,
    // which `install` bakes into the service's command line), run under its dispatcher: it reports
    // RUNNING and STOPPED and maps the STOP control to a graceful shutdown.
    #[cfg(windows)]
    if launch.service {
        use scanopy::{
            installer::service_manager::windows_scm::{Dispatch, try_dispatch},
            server::launch::SERVICE_ID,
        };
        let service_log_file = log_file.clone();
        let dispatch = try_dispatch(SERVICE_ID, move |shutdown| {
            build_runtime()?.block_on(run(
                ServerLaunch::parse().settings,
                service_log_file,
                async move {
                    let _ = shutdown.await;
                    Ok(())
                },
            ))
        });
        match dispatch {
            Dispatch::RanAsService(result) => return result,
            Dispatch::NotUnderScm => {}
        }
    }

    build_runtime()?.block_on(run(launch.settings, log_file, shutdown_signal()))
}

fn build_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(WORKER_STACK_SIZE)
        .enable_all()
        .build()?)
}

async fn run(
    cli: ServerCli,
    log_file: Option<PathBuf>,
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> anyhow::Result<()> {
    // The Windows service, which alone has a log file, runs from its env file's folder. Checked
    // before the log opens, since the check can replace the log.
    let is_service = log_file.is_some();
    let limited = if is_service {
        limit_data_folder_at_start()
    } else {
        Ok(())
    };
    let log_file = log_file.filter(|path| may_log_to(path, &limited));

    // Load configuration using figment
    let config = ServerConfig::load(cli).inspect_err(|err| {
        record_startup_error(log_file.as_deref(), err);
    })?;
    let listen_addr = format!("0.0.0.0:{}", &config.server_port);
    let web_external_path = config.web_external_path.clone();
    let client_ip_source = config.client_ip_source()?;
    let public_url = config.public_url.clone();
    let log_level = config.log_level.clone();

    // Initialize tracing. Each layer has its own filter: the log level governs what is
    // printed, and the DB timing layer reads sqlx's statement and acquire events whatever the
    // log level.
    let log_filter = || {
        tracing_subscriber::EnvFilter::new(format!(
            "scanopy={lvl},server={lvl},request_log={lvl},events={lvl}",
            lvl = config.log_level
        ))
    };
    // Written synchronously, as the daemon's log file is, so the lines before a crash aren't lost
    // in a queue.
    let log_file_writer = match &log_file {
        Some(path) => Some(
            tracing_appender::rolling::Builder::new()
                .rotation(tracing_appender::rolling::Rotation::NEVER)
                .filename_prefix(path.to_string_lossy())
                .build(".")
                .map_err(|e| anyhow::anyhow!("Can't write {}: {e}", path.display()))?,
        ),
        None => None,
    };
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .fmt_fields(scanopy::server::logging::format::LabelFields)
                .with_ansi(scanopy::server::logging::format::supports_ansi())
                .with_filter(log_filter()),
        )
        .with(log_file_writer.map(|writer| {
            tracing_subscriber::fmt::layer()
                .fmt_fields(scanopy::server::logging::format::LabelFields)
                .with_writer(writer)
                .with_ansi(false)
                .with_filter(log_filter())
        }))
        .with(DbTimingLayer.with_filter(DbTimingLayer::filter()))
        .init();

    let bundle = daemon_bundle_dir();
    let is_outside = is_service && !in_data_folder(&bundle);
    if is_outside || limited.is_err() {
        refuse_daemon_bundle(bundle.clone());
    }
    if is_outside {
        tracing::warn!(
            target: LOG_TARGET,
            "This server gives daemon hosts no files from {}, because the folder is outside Scanopy's \
             data folder. Move server.env and daemon-bundle to %ProgramData%\\Scanopy, then run \
             scanopy-server.exe install --env-file with the new path.",
            bundle.display()
        );
    }
    if let Err(e) = limited {
        tracing::error!(
            target: LOG_TARGET,
            "Scanopy's data folder isn't limited to administrators, so this server gives daemon hosts \
             no files from its daemon-bundle folder: {e:#} Then restart the scanopy-server service."
        );
    }

    let (web_ui, web_ui_warning) = web_assets::resolve(
        web_external_path.as_deref(),
        web_assets::is_embedded(),
        cfg!(debug_assertions),
    );

    // Startup banner
    tracing::info!(target: LOG_TARGET, "");
    tracing::info!(target: LOG_TARGET, "   _____                                   ");
    tracing::info!(target: LOG_TARGET, "  / ___/_________ _____  ____  ____  __  __");
    tracing::info!(target: LOG_TARGET, "  \\__ \\/ ___/ __ `/ __ \\/ __ \\/ __ \\/ / / /");
    tracing::info!(target: LOG_TARGET, " ___/ / /__/ /_/ / / / / /_/ / /_/ / /_/ / ");
    tracing::info!(target: LOG_TARGET, "/____/\\___/\\__,_/_/ /_/\\____/ .___/\\__, /  ");
    tracing::info!(target: LOG_TARGET, "                           /_/    /____/   ");
    tracing::info!(target: LOG_TARGET, "");
    tracing::info!(target: LOG_TARGET, "Scanopy Server v{}", env!("CARGO_PKG_VERSION"));
    tracing::info!(target: LOG_TARGET, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    tracing::info!(target: LOG_TARGET, "Initializing...");
    tracing::info!(target: LOG_TARGET, "  Connecting to database...");

    // Create app state (database + services)
    let state = AppState::new(config).await?;
    tracing::info!(target: LOG_TARGET, "  Database connected, migrations applied");
    tracing::info!(target: LOG_TARGET, "  Services initialized");

    // Remote OIDC logos load from their own hosts, which the CSP must allow. Read from the
    // service so a logo it dropped as invalid opens nothing; paths on this server need no entry.
    let oidc_domains: HashSet<String> = state
        .services
        .oidc_service
        .as_ref()
        .map(|o| o.list_providers())
        .unwrap_or_default()
        .iter()
        .filter_map(|p| {
            p.logo.as_ref().and_then(|u| {
                let url = url::Url::parse(u).ok()?;
                let host = url.host_str()?;

                Some(format!("{}://{}", url.scheme(), host))
            })
        })
        .collect();

    let discovery_service = state.services.discovery_service.clone();
    let billing_service = state.services.billing_service.clone();
    let deployment_type = get_deployment_type(&state.config);

    // Create discovery cleanup task
    // Each tick of these loops runs on its own task. A panic inside one used to end the loop for
    // the life of the process with nothing logged; for the stall sweep that meant no stalled
    // session was ever reaped again. Now a panic costs one tick and is logged.
    let discovery_cleanup_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(300));
        loop {
            interval.tick().await;

            // Check for timeouts (fail sessions running > 10 minutes)
            // discovery_cleanup_state.discovery_manager.check_timeouts(10).await;

            let discovery_service = discovery_cleanup_state.services.discovery_service.clone();
            let tick = tokio::spawn(async move {
                // Clean up old sessions (remove completed sessions > 24 hours old)
                discovery_service.cleanup_old_sessions(24).await;

                // Sweep transient rescan rows whose session never reached a terminal
                // phase (server restart mid-scan). 24h is comfortably past the 6h
                // max_discovery_duration a queued rescan could wait on.
                discovery_service.sweep_orphaned_rescans(24).await;
            });
            if let Err(e) = tick.await {
                tracing::error!(error = %e, "Discovery cleanup tick panicked; continuing");
            }
        }
    });

    // Create stalled discovery cleanup task
    let stalled_discovery_cleanup = discovery_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60)); // Every minute
        loop {
            interval.tick().await;
            let discovery_service = stalled_discovery_cleanup.clone();
            let tick =
                tokio::spawn(async move { discovery_service.cleanup_stalled_sessions().await });
            if let Err(e) = tick.await {
                tracing::error!(error = %e, "Stalled-session sweep panicked; continuing");
            }
        }
    });

    // Create auth session cleanup task
    let auth_cleanup_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15 * 60)); // 15 minutes
        loop {
            interval.tick().await;
            let auth_service = &auth_cleanup_state.services.auth_service;
            auth_service.cleanup_old_login_attempts().await;
            auth_service.cleanup_old_verification_cooldowns().await;
        }
    });

    // Create invite link cleanup task
    let invite_service_cleanup = state.services.invite_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15 * 60)); // 15 minutes
        loop {
            interval.tick().await;
            invite_service_cleanup.cleanup_expired().await;
        }
    });

    // Daemon version distribution gauge. The first tick fires at once, so it is set at boot.
    let version_gauge_service = state.services.daemon_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15 * 60)); // 15 minutes
        let mut previous = std::collections::BTreeSet::new();
        loop {
            interval.tick().await;
            if let Err(e) = version_gauge_service
                .record_daemon_versions(&mut previous)
                .await
            {
                tracing::warn!(error = %e, "Failed to record daemon version gauge");
            }
        }
    });

    // Start daemon polling loop for ServerPoll mode daemons
    let daemon_service = state.services.daemon_service.clone();
    tokio::spawn(async move {
        daemon_service.start_polling_loop().await;
    });

    // Check for inactive daemons and put them on standby (daily)
    let inactivity_service = state.services.daemon_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
        loop {
            interval.tick().await;
            if let Err(e) = inactivity_service.check_daemon_inactivity().await {
                tracing::error!(error = %e, "Failed to check daemon inactivity");
            }
        }
    });

    // Record this version and, if its release notes ask for it, email them.
    // Containers starting together contend on an advisory lock, so this runs
    // once per version per database. Logs failures; never blocks startup.
    let release_notes = state.services.release_notes_service.clone();
    tokio::spawn(async move {
        release_notes.announce_running_version().await;
    });

    // Retention sweeps (daily). Snapshots: deletes snapshots past the per-plan
    // retention window; the FK cascade reaps closed entity rows + topology
    // rows tied to each deleted snapshot. Terms acceptance records: stamps the
    // ones whose user was deleted and deletes them 6 years later.
    let retention_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
        loop {
            interval.tick().await;
            if let Err(e) = retention_state
                .services
                .snapshot_service
                .run_retention(retention_state.config.snapshot_retention_days_override)
                .await
            {
                tracing::error!(error = %e, "Snapshot retention sweep failed");
            }
            if let Err(e) = retention_state
                .services
                .terms_acceptance_service
                .run_retention(scanopy::server::shared::clock::now())
                .await
            {
                tracing::error!(error = %e, "Terms acceptance retention sweep failed");
            }
        }
    });

    // Online license keys that stopped checking in (daily). Check-ins only
    // reach Scanopy Cloud, so the sweep runs there. Ratcheted per silence, so
    // each stop is reported once.
    //
    // Organizations none of whose users signed in for 24 months are warned and then deleted, and
    // a license's check-ins are deleted 12 months after it ends. A self-hosted server never
    // deletes organizations on its own. An installing server that never checked in is deleted
    // 30 days after the setup form created it.
    if deployment_type == DeploymentType::Cloud {
        let silence_organizations = state.services.organization_service.clone();
        let lifecycle = state.services.organization_lifecycle_service.clone();
        let servers = state.services.server_service.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
            loop {
                interval.tick().await;
                let now = scanopy::server::shared::clock::now();
                if let Err(e) = silence_organizations
                    .report_silent_license_check_ins(now)
                    .await
                {
                    tracing::error!(error = %e, "License check-in silence sweep failed");
                }
                if let Err(e) = lifecycle.sweep_inactive_organizations(now).await {
                    tracing::error!(error = %e, "Inactive organization sweep failed");
                }
                if let Err(e) = lifecycle.expire_license_check_ins(now).await {
                    tracing::error!(error = %e, "License check-in retention sweep failed");
                }
                if let Err(e) = servers.expire_installing(now).await {
                    tracing::error!(error = %e, "Installing server retention sweep failed");
                }
            }
        });
    }

    // Setup steps and Issues opening and clearing, on every org, at boot and then hourly. A
    // trialing org's first step left open 24 hours is reported, once. After each hourly sweep the
    // email dispatch pass sends the scheduled emails that are due, each user at most one per pass.
    // A release build runs no pass at boot, so a crash loop can't send a user's deferred emails
    // seconds apart. A debug build runs one after the boot sweep, so a restart in dev sends what's
    // due without waiting an hour.
    {
        let setup = state.services.setup_service.clone();
        let issues = state.services.issue_service.clone();
        let dispatch = state.services.email_dispatch_service.clone();
        tokio::spawn(async move {
            let sweep = |now| {
                let (setup, issues) = (setup.clone(), issues.clone());
                async move {
                    if let Err(e) = setup.sweep_all(now).await {
                        tracing::error!(error = %e, "Setup sweep failed");
                    }
                    if let Err(e) = issues.sweep_all(now).await {
                        tracing::error!(error = %e, "Issue sweep failed");
                    }
                }
            };
            let boot = scanopy::server::shared::clock::now();
            sweep(boot).await;
            if cfg!(debug_assertions)
                && let Err(e) = dispatch.run_pass(boot).await
            {
                tracing::error!(error = %e, "Email dispatch pass failed");
            }
            let hour = Duration::from_secs(60 * 60);
            let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + hour, hour);
            loop {
                interval.tick().await;
                let now = scanopy::server::shared::clock::now();
                sweep(now).await;
                if let Err(e) = dispatch.run_pass(now).await {
                    tracing::error!(error = %e, "Email dispatch pass failed");
                }
            }
        });
    }

    // License key periodic re-validation (every 5 minutes). Only runs when a
    // license key is configured — keyless deployments have no license service.
    if let Some(license_revalidate) = state.license_service.clone() {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(300));
            loop {
                interval.tick().await;
                license_revalidate.revalidate().await;
            }
        });
    }

    // Online license keys fetch their entitlement from Scanopy Cloud at
    // startup and every 6 hours after.
    if let Some(license_check_in) = state.license_service.clone()
        && license_check_in.is_online()
    {
        tokio::spawn(license_check_in.run_check_ins());
    }

    // The Issues read the release check's answer from the same cache the handlers get.
    let app_cache = state.services.app_cache.clone();

    // Self-hosted servers ask GitHub for the latest release at startup and
    // twice a day after, for the upgrade banner. `/config` reads the cache.
    if deployment_type.is_self_hosted() && !state.config.disable_update_check {
        tokio::spawn(run_latest_release_checks(app_cache.clone()));
    }

    tracing::info!(target: LOG_TARGET, "  Background tasks started");

    let (base_router, _openapi) = create_router(state.clone());
    let base_router = base_router.with_state(state.clone());
    tracing::info!(target: LOG_TARGET, "  Routes registered");

    let api_router = match &web_ui {
        WebUi::External { path, .. } => {
            tracing::debug!(target: LOG_TARGET, "  Serving web assets from {:?}", path);
            base_router.fallback_service(
                ServeDir::new(path)
                    .append_index_html_on_directories(true)
                    .fallback(ServeFile::new(path.join("index.html"))),
            )
        }
        WebUi::Embedded => {
            tracing::debug!(target: LOG_TARGET, "  Serving web assets compiled into the binary");
            base_router.fallback(web_assets::fallback_handler)
        }
        WebUi::Disabled => {
            tracing::debug!(target: LOG_TARGET, "  Web assets not configured (API-only mode)");
            base_router
        }
    };

    let session_store = state.session_store.clone();

    let cors = if cfg!(debug_assertions) {
        // Development: Allow localhost with credentials
        CorsLayer::new()
            .allow_origin([
                "http://localhost:5173".parse::<HeaderValue>().unwrap(),
                "http://localhost:60072".parse::<HeaderValue>().unwrap(),
                "http://localhost:60073".parse::<HeaderValue>().unwrap(),
            ])
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT])
            .allow_credentials(true)
    } else {
        // Production: Only allow app and demo origins. API keys are server-side only;
        // browser clients should proxy through their own backend.
        let parsed_url = url::Url::parse(&public_url).expect("Invalid public_url");
        let origin_str = format!("{}://{}", parsed_url.scheme(), parsed_url.authority());
        let public_origin: HeaderValue =
            origin_str.parse().expect("Invalid origin from public_url");
        let demo_origin: HeaderValue = "https://demo.scanopy.net".parse().unwrap();

        CorsLayer::new()
            .allow_origin(AllowOrigin::list([public_origin, demo_origin]))
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT])
            .allow_credentials(true)
    };

    // Permissive CORS for public share routes (used by embeds on customer domains)
    // No allow_credentials — public share routes are unauthenticated
    let public_cors = CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE]);

    let cache_headers = SetResponseHeaderLayer::if_not_present(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate, private"),
    );

    // Security headers
    let content_type_options = SetResponseHeaderLayer::if_not_present(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );

    let referrer_policy = SetResponseHeaderLayer::if_not_present(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );

    let oidc_logo_sources = oidc_domains.iter().cloned().collect::<Vec<_>>().join(" ");

    // Every outside host the browser may reach comes from the browser's outbound connections,
    // so a host with no docs row is refused.
    let csp_value = format!(
        "default-src 'self'; \
        script-src 'self' 'unsafe-inline' {script}; \
        style-src 'self' 'unsafe-inline'; \
        img-src 'self' data: blob: {img} {oidc_logo_sources}; \
        font-src 'self'; \
        connect-src 'self' {connect}; \
        frame-src 'self' {frame}; \
        frame-ancestors 'self'; \
        base-uri 'self'; \
        form-action 'self'",
        script = csp_sources(CspDirective::Script),
        img = csp_sources(CspDirective::Img),
        connect = csp_sources(CspDirective::Connect),
        frame = csp_sources(CspDirective::Frame),
        oidc_logo_sources = oidc_logo_sources
    );

    let csp = SetResponseHeaderLayer::if_not_present(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_str(&csp_value).expect("OIDC values will not change during runtime"),
    );

    // Create main app with all middleware
    let protected_app = Router::new().merge(api_router).layer(
        ServiceBuilder::new()
            .layer(client_ip_source.into_extension())
            .layer(TraceLayer::new_for_http())
            // Gzip for clients that accept it. The default predicate leaves SSE streams, images
            // and tiny bodies alone. The topology bundle is the reason: repetitive JSON several
            // megabytes long on a large site.
            .layer(CompressionLayer::new())
            .layer(cors)
            .layer(session_store)
            .layer(middleware::from_fn_with_state(
                state.clone(),
                rate_limit_middleware,
            ))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                demo_mode_middleware,
            ))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                session_gate_middleware,
            ))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                license_guard_middleware,
            ))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                request_logging_middleware,
            ))
            .layer(Extension(app_cache))
            .layer(cache_headers.clone())
            .layer(content_type_options)
            .layer(referrer_policy)
            .layer(csp),
    );

    // Add HSTS header when secure cookies are enabled (indicates HTTPS is in use)
    let protected_app = if state.config.use_secure_session_cookies {
        protected_app.layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ))
    } else {
        protected_app
    };

    // Public share routes with permissive CORS (embeds on customer domains)
    let (public_share_router, _) = create_public_share_routes().split_for_parts();
    let mut public_share_app: Router<Arc<AppState>> = Router::new().merge(public_share_router);

    // Mount /share/{id} and /share/{id}/embed on the public share app so a
    // per-share, tight CSP applies to the HTML document. The SPA's
    // `PasswordGate` and error views still render client-side. Leaving
    // these to protected_app's fallback ServeDir would ship them with the
    // global (looser) CSP, so we intercept the HTML here.
    // The embedded branch serves the compiled-in copy, so a standalone binary
    // serves share links with the same per-share CSP a container deploy does.
    if let Some(index_html) = web_ui.share_index_html() {
        let share_index = ShareIndexHtml(Arc::new(index_html));

        public_share_app = public_share_app
            .route("/share/{id}", axum::routing::get(share_html_handler))
            .route("/share/{id}/embed", axum::routing::get(share_html_handler))
            .layer(Extension(share_index));
    }

    let public_share_app = public_share_app
        .with_state(state.clone())
        .layer(public_cors)
        .layer(cache_headers.clone())
        .layer(CompressionLayer::new());

    // Permissive CORS for health check (marketing site, uptime monitors, etc.)
    let health_cors = CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods([Method::GET, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE]);

    // Liveness (/api/health): static response, answers "is the process alive?" Must not depend
    // on the DB.
    // Readiness (/api/health/ready): 503 until startup has spawned the background tasks and run
    // one read through the storage layer, then that same read on each request. It answers "can
    // this binary query its database?", which kamal-proxy checks before it moves traffic to a new
    // container (v0.20.0 passed the static check and then failed every query, 2026-11-13). The
    // release compat harness uses it to check the previous binary against a migrated schema.
    // Metrics endpoint is at /api/metrics with external service auth (see factory.rs).
    let storage_ready = Arc::new(AtomicBool::new(false));
    let app = Router::new()
        .route(
            "/api/health",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({
                    "success": true,
                    "data": format!("Scanopy Server {}", env!("CARGO_PKG_VERSION")),
                    "error": null
                }))
            }),
        )
        .route(
            "/api/health/ready",
            axum::routing::get({
                let storage_ready = storage_ready.clone();
                move |axum::extract::State(state): axum::extract::State<Arc<AppState>>| async move {
                    if !storage_ready.load(Ordering::Acquire) {
                        return (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            axum::Json(serde_json::json!({
                                "success": false,
                                "data": null,
                                "error": "starting"
                            })),
                        );
                    }
                    // Fail fast: sqlx's default pool acquire_timeout is 30s, which makes a
                    // down-DB readiness probe look like a hang to callers (k8s, kamal,
                    // compat-check.sh). 5s leaves headroom for cold TCP+TLS handshake to
                    // managed Postgres (e.g., Neon) without flapping on transient blips.
                    let probe =
                        tokio::time::timeout(Duration::from_secs(5), storage_probe(&state)).await;
                    match probe {
                        Ok(Ok(_)) => (
                            axum::http::StatusCode::OK,
                            axum::Json(serde_json::json!({
                                "success": true,
                                "data": "ready",
                                "error": null
                            })),
                        ),
                        Ok(Err(e)) => (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            axum::Json(serde_json::json!({
                                "success": false,
                                "data": null,
                                "error": format!("database unavailable: {}", e)
                            })),
                        ),
                        Err(_) => (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            axum::Json(serde_json::json!({
                                "success": false,
                                "data": null,
                                "error": "database unavailable: probe timed out"
                            })),
                        ),
                    }
                }
            }),
        )
        .with_state(state.clone())
        .layer(health_cors)
        .merge(public_share_app)
        .merge(protected_app);
    let listener = tokio::net::TcpListener::bind(&listen_addr).await?;

    // Spawn server in background. On shutdown it stops accepting connections and lets in-flight
    // requests finish. SSE streams end on the same token, so they don't hold the drain open.
    let server = tokio::spawn({
        let shutdown = state.shutdown.clone();
        async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown.cancelled_owned())
            .await
        }
    });

    // Start discovery scheduler
    discovery_service.start_scheduler().await?;

    // Initialize billing if configured
    if let Some(billing_service) = billing_service {
        billing_service
            .initialize_products(get_purchasable_plans())
            .await?;
        tracing::info!(target: LOG_TARGET, "  Billing service initialized");

        // ONE-SHOT (remove next release): fill license_unpaid_from for sent
        // invoices already open when the column was added. Off the boot path,
        // since it reads Stripe once per invoice-billed license org.
        let billing_service = billing_service.clone();
        tokio::spawn(async move {
            match billing_service.fill_license_unpaid_from().await {
                Ok(filled) => tracing::info!(
                    target: LOG_TARGET,
                    filled,
                    "Filled license_unpaid_from for open sent invoices"
                ),
                Err(error) => tracing::warn!(
                    target: LOG_TARGET,
                    error = %error,
                    "Could not fill license_unpaid_from"
                ),
            }
        });
    }

    // Reconcile self-hosted org plan(s) to the license entitlement. An offline
    // key is env-only, so a key added/changed after orgs were provisioned only
    // takes effect on restart — this is that moment. An online key also
    // reconciles on every entitlement swap. Moves every org onto the
    // license-resolved tier (any direction), idempotently, and only while the
    // license is `Valid`. Cloud has no license service (the key is dropped via
    // `effective_license_key`), so reconciliation never runs there.
    if let Some(license_service) = state.license_service.clone() {
        tracing::info!(target: LOG_TARGET, "  Spawning self-hosted license plan reconciliation task");
        tokio::spawn(async move { license_service.reconcile_plans().await });
    }

    // Configuration summary
    tracing::info!(target: LOG_TARGET, "Configuration:");
    tracing::info!(target: LOG_TARGET, "  Listen:          {}", listen_addr);
    tracing::info!(target: LOG_TARGET, "  Public URL:      {}", public_url);
    tracing::info!(target: LOG_TARGET, "  Log level:       {}", log_level);
    tracing::info!(target: LOG_TARGET, "  Deployment:      {:?}", deployment_type);
    if let Some(contact) = &state.config.server_admin_contact_email {
        tracing::info!(target: LOG_TARGET, "  Admin contact:   {}", contact);
    }
    // Licensing is a self-hosted concept; on cloud the key is ignored entirely,
    // so don't log a (misleading) License line there.
    if deployment_type != DeploymentType::Cloud {
        match &state.license_service {
            None => {
                tracing::info!(target: LOG_TARGET, "  License:         not required (community). To apply a license, set SCANOPY_LICENSE_KEY. Steps: https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial");
            }
            Some(license_service) => {
                let license_status = license_service.current_status().await;
                match &license_status {
                    scanopy::server::license::types::LicenseStatus::Valid(claims) => {
                        let intended_exp = chrono::DateTime::from_timestamp(claims.intended_exp, 0)
                            .map(|d| d.format("%Y-%m-%d").to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        if license_status.in_grace_period() {
                            let hard_exp = chrono::DateTime::from_timestamp(claims.exp, 0)
                                .map(|d| d.format("%Y-%m-%d").to_string())
                                .unwrap_or_else(|| "unknown".to_string());
                            tracing::warn!(
                                target: LOG_TARGET,
                                "  License:         GRACE PERIOD (expired {}, hard lockout {})",
                                intended_exp,
                                hard_exp,
                            );
                        } else {
                            tracing::info!(
                                target: LOG_TARGET,
                                "  License:         valid (expires {})",
                                intended_exp,
                            );
                        }
                    }
                    scanopy::server::license::types::LicenseStatus::Expired(_) => {
                        tracing::warn!(target: LOG_TARGET, "  License:         EXPIRED, server is in read-only mode");
                    }
                    scanopy::server::license::types::LicenseStatus::Invalid(reason) => {
                        tracing::error!(target: LOG_TARGET, "  License:         INVALID, server is in read-only mode: {}", reason);
                    }
                    scanopy::server::license::types::LicenseStatus::Pending => {
                        tracing::warn!(
                            target: LOG_TARGET,
                            "  License:         PENDING, server is in read-only mode until it reaches {} for its first entitlement",
                            license_service.base_url(),
                        );
                    }
                }
                if let Some(instance_id) = license_service.instance_id() {
                    tracing::info!(target: LOG_TARGET, "  Instance ID:     {}", instance_id);
                }
            }
        }
    }
    match &web_ui {
        WebUi::External { path, .. } => {
            tracing::info!(target: LOG_TARGET, "  Web UI:          enabled (from {})", path.display());
        }
        WebUi::Embedded => {
            tracing::info!(target: LOG_TARGET, "  Web UI:          enabled (compiled into binary)");
        }
        WebUi::Disabled => {
            tracing::info!(target: LOG_TARGET, "  Web UI:          disabled (API-only)");
        }
    }
    if let Some(warning) = &web_ui_warning {
        tracing::warn!(target: LOG_TARGET, "  WARNING: {}", warning);
    }
    if state.config.integrated_daemon_url.is_some() {
        tracing::info!(target: LOG_TARGET, "  Integrated daemon: {}", state.config.integrated_daemon_url.as_ref().unwrap());
    }
    if deployment_type == DeploymentType::Cloud {
        tracing::info!(target: LOG_TARGET, "  Billing:         enabled");
    }
    if state.services.oidc_service.is_some() {
        tracing::info!(target: LOG_TARGET, "  OIDC:            enabled");
    }
    if state.config.disable_password_login {
        tracing::info!(target: LOG_TARGET, "  Password login:  disabled");
        if state.services.oidc_service.is_none() {
            tracing::warn!(target: LOG_TARGET, "  Password login is disabled but no OIDC providers are configured!");
        }
    }
    if state.config.use_secure_session_cookies {
        tracing::info!(target: LOG_TARGET, "  Secure cookies:  enabled (HTTPS)");
    }
    if state.config.metrics_token.is_some() && state.config.external_service_allowed_ips.is_empty()
    {
        tracing::warn!(target: LOG_TARGET, "  WARNING: metrics_token is set but external_service_allowed_ips is empty — all IPs can access metrics endpoint");
    }
    if !state.config.public_url_configured {
        // Every address these build points at the localhost default, which only a browser or
        // daemon on this host can reach. Invites and daemon install commands are always on.
        let affected: Vec<&str> = [
            (true, "invite links"),
            (
                true,
                "install commands for daemons that connect to this server",
            ),
            (state.services.email_service.is_some(), "links in emails"),
            (state.services.oidc_service.is_some(), "the OIDC callback"),
        ]
        .into_iter()
        .filter_map(|(on, feature)| on.then_some(feature))
        .collect();
        let listed = match affected.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => affected.concat(),
        };
        tracing::warn!(target: LOG_TARGET, "  WARNING: SCANOPY_PUBLIC_URL is not set, so {listed} point at {public_url}, which only a browser or daemon on this host can reach. Set it to the address users reach this server at.");
    }

    // Background tasks are running. A binary that can't query its database exits here, so a
    // deploy's readiness check never passes and the old container keeps serving.
    storage_probe(&state)
        .await
        .map_err(|e| anyhow::anyhow!("storage probe failed at startup: {e:#}"))?;
    storage_ready.store(true, Ordering::Release);

    // Ready message
    tracing::info!(target: LOG_TARGET, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    tracing::info!(target: LOG_TARGET, "Server ready");
    tracing::info!(target: LOG_TARGET, "  API:             {}/api", public_url);
    if web_ui.is_enabled() {
        tracing::info!(target: LOG_TARGET, "  Web UI:          {}", public_url);
    }
    tracing::info!(target: LOG_TARGET, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    shutdown.await?;
    tracing::info!(target: LOG_TARGET, "Shutdown signal received");

    // Docker sends SIGKILL 10s after SIGTERM (kamal-proxy deploys pass no `-t`, and compose uses
    // the same default). Requests get a short drain; the subscriber work they queued gets the
    // rest.
    state.shutdown.cancel();
    match tokio::time::timeout(HTTP_DRAIN, server).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(e))) => tracing::error!(target: LOG_TARGET, error = %e, "HTTP server failed"),
        Ok(Err(e)) => tracing::error!(target: LOG_TARGET, error = %e, "HTTP server task failed"),
        Err(_) => tracing::warn!(
            target: LOG_TARGET,
            "Open connections outlived the HTTP drain; closing them"
        ),
    }
    state.services.event_bus.shutdown(EVENT_DRAIN).await;

    tracing::info!(target: LOG_TARGET, "Server stopped");

    Ok(())
}

/// One read through the storage layer, the path every background task takes: a named statement,
/// its bind and a decoded row.
async fn storage_probe(state: &AppState) -> anyhow::Result<()> {
    state
        .services
        .organization_service
        .get_all(StorableFilter::<Organization>::new().limit(1))
        .await
        .map(|_| ())
}

/// How long in-flight requests get to finish after a shutdown signal.
const HTTP_DRAIN: Duration = Duration::from_secs(2);
/// How long queued event-subscriber work gets after that.
const EVENT_DRAIN: Duration = Duration::from_secs(7);

/// SIGTERM (`docker stop`, a deploy) or SIGINT (Ctrl-C).
async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await
    }
}

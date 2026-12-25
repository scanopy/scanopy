// Install reports paused: `DAEMON_INSTALL_REPORT_PATH` comes back with the route.
use crate::installer::report::{
    DAEMON_INSTALL_REPORT_FILE, InstallOutcome, InstallReportRequest, InstallStage,
};
use crate::server::shared::types::api::ApiError;
use crate::{
    daemon::{
        discovery::handlers as discovery_handlers,
        runtime::{
            service::LOG_TARGET,
            state::{CreatedEntitiesPayload, DaemonStatus, DiscoveryPollResponse},
            types::{DaemonAppState, InitializeDaemonRequest},
        },
        shared::auth::server_auth_middleware,
    },
    server::{
        daemons::r#impl::{
            api::{FirstContactRequest, LegacyCapabilities},
            base::DaemonMode,
        },
        shared::{
            legacy::site_wire_request_middleware,
            types::api::{ApiJson, ApiResponse, ApiResult},
        },
    },
};
use axum::{
    Json, Router,
    extract::State,
    middleware,
    routing::{get, post},
};
use std::sync::Arc;

/// Create daemon HTTP router.
/// The `state` parameter is required for applying authentication middleware
/// to ServerPoll mode endpoints.
pub fn create_router(state: Arc<DaemonAppState>, mode: DaemonMode) -> Router<Arc<DaemonAppState>> {
    // Public routes (no auth required). `/api/health` backs the container healthchecks
    // (Dockerfile.daemon, docker-compose.test.yml) and the daemon's own service detection.
    let public_routes = Router::new().route("/api/health", get(get_health));

    // The rest of the surface exists solely so the server can drive a daemon it polls, and
    // the server only ever dials daemons in ServerPoll mode. A DaemonPoll daemon reaches out
    // for its work instead, so it serves none of them. It serves `/api/initialize`, which is
    // how a server with SCANOPY_INTEGRATED_DAEMON_URL bootstraps the DaemonPoll daemon it ships
    // alongside. A ServerPoll daemon never serves it: its key comes from its install, and an
    // unauthenticated initialize would let anyone who reaches its port replace that key.
    if mode == DaemonMode::DaemonPoll {
        return public_routes
            .route("/api/initialize", post(initialize))
            .layer(middleware::from_fn(site_wire_request_middleware));
    }

    // Authenticated routes (ServerPoll mode - server must provide valid API key)
    // Discovery initiate/cancel require auth to prevent unauthorized scans
    let authenticated_routes = Router::new()
        .route("/api/status", get(get_status))
        .route("/api/first-contact", post(handle_first_contact))
        // Install reports paused until the Terms of Service update that allows install reports.
        // The daemon still flips its local file on first contact, which the installer reads.
        // .route(DAEMON_INSTALL_REPORT_PATH, get(get_install_report))
        .route("/api/poll", get(get_discovery_poll))
        .route(
            "/api/discovery/entities-created",
            post(receive_created_entities),
        )
        .route(
            "/api/discovery/initiate",
            post(discovery_handlers::handle_discovery_request),
        )
        .route(
            "/api/discovery/cancel",
            post(discovery_handlers::handle_cancel_request),
        )
        .route_layer(middleware::from_fn_with_state(
            state,
            server_auth_middleware,
        ));

    // A server that predates the site rename sends `network_id`.
    public_routes
        .merge(authenticated_routes)
        .layer(middleware::from_fn(site_wire_request_middleware))
}

async fn get_health() -> ApiResult<Json<ApiResponse<String>>> {
    tracing::debug!("Received healthcheck request");

    Ok(Json(ApiResponse::success(
        "Scanopy Daemon Running".to_string(),
    )))
}

async fn initialize(
    State(state): State<Arc<DaemonAppState>>,
    ApiJson(request): ApiJson<InitializeDaemonRequest>,
) -> ApiResult<Json<ApiResponse<String>>> {
    // Once-only guard: a daemon that already holds a key or a site id keeps them. Only a daemon
    // with neither, the integrated daemon on its first start, takes the request.
    let existing_site_id = state.config.get_site_id().await.ok().flatten();
    let existing_api_key = state.config.get_api_key().await.ok().flatten();

    if existing_site_id.is_some() || existing_api_key.is_some() {
        tracing::warn!(
            site_id = %request.site_id,
            "Received initialization request but daemon is already initialized - ignoring"
        );
        return Ok(Json(ApiResponse::success(
            "Daemon already initialized".to_string(),
        )));
    }

    tracing::info!(
        site_id = %request.site_id,
        "Received initialization signal",
    );

    state
        .services
        .runtime_service
        .initialize_services(request.site_id, request.api_key)
        .await?;

    Ok(Json(ApiResponse::success(
        "Daemon initialized successfully".to_string(),
    )))
}

/// Get daemon status (for ServerPoll mode).
/// Returns lightweight status: url, name, mode, version.
async fn get_status(
    State(state): State<Arc<DaemonAppState>>,
) -> ApiResult<Json<ApiResponse<DaemonStatus>>> {
    record_server_contact(&state).await;
    let status = state.services.daemon_state.get_status().await;
    Ok(Json(ApiResponse::success(status)))
}

/// Handle first contact from server (for ServerPoll mode).
/// Server calls this on first poll to assign the daemon its server-side ID, and again whenever its
/// connection to the daemon starts over, also during a scan. Handling it has to be repeatable.
/// Returns daemon status (same as GET /api/status) to avoid extra round-trip.
async fn handle_first_contact(
    State(state): State<Arc<DaemonAppState>>,
    ApiJson(request): ApiJson<FirstContactRequest>,
) -> ApiResult<Json<ApiResponse<DaemonStatus>>> {
    let current_id = state.config.get_id().await.unwrap_or_default();

    tracing::info!(
        target: LOG_TARGET,
        current_id = %current_id,
        assigned_id = %request.daemon_id,
        "Received first contact from server"
    );

    // Store the server-assigned daemon ID
    if let Err(e) = state.config.set_id(request.daemon_id).await {
        tracing::error!(
            target: LOG_TARGET,
            error = %e,
            "Failed to store assigned daemon ID"
        );
    } else {
        tracing::info!(
            target: LOG_TARGET,
            daemon_id = %request.daemon_id,
            "Stored server-assigned daemon ID"
        );
    }

    // Cache the server-provisioned identity (additive; older servers omit these).
    if let Some(site_id) = request.site_id
        && let Err(e) = state.config.set_site_id(site_id).await
    {
        tracing::error!(
            target: LOG_TARGET,
            error = %e,
            "Failed to store assigned site ID"
        );
    }
    if let Some(name) = request.name.clone()
        && let Err(e) = state.config.set_name(name).await
    {
        tracing::error!(
            target: LOG_TARGET,
            error = %e,
            "Failed to store assigned daemon name"
        );
    }

    // Log server capabilities
    tracing::info!(
        target: LOG_TARGET,
        "  Server version:  {}",
        request.server_capabilities.server_version
    );
    if let Some(v) = &request.server_capabilities.last_unsupported_daemon_version {
        tracing::info!(target: LOG_TARGET, "  Rejects daemons up to: {}", v);
    }

    // Log deprecation warnings
    request.server_capabilities.log_warnings();

    let capabilities = LegacyCapabilities {
        interfaced_subnet_ids: vec![],
    };

    state.config.set_capabilities(capabilities).await?;

    record_server_contact(&state).await;

    // Return current status (saves an extra round-trip)
    let status = state.services.daemon_state.get_status().await;
    Ok(Json(ApiResponse::success(status)))
}

/// Get discovery poll data (for ServerPoll mode).
/// Returns current progress and any pending buffered entities.
///
/// Note: Entities remain in the buffer until the server confirms them
/// via POST /api/discovery/entities-created. This prevents the race condition
/// where entities are removed before confirmation can be received.
async fn get_discovery_poll(
    State(state): State<Arc<DaemonAppState>>,
) -> ApiResult<Json<ApiResponse<DiscoveryPollResponse>>> {
    let progress = state.services.daemon_state.get_progress().await;
    let entities = state.services.daemon_state.get_pending_entities().await;

    // Clear terminal payload after serving it so it's not resent on the next poll.
    // The server only needs to receive the terminal state once.
    if let Some(ref p) = progress
        && p.phase.is_terminal()
    {
        state.services.daemon_state.clear_terminal_payload().await;
    }

    Ok(Json(ApiResponse::success(DiscoveryPollResponse {
        progress,
        entities,
    })))
}

/// Receive created entity confirmations from server (for ServerPoll mode).
/// Server sends back actual entities (with deduped IDs) after processing polled entities.
///
/// This completes the ServerPoll entity lifecycle:
/// 1. Discovery pushes entity to buffer (Pending state)
/// 2. Server polls → get_pending() returns pending entities
/// 3. Server processes entities → sends confirmation here
/// 4. This handler marks entities as Created → await_*() can now find them
///
/// Note: Created entries are NOT cleared immediately. They remain in the buffer
/// so that await_*() calls can find them. Since get_pending() only returns
/// Pending entries, the server won't re-process them. Cleanup happens when
/// the discovery service clears the buffer at session boundaries.
async fn receive_created_entities(
    State(state): State<Arc<DaemonAppState>>,
    ApiJson(payload): ApiJson<CreatedEntitiesPayload>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let buffer = state.services.daemon_state.entity_buffer();

    let subnet_count = payload.subnets.len();
    let host_count = payload.hosts.len();

    // Mark subnets as created with actual server data
    for (pending_id, actual_subnet) in payload.subnets {
        if let Some((old_id, new_id)) = buffer.mark_subnet_created(pending_id, actual_subnet).await
        {
            tracing::debug!(
                old_id = %old_id,
                new_id = %new_id,
                "Subnet ID changed after server deduplication"
            );
        }
    }

    // Mark hosts as created with actual server data
    for (pending_id, actual_host) in payload.hosts {
        buffer.mark_host_created(pending_id, actual_host).await;
    }

    let vlan_batch_count = payload.vlans.len();
    for (pending_id, response) in payload.vlans {
        buffer.mark_vlan_batch_created(pending_id, response).await;
    }

    // Note: We intentionally do NOT call clear_created() here.
    // The await_*() methods poll for Created entries, and if we clear immediately,
    // there's a race condition where the entry is removed before the polling loop
    // can observe it. Entries remain as Created (won't be re-sent by get_pending())
    // and can be cleaned up at session boundaries.

    tracing::info!(
        subnets = subnet_count,
        hosts = host_count,
        vlan_batches = vlan_batch_count,
        "Received and processed created entities confirmation from server"
    );

    Ok(Json(ApiResponse::success(
        "Created entities acknowledged".to_string(),
    )))
}

/// The install report the installer left in this daemon's config folder, for the server to
/// collect on its poll. Only a ServerPoll install leaves one.
// Install reports paused: unrouted until the route above comes back.
#[allow(dead_code)]
async fn get_install_report(
    State(state): State<Arc<DaemonAppState>>,
) -> ApiResult<Json<ApiResponse<InstallReportRequest>>> {
    let report = InstallReportRequest::read_left_in(state.config.dir())
        .ok_or_else(|| ApiError::not_found("No install report".to_string()))?;
    Ok(Json(ApiResponse::success(report)))
}

/// Tell the install that started this process that the server reached it. The install waits for
/// that as its last stage: from a first contact or, after a key change, from a server up to v0.20.7,
/// a status request.
/// Any other report stays: another stage, a failure, or one for the process that replaces this one.
async fn record_server_contact(state: &DaemonAppState) {
    const WAITING: InstallReportRequest = InstallReportRequest {
        stage: InstallStage::Connect,
        outcome: InstallOutcome::Running,
    };
    if !state.started_by_waiting_install
        || InstallReportRequest::read_left_in(state.config.dir()) != Some(WAITING)
    {
        return;
    }
    let path = state.config.dir().join(DAEMON_INSTALL_REPORT_FILE);
    let reached = InstallReportRequest {
        outcome: InstallOutcome::Reached,
        ..WAITING
    };
    if let Ok(bytes) = serde_json::to_vec(&reached)
        && let Err(e) = tokio::fs::write(&path, bytes).await
    {
        tracing::warn!(target: LOG_TARGET, error = %e, "Couldn't update the install report");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::runtime::types::DaemonAppState;
    use crate::daemon::shared::config::{AppConfig, ConfigStore};
    use crate::daemon::utils::base::{DaemonUtils, PlatformDaemonUtils};
    use crate::installer::report::InstallFailure;
    use reqwest::StatusCode;
    use uuid::Uuid;

    /// A daemon in `mode` holding `key` and no site id, as a ServerPoll daemon does until the
    /// server's first contact, and its router.
    async fn daemon(mode: DaemonMode, key: &str) -> (Arc<DaemonAppState>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (daemon_in(dir.path(), mode, key).await, dir)
    }

    async fn daemon_in(dir: &std::path::Path, mode: DaemonMode, key: &str) -> Arc<DaemonAppState> {
        let mut app_config = AppConfig::default();
        app_config.mode = mode;
        app_config.daemon_api_key = Some(key.to_string());
        let config = Arc::new(ConfigStore::new(dir.join("config.json"), app_config));
        DaemonAppState::new(
            config,
            PlatformDaemonUtils::new(),
            tokio::runtime::Handle::current(),
        )
        .await
        .unwrap()
    }

    const WAITING: InstallReportRequest = InstallReportRequest {
        stage: InstallStage::Connect,
        outcome: InstallOutcome::Running,
    };

    fn leave_report(dir: &std::path::Path, report: InstallReportRequest) {
        let bytes = serde_json::to_vec(&report).unwrap();
        std::fs::write(dir.join(DAEMON_INSTALL_REPORT_FILE), bytes).unwrap();
    }

    /// Changing a daemon's key runs the installer again. A server up to v0.20.7 knows the daemon by
    /// then, so it asks for the status and makes no first contact.
    #[tokio::test]
    async fn a_status_request_tells_the_install_that_started_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        leave_report(dir.path(), WAITING);
        let state = daemon_in(dir.path(), DaemonMode::ServerPoll, "key").await;
        let _ = get_status(State(state)).await.unwrap();
        assert_eq!(
            InstallReportRequest::read_left_in(dir.path()),
            Some(InstallReportRequest {
                outcome: InstallOutcome::Reached,
                ..WAITING
            })
        );
    }

    /// The installer leaves its report before it restarts the service, so for a moment the old
    /// process still answers.
    #[tokio::test]
    async fn the_process_an_install_replaces_leaves_its_report_alone() {
        let (state, dir) = daemon(DaemonMode::ServerPoll, "old key").await;
        leave_report(dir.path(), WAITING);
        let _ = get_status(State(state)).await.unwrap();
        assert_eq!(
            InstallReportRequest::read_left_in(dir.path()),
            Some(WAITING)
        );
    }

    #[tokio::test]
    async fn a_status_request_leaves_other_reports_alone() {
        let dir = tempfile::tempdir().unwrap();
        leave_report(dir.path(), WAITING);
        let state = daemon_in(dir.path(), DaemonMode::ServerPoll, "key").await;
        for report in [
            InstallReportRequest {
                outcome: InstallOutcome::Failed(InstallFailure::ServerCantReach),
                ..WAITING
            },
            InstallReportRequest {
                stage: InstallStage::Start,
                ..WAITING
            },
        ] {
            leave_report(dir.path(), report);
            let _ = get_status(State(state.clone())).await.unwrap();
            assert_eq!(InstallReportRequest::read_left_in(dir.path()), Some(report));
        }
    }

    async fn initialize_with(state: &Arc<DaemonAppState>, mode: DaemonMode) -> StatusCode {
        let body = serde_json::json!({ "site_id": Uuid::new_v4(), "api_key": "attacker" });
        let app = create_router(state.clone(), mode).with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        crate::server::shared::outbound::local_client()
            .build()
            .unwrap()
            .post(format!("http://{addr}/api/initialize"))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn a_server_poll_daemon_serves_no_initialize() {
        let (state, _dir) = daemon(DaemonMode::ServerPoll, "installed").await;
        assert_eq!(
            initialize_with(&state, DaemonMode::ServerPoll).await,
            StatusCode::NOT_FOUND
        );
        let key = state.config.get_api_key().await.unwrap();
        assert_eq!(key.as_deref(), Some("installed"));
    }

    #[tokio::test]
    async fn a_keyed_daemon_poll_daemon_keeps_its_key() {
        let (state, _dir) = daemon(DaemonMode::DaemonPoll, "installed").await;
        assert_eq!(
            initialize_with(&state, DaemonMode::DaemonPoll).await,
            StatusCode::OK
        );
        let key = state.config.get_api_key().await.unwrap();
        assert_eq!(key.as_deref(), Some("installed"));
    }
}

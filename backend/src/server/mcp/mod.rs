//! The MCP server: read-only tools an AI agent calls to answer questions about the network.
//!
//! Every read is a request to the app's own router, carrying the caller's identity
//! ([`api::Api`]). Access, tenancy, filters and plan limits are therefore the REST handlers' own,
//! and nothing here queries storage. Writes live in `scanopy mcp`, on the user's machine.

pub mod api;
pub mod catalog;
pub mod install_command;
pub mod setup_routes;
pub mod shape;
pub mod tools;

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};

use crate::server::{
    auth::middleware::{
        auth::AuthenticatedEntity,
        features::{McpServerFeature, RequireFeature},
    },
    config::AppState,
    shared::{api_key_common::MCP_PATH, types::api::ApiError},
};

/// The MCP server at [`MCP_PATH`]. `api` answers its reads: the billed REST routes.
///
/// Stateless, so any server behind a load balancer answers any request, and a deploy drops no
/// session. rmcp's host check is off: it protects servers that trust whoever can reach them, and
/// this one needs a key in a header, which a page rebinding DNS doesn't have. A self-hosted
/// server is also reached at addresses it can't list.
pub fn create_router(state: Arc<AppState>, api: Router) -> Router<Arc<AppState>> {
    let public_url = state.config.public_url.clone();
    let service = StreamableHttpService::new(
        move || Ok(tools::ScanopyTools::new(api.clone(), public_url.clone())),
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .disable_allowed_hosts()
            .with_legacy_session_mode(false)
            .with_json_response(true),
    );
    Router::new()
        .route_service(MCP_PATH, service)
        // `layer` would also cover the fallback, and answer for every unknown address of the app.
        .route_layer(from_fn_with_state(state, require_mcp_key))
}

/// Admits an MCP key on a plan with the MCP server. The auth extractor refuses every other type of
/// key here (`ApiKeyType::opens`); this refuses a browser session.
async fn require_mcp_key(
    State(_): State<Arc<AppState>>,
    caller: AuthenticatedEntity,
    _feature: RequireFeature<McpServerFeature>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if !matches!(caller, AuthenticatedEntity::ApiKey { .. }) {
        return ApiError::not_authenticated().into_response();
    }
    next.run(request).await
}

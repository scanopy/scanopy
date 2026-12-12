use std::sync::Arc;

use axum::{extract::State, response::Json};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::server::auth::middleware::permissions::{Authorized, Can, Read};
use crate::server::config::AppState;
use crate::server::license::online::InstanceUsage;
use crate::server::openapi::SERVER_VERSION;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::servers::r#impl::base::Server;
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::servers::r#impl::slots::usage;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::api::{ApiError, ApiErrorResponse, ApiResponse, ApiResult};

mod generated {
    use super::*;
    crate::crud_get_by_id_handler!(Server);
    crate::crud_update_handler!(Server);
    crate::crud_delete_handler!(Server);
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_all_servers))
        .routes(routes!(
            generated::get_by_id,
            generated::update,
            generated::delete
        ))
}

/// A server with the status worked out from it and the organization's other servers.
#[derive(Debug, Serialize, ToSchema)]
pub struct ServerSummary {
    #[serde(flatten)]
    pub server: Server,
    pub health: ServerHealth,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ServersResponse {
    /// Every server, most recently seen first.
    pub servers: Vec<ServerSummary>,
    /// Servers counting against each limit now, and the limits.
    pub usage: InstanceUsage,
}

/// List servers
///
/// The organization's licensed self-hosted servers, with each one's status and the slots they use
/// on the license key.
#[utoipa::path(
    get,
    path = "",
    tag = Server::ENTITY_NAME_PLURAL,
    responses(
        (status = 200, description = "The organization's servers", body = ApiResponse<ServersResponse>),
        (status = 403, description = "Not an owner", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn get_all_servers(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Server, Read>>,
) -> ApiResult<Json<ApiResponse<ServersResponse>>> {
    let organization_id = auth.require_organization_id()?;
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;
    let servers = state.services.server_service.list(organization_id).await?;
    let now = crate::server::shared::clock::now();
    let limits = organization.license_instance_limits();
    let latest = semver::Version::parse(SERVER_VERSION).ok();
    let summaries = servers
        .iter()
        .map(|server| ServerSummary {
            health: ServerHealth::of(server, &servers, limits, latest.as_ref(), now),
            server: server.clone(),
        })
        .collect();

    Ok(Json(ApiResponse::success(ServersResponse {
        servers: summaries,
        usage: usage(&servers, limits, now),
    })))
}

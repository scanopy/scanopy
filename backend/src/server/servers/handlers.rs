use std::sync::Arc;

use axum::{
    extract::{Query, State},
    response::Json,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::installer::report::InstallReportRequest;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::permissions::{Authorized, Can, Read, RequireVerified, Write};
use crate::server::config::AppState;
use crate::server::license::handlers::load_licensed_organization;
use crate::server::license::install_artifacts::ServerInstallSettings;
use crate::server::license::licensed_server::LicensedServer;
use crate::server::license::online::InstanceUsage;
use crate::server::openapi::SERVER_VERSION;
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::servers::r#impl::base::Server;
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::servers::r#impl::slots::usage;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::api::{
    ApiError, ApiErrorResponse, ApiJson, ApiResponse, ApiResult, EmptyApiResponse,
};

mod generated {
    use super::*;
    crate::crud_get_by_id_handler!(Server);
    crate::crud_update_handler!(Server);
    crate::crud_delete_handler!(Server);
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_all_servers))
        .routes(routes!(save_server_setup))
        .routes(routes!(get_server_install))
        .routes(routes!(report_server_install))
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

/// Save server setup
///
/// Store the setup form's settings on the server the install will create, and return that
/// server. An online install gets its class's installing server, whose instance id the installer
/// hands the new server so its first check-in lands on the same row. An air-gapped install gets
/// its class's unconfirmed server. Saving again updates that server instead of adding one. The
/// settings carry no passwords.
#[utoipa::path(
    post,
    path = "/setup",
    tag = Server::ENTITY_NAME_PLURAL,
    request_body = ServerInstallSettings,
    responses(
        (status = 200, description = "The server the install will create", body = ApiResponse<Server>),
        (status = 400, description = "A setting the install can't carry", body = ApiErrorResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn save_server_setup(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<Server, Write>>>,
    ApiJson(settings): ApiJson<ServerInstallSettings>,
) -> ApiResult<Json<ApiResponse<Server>>> {
    let organization_id = auth.require_organization_id()?;
    load_licensed_organization(&state, organization_id).await?;
    settings.validate()?;
    let server = state
        .services
        .server_service
        .save_setup(organization_id, settings, auth.into_entity())
        .await?;
    Ok(Json(ApiResponse::success(server)))
}

/// The class an installer asks for.
#[derive(Debug, Deserialize, IntoParams)]
pub struct ServerInstallQuery {
    /// The non-production class, for staging and test servers.
    #[serde(default)]
    pub non_production: bool,
}

/// What an installer needs from the setup saved in Scanopy Cloud.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ServerInstall {
    /// The id the new server takes, so its install reports and first check-in land on the row the
    /// setup created.
    pub instance_id: Uuid,
    /// The settings saved in the setup form. They carry no passwords.
    pub settings: ServerInstallSettings,
}

/// Get server install settings
///
/// For `scanopy server install`, authenticated by the online license key as
/// `Authorization: Bearer <key>`. Returns the settings saved in the setup form for the class, and
/// the instance id the new server takes.
#[utoipa::path(
    get,
    path = "/install",
    tags = [api_tags::INTERNAL],
    params(ServerInstallQuery),
    responses(
        (status = 200, description = "The saved setup", body = ApiResponse<ServerInstall>),
        (status = 401, description = "No license key", body = ApiErrorResponse),
        (status = 403, description = "Key was regenerated, or the plan has no license key", body = ApiErrorResponse),
        (status = 404, description = "No setup saved for this class", body = ApiErrorResponse),
        (status = 429, description = "Too many requests for this organization", body = ApiErrorResponse),
    )
)]
pub async fn get_server_install(
    State(state): State<Arc<AppState>>,
    licensed: LicensedServer,
    Query(query): Query<ServerInstallQuery>,
) -> ApiResult<Json<ApiResponse<ServerInstall>>> {
    let not_saved = || {
        ApiError::not_found(
            "No server setup is saved for this license key. Set up the server in Scanopy Cloud first."
                .to_string(),
        )
    };
    let server = state
        .services
        .server_service
        .installing(licensed.organization.id, query.non_production)
        .await?
        .ok_or_else(not_saved)?;
    let (Some(instance_id), Some(settings)) =
        (server.base.instance_id, server.base.install_settings)
    else {
        return Err(not_saved());
    };
    Ok(Json(ApiResponse::success(ServerInstall {
        instance_id,
        settings,
    })))
}

/// A stage a licensed server's installer, or the server's first start, reports.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ServerInstallReportRequest {
    /// The instance id from [`ServerInstall`], which a server's first start sends. Without it
    /// the report lands on the class's installing server: the installer reports before it has
    /// fetched the id.
    #[serde(default)]
    pub instance_id: Option<Uuid>,
    /// The class the installer was run for. Read when `instance_id` is absent.
    #[serde(default)]
    pub non_production: bool,
    #[serde(flatten)]
    pub report: InstallReportRequest,
}

/// Report a server install stage
///
/// Authenticated by the online license key as `Authorization: Bearer <key>`. Stores the stage
/// on the organization's server with that instance id, so the setup modal and the Servers tab
/// show how far the install got.
#[utoipa::path(
    post,
    path = "/install-report",
    tags = [api_tags::INTERNAL],
    request_body = ServerInstallReportRequest,
    responses(
        (status = 200, description = "Recorded", body = EmptyApiResponse),
        (status = 400, description = "A failure reported against a stage it doesn't stop", body = ApiErrorResponse),
        (status = 401, description = "No license key", body = ApiErrorResponse),
        (status = 403, description = "Key was regenerated, or the plan has no license key", body = ApiErrorResponse),
        (status = 404, description = "No server with that instance id", body = ApiErrorResponse),
        (status = 429, description = "Too many requests for this organization", body = ApiErrorResponse),
    )
)]
pub async fn report_server_install(
    State(state): State<Arc<AppState>>,
    licensed: LicensedServer,
    ApiJson(request): ApiJson<ServerInstallReportRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let report = request
        .report
        .into_report()
        .ok_or_else(|| ApiError::bad_request("The failure doesn't stop the reported stage"))?;
    let organization_id = licensed.organization.id;
    let servers = &state.services.server_service;
    let instance_id = match request.instance_id {
        Some(id) => Some(id),
        None => servers
            .installing(organization_id, request.non_production)
            .await?
            .and_then(|server| server.base.instance_id),
    };
    let not_found = || {
        ApiError::not_found("No server set up in Scanopy Cloud matches this install".to_string())
    };
    servers
        .record_install_report(
            organization_id,
            instance_id.ok_or_else(not_found)?,
            report,
            AuthenticatedEntity::System,
        )
        .await?
        .ok_or_else(not_found)?;
    Ok(Json(ApiResponse::success(())))
}

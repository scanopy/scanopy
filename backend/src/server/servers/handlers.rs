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
use crate::server::license::licensed_server::LicensedInstall;
use crate::server::license::online::InstanceUsage;
use crate::server::license::types::LicenseKeyType;
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::servers::r#impl::base::Server;
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::servers::r#impl::slots::usage;
use crate::server::shared::handlers::ordering::OrderField;
use crate::server::shared::handlers::query::{
    FilterQueryExtractor, OrderDirection, PaginationParams, deserialize_bool_values,
};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::storage::traits::Storable;
use crate::server::shared::types::api::{
    ApiError, ApiErrorResponse, ApiJson, ApiResponse, ApiResult, EmptyApiResponse,
};

mod generated {
    use super::*;
    crate::crud_list_page_handler!(Server);
    crate::crud_get_by_id_handler!(Server);
    crate::crud_update_handler!(Server);
    crate::crud_delete_handler!(Server);
    crate::crud_bulk_delete_handler!(Server);
    crate::crud_export_csv_handler!(Server, internal);
    crate::crud_get_field_values_handler!(Server);
}

/// Fields that servers can be ordered and grouped by.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, Default, utoipa::ToSchema, strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum ServerOrderField {
    #[default]
    CreatedAt,
    Name,
    UpdatedAt,
    /// The latest check-in. Servers that never checked in sort last.
    LastSeenAt,
    /// Whether the server checks in (online) or never does (offline).
    KeyType,
    /// Production or non-production. Servers too old to report it sort last.
    NonProduction,
    /// The version the latest check-in reported, in version order rather than text order.
    ServerVersion,
    /// The status the server's chip shows, most severe first. Derived in code
    /// ([`ServerHealth::of`]), so it orders and groups in memory.
    Status,
}

impl OrderField for ServerOrderField {
    fn to_sql(&self) -> &'static str {
        match self {
            Self::CreatedAt => "servers.created_at",
            Self::Name => "servers.name",
            Self::UpdatedAt => "servers.updated_at",
            Self::LastSeenAt => "servers.last_seen_at",
            Self::KeyType => key_type_sql(),
            Self::NonProduction => "servers.non_production",
            // What the version filter's options count. The list orders it in memory.
            Self::ServerVersion => "servers.server_version",
            // Never read: the status is computed.
            Self::Status => "servers.id",
        }
    }

    fn nulls_last(&self) -> bool {
        matches!(
            self,
            Self::LastSeenAt | Self::NonProduction | Self::ServerVersion | Self::Name
        )
    }
}

/// The key type column in the API's spelling (`Online`), not the stored one (`online`), so the
/// filter options field values count match `Server.key_type` and parse as `key_types`.
fn key_type_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        use strum::IntoEnumIterator;
        let arms: String = LicenseKeyType::iter()
            .map(|key_type| {
                let api = serde_json::to_value(key_type)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                format!(" WHEN '{}' THEN '{api}'", <&str>::from(key_type))
            })
            .collect();
        format!("CASE servers.key_type{arms} END")
    })
}

/// Query parameters for filtering and ordering servers.
#[derive(Deserialize, Default, Debug, Clone, IntoParams)]
pub struct ServerFilterQuery {
    /// Only servers in one of these statuses. Repeat for several.
    pub statuses: Option<Vec<ServerHealth>>,
    /// Only servers with one of these key types. Repeat for several.
    pub key_types: Option<Vec<LicenseKeyType>>,
    /// Only non-production servers (`true`), production ones (`false`), or both (repeat it).
    #[serde(default, deserialize_with = "deserialize_bool_values")]
    pub non_production: Option<Vec<bool>>,
    /// Only servers running one of these versions. Repeat for several.
    pub versions: Option<Vec<String>>,
    /// Free-text search. Case-insensitive substring match against the name.
    pub search: Option<String>,
    /// Primary ordering field (used for grouping). Always sorts ASC to keep groups together.
    pub group_by: Option<ServerOrderField>,
    /// Secondary ordering field (sorting within groups or standalone sort).
    pub order_by: Option<ServerOrderField>,
    /// Direction for order_by field (group_by always uses ASC).
    pub order_direction: Option<OrderDirection>,
    /// Maximum number of results to return (1-1000, default: 50). Use 0 for no limit.
    #[param(minimum = 0, maximum = 1000)]
    pub limit: Option<u32>,
    /// Number of results to skip. Default: 0.
    #[param(minimum = 0)]
    pub offset: Option<u32>,
}

impl FilterQueryExtractor for ServerFilterQuery {
    fn apply_to_filter<T: Storable>(
        &self,
        filter: StorableFilter<T>,
        _user_site_ids: &[Uuid],
        _user_organization_id: Uuid,
    ) -> StorableFilter<T> {
        let filter = match &self.key_types {
            Some(types) if !types.is_empty() => filter.text_column_in(
                "key_type",
                &types
                    .iter()
                    .map(|t| <&str>::from(*t).to_string())
                    .collect::<Vec<_>>(),
            ),
            _ => filter,
        };
        let filter = match &self.versions {
            Some(versions) if !versions.is_empty() => {
                filter.text_column_in("server_version", versions)
            }
            _ => filter,
        };
        match &self.non_production {
            Some(values) => filter.bool_column_in("non_production", values),
            None => filter,
        }
    }

    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            limit: self.limit,
            offset: self.offset,
        }
    }
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(generated::get_all))
        .routes(routes!(get_server_usage))
        .routes(routes!(generated::bulk_delete))
        .routes(routes!(generated::export_csv))
        .routes(routes!(generated::get_field_values))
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

/// Server slot usage
///
/// The servers counting against each limit on the organization's license key now, and the
/// limits.
#[utoipa::path(
    get,
    path = "/usage",
    tag = Server::ENTITY_NAME_PLURAL,
    responses(
        (status = 200, description = "Slots in use on the license key", body = ApiResponse<InstanceUsage>),
        (status = 403, description = "Not an owner", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn get_server_usage(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Server, Read>>,
) -> ApiResult<Json<ApiResponse<InstanceUsage>>> {
    let organization_id = auth.require_organization_id()?;
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;
    let servers = state.services.server_service.list(organization_id).await?;
    Ok(Json(ApiResponse::success(usage(
        &servers,
        organization.license_instance_limits(),
        crate::server::shared::clock::now(),
    ))))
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
    tags = [Server::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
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
    /// The id a new online server takes, so its install reports and first check-in land on the row
    /// the setup created. `None` for an air-gapped setup, whose server never contacts Cloud.
    pub instance_id: Option<Uuid>,
    /// The settings saved in the setup form. They carry no passwords.
    pub settings: ServerInstallSettings,
}

/// Get server install settings
///
/// For `scanopy server install`, and for `scanopy server download` of an air-gapped server,
/// authenticated by the online or air-gapped license key as `Authorization: Bearer <key>`. Returns
/// the settings saved in the setup form for the key's type and class, and, for an online key, the
/// instance id the new server takes.
#[utoipa::path(
    get,
    path = "/install",
    tags = [api_tags::INTERNAL],
    params(ServerInstallQuery),
    responses(
        (status = 200, description = "The saved setup", body = ApiResponse<ServerInstall>),
        (status = 401, description = "No license key", body = ApiErrorResponse),
        (status = 403, description = "Key was regenerated or has expired, or the plan has no license key", body = ApiErrorResponse),
        (status = 404, description = "No setup saved for this class", body = ApiErrorResponse),
        (status = 429, description = "Too many requests for this organization", body = ApiErrorResponse),
    )
)]
pub async fn get_server_install(
    State(state): State<Arc<AppState>>,
    licensed: LicensedInstall,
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
        .installing(
            licensed.organization.id,
            licensed.key_type,
            query.non_production,
        )
        .await?
        .ok_or_else(not_saved)?;
    let settings = server.base.install_settings.ok_or_else(not_saved)?;
    Ok(Json(ApiResponse::success(ServerInstall {
        instance_id: server.base.instance_id,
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

/// Report server install progress
///
/// Authenticated by the license key as `Authorization: Bearer <key>`: an online server's install, or
/// an air-gapped server's download on a machine with internet access. Stores the stage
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
    licensed: LicensedInstall,
    ApiJson(request): ApiJson<ServerInstallReportRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let report = request
        .report
        .into_report()
        .ok_or_else(|| ApiError::bad_request("The failure doesn't stop the reported stage"))?;
    let organization_id = licensed.organization.id;
    let servers = &state.services.server_service;
    // An air-gapped key can't be revoked, so it reports on its own setup's server and names no other.
    let named = match licensed.key_type {
        LicenseKeyType::Online => request.instance_id,
        LicenseKeyType::Offline => None,
    };
    let instance_id = match named {
        Some(id) => Some(id),
        None => servers
            .installing(organization_id, licensed.key_type, request.non_production)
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

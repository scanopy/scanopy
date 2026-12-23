use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    response::Json,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::installer::report::InstallReportRequest;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::permissions::{
    Authorized, Can, License, Read, RequireVerified, Write,
};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::{AppState, DeploymentType, get_deployment_type};
use crate::server::daemons::r#impl::install_artifacts::DownloadSource;
use crate::server::license::handlers::load_licensed_organization;
use crate::server::license::install_artifacts::{
    ServerInstallArtifacts, ServerInstallSettings, ServerOs, build_server_upgrade_artifacts,
};

use crate::server::license::licensed_server::LicensedInstall;
use crate::server::license::online::InstanceUsage;
use crate::server::license::types::LicenseKeyType;
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::servers::r#impl::base::Server;
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::servers::r#impl::setup_change::{
    AgreedServerSetup, ServerSetupChange, ServerSetupPreviewRequest, setup_change, target_plan,
};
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
use crate::server::shared::types::metadata::HasId;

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
        .routes(routes!(preview_server_setup))
        .routes(routes!(save_server_setup))
        .routes(routes!(get_server_install))
        .routes(routes!(report_server_install))
        .routes(routes!(confirm_server_upgraded))
        .routes(routes!(get_server_upgrade))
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
    let usage = usage(
        &servers,
        organization.license_instance_limits(),
        crate::server::shared::clock::now(),
    );
    Ok(Json(ApiResponse::success(usage)))
}

/// Preview server setup
///
/// What setting up a server changes in the organization's plan, trial and license key, or `null`
/// when it changes none of them. Changes nothing itself. Refuses a setup that couldn't finish, such
/// as one past the license key's server limit.
#[utoipa::path(
    post,
    path = "/setup/preview",
    tags = [Server::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = ServerSetupPreviewRequest,
    responses(
        (status = 200, description = "The change to agree to, or null", body = ApiResponse<Option<ServerSetupChange>>),
        (status = 400, description = "The setup couldn't finish, or this server doesn't set up others", body = ApiErrorResponse),
        (status = 403, description = "Not an owner", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn preview_server_setup(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<Server, Write>>>,
    ApiJson(request): ApiJson<ServerSetupPreviewRequest>,
) -> ApiResult<Json<ApiResponse<Option<ServerSetupChange>>>> {
    if get_deployment_type(&state.config) != DeploymentType::Cloud {
        return Err(ApiError::bad_request(
            "Servers are set up from Scanopy Cloud, with an Owner's key from there.",
        ));
    }
    let billing = state
        .services
        .billing_service
        .as_ref()
        .ok_or_else(ApiError::billing_setup_incomplete)?;
    let organization_id = auth.require_organization_id()?;
    let change = server_setup_change(&state, billing, organization_id, &request).await?;
    Ok(Json(ApiResponse::success(change)))
}

/// The change `request` brings to the organization now.
pub(crate) async fn server_setup_change(
    state: &AppState,
    billing: &BillingService,
    organization_id: Uuid,
    request: &ServerSetupPreviewRequest,
) -> Result<Option<ServerSetupChange>, ApiError> {
    let organization = billing.get_organization(organization_id).await?;
    let current = organization.base.plan;
    let target = target_plan(current, &billing.get_plans(), request)?;
    let trial_end = if target.id() == current.id() {
        None
    } else {
        billing.setup_move(&organization, target).await?
    };
    let servers = state.services.server_service.list(organization_id).await?;
    let now = crate::server::shared::clock::now();
    let waiting = servers
        .iter()
        .find(|server| server.awaits_install(request.key_type, request.non_production));
    let usage = usage(&servers, target.license_instance_limits(), now);
    Ok(setup_change(
        &organization,
        target,
        trial_end,
        waiting,
        &usage,
        request,
        &state.config.public_url,
    )?)
}

/// Refuses a step of a server setup that does more than its user agreed to. An agent has to send
/// the agreement. The app shows the user each step itself, and sends none. `plan` is the plan the
/// step moves to: every other step waits until the plan has moved.
pub(crate) async fn require_agreed(
    state: &AppState,
    caller: &AuthenticatedEntity,
    agreed: Option<&AgreedServerSetup>,
    plan: Option<BillingPlan>,
    // Whether the step is for the setup agreed to.
    is_same_setup: impl Fn(&ServerSetupPreviewRequest) -> bool,
) -> Result<(), ApiError> {
    let Some(agreed) = agreed else {
        if caller.is_mcp_key() {
            return Err(ApiError::bad_request(
                "An MCP key changes the plan, the license key and the servers only in a server setup its user agreed to. Upgrade scanopy and set up the server again.",
            ));
        }
        return Ok(());
    };
    let billing = state
        .services
        .billing_service
        .as_ref()
        .ok_or_else(ApiError::billing_setup_incomplete)?;
    let organization_id = caller
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;
    let change = server_setup_change(state, billing, organization_id, &agreed.setup).await?;
    let is_covered = change.as_ref().is_none_or(|change| agreed.covers(change));
    let moves_to = change.and_then(|change| change.plan);
    if !is_same_setup(&agreed.setup) || !is_covered || moves_to != plan {
        return Err(AgreedServerSetup::refusal());
    }
    Ok(())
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
    request_body = ServerSetupRequest,
    responses(
        (status = 200, description = "The server the install will create", body = ApiResponse<Server>),
        (status = 400, description = "A setting the install can't carry", body = ApiErrorResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
        (status = 409, description = "The setup does more than the user agreed to", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn save_server_setup(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<Server, Write>>>,
    ApiJson(request): ApiJson<ServerSetupRequest>,
) -> ApiResult<Json<ApiResponse<Server>>> {
    let organization_id = auth.require_organization_id()?;
    let settings = &request.settings;
    require_agreed(
        &state,
        &auth.entity,
        request.agreed.as_ref(),
        None,
        |setup| {
            (setup.key_type == LicenseKeyType::Offline) == settings.air_gapped
                && setup.non_production == settings.non_production
        },
    )
    .await?;
    load_licensed_organization(&state, organization_id).await?;
    request.settings.validate()?;
    let name = request
        .name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let server = state
        .services
        .server_service
        .save_setup(
            organization_id,
            request.settings,
            name,
            request.agreed.as_ref(),
            auth.into_entity(),
        )
        .await?;
    Ok(Json(ApiResponse::success(server)))
}

/// How to move a server to the latest release.
#[derive(Debug, Serialize, ToSchema)]
pub struct ServerUpgrade {
    /// The commands by method, with the license key as a placeholder.
    pub commands: ServerInstallArtifacts,
    /// The release the commands move the server to.
    #[schema(value_type = String)]
    pub version: semver::Version,
    /// That release's notes.
    pub release_notes_url: String,
}

/// Get server upgrade commands
///
/// The commands that move one of the organization's servers to the latest release, built from the
/// settings its setup saved. A server with no saved setup gets the defaults for its key type.
#[utoipa::path(
    get,
    path = "/{id}/upgrade",
    tags = [Server::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "The server")),
    responses(
        (status = 200, description = "The upgrade commands", body = ApiResponse<ServerUpgrade>),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
        (status = 404, description = "No server with that id in the organization", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn get_server_upgrade(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<License, Read>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<ServerUpgrade>>> {
    let organization_id = auth.require_organization_id()?;
    load_licensed_organization(&state, organization_id).await?;
    let server = state
        .services
        .server_service
        .get_by_id(&id)
        .await?
        .filter(|s| s.base.organization_id == organization_id)
        .ok_or_else(|| ApiError::entity_not_found::<Server>(id))?;
    let settings = server
        .base
        .install_settings
        .clone()
        .unwrap_or_else(|| ServerInstallSettings {
            air_gapped: server.base.key_type == LicenseKeyType::Offline,
            non_production: server.is_non_production(),
            ..Default::default()
        });
    let version = crate::server::servers::r#impl::health::current_release();
    Ok(Json(ApiResponse::success(ServerUpgrade {
        commands: build_server_upgrade_artifacts(
            &settings,
            DownloadSource::for_server(&state).await,
            state.config.license_server_url.as_deref(),
        ),
        release_notes_url: format!(
            "{}/v{version}",
            crate::server::release_notes::catalog::CHANGELOG_URL
        ),
        version,
    })))
}

/// Confirm air-gapped server upgrade
///
/// After running the upgrade on an air-gapped server, the user said it runs the new release. An
/// air-gapped server never contacts Scanopy, so this records the release the upgrade offered as the
/// server's version, which clears its Outdated status.
#[utoipa::path(
    post,
    path = "/{id}/upgraded",
    tags = [Server::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "The air-gapped server")),
    responses(
        (status = 200, description = "The server, on the new release", body = ApiResponse<Server>),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
        (status = 404, description = "No air-gapped server with that id in the organization", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn confirm_server_upgraded(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<Server, Write>>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<Server>>> {
    let organization_id = auth.require_organization_id()?;
    load_licensed_organization(&state, organization_id).await?;
    let server = state
        .services
        .server_service
        .confirm_running(
            organization_id,
            id,
            &crate::server::servers::r#impl::health::current_release(),
            auth.into_entity(),
        )
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Server>(id))?;
    Ok(Json(ApiResponse::success(server)))
}

/// The setup form: the settings the install carries, and the server's name in the Servers list.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ServerSetupRequest {
    /// The server's name. Unset or blank keeps the name the server has.
    #[serde(default)]
    pub name: Option<String>,
    /// The change the user agreed to. An MCP key has to send it.
    #[serde(default)]
    pub agreed: Option<AgreedServerSetup>,
    #[serde(flatten)]
    pub settings: ServerInstallSettings,
}

/// The class an installer asks for.
#[derive(Debug, Deserialize, IntoParams)]
pub struct ServerInstallQuery {
    /// The non-production class, for staging and test servers.
    #[serde(default)]
    pub non_production: bool,
    /// The instance id of the server already on the installer's host, whose own setup comes back
    /// before one waiting to be installed.
    #[serde(default)]
    pub instance_id: Option<Uuid>,
    /// The CLI's version. CLIs up to 0.20.7 send none.
    #[serde(default)]
    #[param(value_type = Option<String>)]
    pub cli_version: Option<semver::Version>,
}

/// What an installer needs from the setup saved in Scanopy Cloud.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ServerInstall {
    /// The id a new online server takes, so its install reports and first check-in land on the row
    /// the setup created. For an air-gapped setup, the id of its server's row, which tells the
    /// downloaded folder's server from another one on its host.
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
        .setup_for_download(
            licensed.organization.id,
            licensed.key_type,
            query.non_production,
            query.instance_id,
        )
        .await?
        .ok_or_else(not_saved)?;
    let settings = server.base.install_settings.ok_or_else(not_saved)?;
    // A CLI that sends no version downloads files for one architecture and one distribution, which
    // the setup no longer names, so it would pick x86_64 and Debian 12 for every server. It prints
    // its own text for each status, and the one for 404 says to run the setup's command again,
    // which installs the current CLI.
    if query.cli_version.is_none() && settings.air_gapped && settings.os == ServerOs::Linux {
        return Err(ApiError::not_found(
            "This version of the scanopy CLI can't download this setup. Run the download command from the setup again, which installs the current version."
                .to_string(),
        ));
    }
    Ok(Json(ApiResponse::success(ServerInstall {
        instance_id: server.base.instance_id.or(match server.base.key_type {
            LicenseKeyType::Offline => Some(server.id),
            LicenseKeyType::Online => None,
        }),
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
        (status = 200, description = "Accepted. Not stored while install reports are paused", body = EmptyApiResponse),
        (status = 400, description = "A failure reported against a stage it doesn't stop", body = ApiErrorResponse),
        (status = 401, description = "No license key", body = ApiErrorResponse),
        (status = 403, description = "Key was regenerated, or the plan has no license key", body = ApiErrorResponse),
        // Install reports paused: comes back with the store.
        // (status = 404, description = "No server with that instance id", body = ApiErrorResponse),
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
    // Install reports paused until the Terms of Service update that allows install reports. An
    // older installer that still sends one gets a success once its key checks out, and nothing is
    // stored. To bring them back, restore the block below.
    let _ = (state, licensed, report);
    // let organization_id = licensed.organization.id;
    // let servers = &state.services.server_service;
    // let not_found = || {
    //     ApiError::not_found("No server set up in Scanopy Cloud matches this install".to_string())
    // };
    // match (licensed.key_type, request.instance_id) {
    //     (LicenseKeyType::Online, Some(instance_id)) => {
    //         servers
    //             .record_install_report(
    //                 organization_id,
    //                 instance_id,
    //                 report,
    //                 AuthenticatedEntity::System,
    //             )
    //             .await?
    //             .ok_or_else(not_found)?;
    //     }
    //     // An online install that hasn't named itself reports on its class's installing server. An
    //     // air-gapped key can't be revoked, so it reports on its own setup's server and names no
    //     // other; that server never checks in, so it has no instance id and is found by its setup.
    //     (key_type, _) => {
    //         let server = servers
    //             .installing(organization_id, key_type, request.non_production)
    //             .await?
    //             .ok_or_else(not_found)?;
    //         servers
    //             .record_install_report_on(server, report, AuthenticatedEntity::System)
    //             .await?;
    //     }
    // }
    Ok(Json(ApiResponse::success(())))
}

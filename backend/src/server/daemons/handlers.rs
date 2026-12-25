use crate::daemon::discovery::types::base::DiscoveryTerminalReason;
use crate::daemon::runtime::state::DaemonStatus;
use crate::daemon::shared::config::{DaemonArgs, parse_integration_target_tokens};
use crate::installer::report::InstallReportRequest;
use crate::server::auth::middleware::permissions::{
    And, Authorized, Can, Delete, InOrganization, IsDaemon, IsUser, PermissionRequirement, Read,
    RequireVerified, Write,
};
use crate::server::credentials::r#impl::mapping::IntegrationTarget;
use crate::server::daemon_api_keys::r#impl::base::DaemonApiKey;
use crate::server::daemons::r#impl::api::{
    DaemonHealth, DaemonHeartbeatPayload, DaemonInstallCheck, DaemonReachProblem,
    DaemonWorkResponse, ProvisionDaemonRequest, ProvisionDaemonResponse, ProvisionEligibility,
    TestReachabilityRequest, TestReachabilityResponse,
};
use crate::server::daemons::r#impl::base::{DaemonBase, DaemonOs, HttpsPeer};
use crate::server::daemons::r#impl::tls::DaemonTlsKey;
use crate::server::daemons::ssrf::{DaemonUrlPolicy, may_connect, resolve_daemon_url};
use crate::server::license::install_artifacts::InstallMethod;
use crate::server::metrics::dependency::{Dependency, observe_http};
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::api_key_common::hash_api_key;
use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::events::install_command::InstallCommandTarget;
use crate::server::shared::events::traits::{Event, OrgScope};
use crate::server::shared::events::types::AnalyticsOperation;
use crate::server::shared::extractors::Query;
use crate::server::shared::handlers::list::list_page;
use crate::server::shared::handlers::ordering::OrderField;
use crate::server::shared::handlers::query::{
    FilterQueryExtractor, OrderDirection, PaginationParams,
};
use crate::server::shared::handlers::query::{
    narrow_by_tags_and_search, on_requested_sites, serde_names,
};
use crate::server::shared::handlers::traits::{
    ListScope, base_list_filter, load_accessible, load_for_bulk_delete, update_handler,
};
use crate::server::shared::outbound::{self, OutboundConnection, Redirects};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::{Junction, StorableFilter};
use crate::server::shared::storage::traits::{Entity, Storable};
use crate::server::shared::trusted_ca::TrustedCaBundle;
use crate::server::shared::types::api::ApiErrorResponse;
use crate::server::shared::types::api::ApiJson;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::shared::types::metadata::TypeMetadataProvider;
use crate::server::shared::validation::validate_site_access;
use crate::server::{
    config::{AppState, DeploymentType, get_deployment_type},
    daemons::r#impl::{
        api::{
            DaemonRegistrationRequest, DaemonRegistrationResponse, DaemonResponse,
            DaemonStartupRequest, LegacyCapabilities, ServerCapabilities,
        },
        base::{Daemon, DaemonMode},
        install_artifacts::{
            API_KEY_PLACEHOLDER, DaemonBundleStatus, DaemonDownload, DownloadSource,
            InstallCommandType, UpgradeArtifacts, WINDOWS_MSI_SCARF_URL, WINDOWS_MSI_URL,
            build_upgrade_artifacts, daemon_bundle_dir, serve_bundle_file,
        },
        version::DaemonVersionPolicy,
    },
    shared::{
        handlers::cache::AppCache,
        types::api::{ApiError, ApiResponse, ApiResult, EmptyApiResponse, PaginatedApiResponse},
    },
};
use axum::http::StatusCode;
use axum::{
    Extension,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Json, Response},
};
use axum_client_ip::ClientIp;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

// ============================================================================
// Daemon Ordering
// ============================================================================

/// Fields that daemons can be ordered/grouped by.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, Default, utoipa::ToSchema, strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum DaemonOrderField {
    #[default]
    CreatedAt,
    Name,
    LastSeen,
    UpdatedAt,
    SiteId,
    /// The OS the daemon is installed on. Daemons that never reported one sort last.
    Os,
    /// How the daemon connects.
    Mode,
    /// The user who maintains the daemon.
    Maintainer,
    /// The daemon's version, in version order rather than text order: 0.17.10 after 0.17.9.
    Version,
    /// The status the daemon's chip shows, most severe first. Derived in code
    /// ([`DaemonHealth::of`]), so it orders and groups in memory.
    Status,
}

impl OrderField for DaemonOrderField {
    fn to_sql(&self) -> &'static str {
        match self {
            Self::CreatedAt => "daemons.created_at",
            Self::Name => "daemons.name",
            Self::LastSeen => "daemons.last_seen",
            Self::UpdatedAt => "daemons.updated_at",
            Self::SiteId => "daemons.site_id",
            // Both are stored as JSON strings; unwrapped so they group and filter as the bare value.
            Self::Os => "(daemons.os::jsonb #>> '{}')",
            Self::Mode => "(daemons.mode::jsonb #>> '{}')",
            Self::Maintainer => "daemons.user_id",
            // What the version filter's options count. The list orders it in memory.
            Self::Version => "daemons.version",
            // Never read: the status is computed.
            Self::Status => "daemons.id",
        }
    }

    fn sorts_by_site_name(&self) -> bool {
        matches!(self, Self::SiteId)
    }

    fn nulls_last(&self) -> bool {
        matches!(self, Self::Os | Self::Version)
    }
}

// ============================================================================
// Daemon Filter Query
// ============================================================================

/// Query parameters for filtering and ordering daemons.
#[derive(Deserialize, Default, Debug, Clone, IntoParams)]
pub struct DaemonFilterQuery {
    /// Filter by site ID. Repeat the parameter to pass several.
    #[serde(alias = "site_id")]
    pub site_ids: Option<Vec<Uuid>>,
    /// Only daemons in one of these statuses. Repeat for several.
    pub statuses: Option<Vec<DaemonHealth>>,
    /// Only daemons installed on one of these operating systems. Repeat for several.
    pub os: Option<Vec<DaemonOs>>,
    /// Only daemons that connect one of these ways. Repeat for several.
    pub modes: Option<Vec<DaemonMode>>,
    /// Only daemons maintained by one of these users. Repeat for several.
    pub maintainer_ids: Option<Vec<Uuid>>,
    /// Only daemons running one of these versions. Repeat for several.
    pub versions: Option<Vec<String>>,
    /// Only daemons with an interface on one of these subnets. Repeat for several.
    pub interfaced_subnet_ids: Option<Vec<Uuid>>,
    /// Filter by tag IDs (returns daemons that have ANY of the specified tags)
    pub tag_ids: Option<Vec<Uuid>>,
    /// Tag sets the daemon must hold one tag from each of. Each entry is a comma-separated list
    /// of tag ids. One entry per tag group the list is filtered by.
    pub tag_sets: Option<Vec<String>>,
    /// Free-text search. Case-insensitive substring match against the name and url.
    pub search: Option<String>,
    /// Primary ordering field (used for grouping). Always sorts ASC to keep groups together.
    pub group_by: Option<DaemonOrderField>,
    /// Secondary ordering field (sorting within groups or standalone sort).
    pub order_by: Option<DaemonOrderField>,
    /// Group by the tag each row holds from this tag group. Takes the place of `group_by`.
    pub group_by_tag_group: Option<Uuid>,
    /// Sort by the position of the tag each row holds from this tag group. Takes the place of
    /// `order_by`.
    pub order_by_tag_group: Option<Uuid>,
    /// Direction for order_by field (group_by always uses ASC).
    pub order_direction: Option<OrderDirection>,
    /// Maximum number of results to return (1-1000, default: 50). Use 0 for no limit.
    #[param(minimum = 0, maximum = 1000)]
    pub limit: Option<u32>,
    /// Number of results to skip. Default: 0.
    #[param(minimum = 0)]
    pub offset: Option<u32>,
}

/// The subnets each daemon has an interface on.
const DAEMON_SUBNETS: Junction = Junction {
    table: "daemon_interfaced_subnets",
    own_column: "daemon_id",
    other_column: "subnet_id",
    has_history: false,
};

impl DaemonFilterQuery {
    /// Everything the daemons list narrows by in SQL: access, sites, OS, mode, maintainer,
    /// version, interfaced subnets, tags and search. Status, derived in code, is applied by the
    /// list itself.
    pub fn narrow(&self, scope: &ListScope) -> ApiResult<StorableFilter<Daemon>> {
        let filter = narrow_by_tags_and_search(
            base_list_filter::<Daemon>(scope, self),
            self.tag_ids.as_deref(),
            self.tag_sets.as_deref(),
            self.search.as_deref(),
        )?;
        let filter = match &self.os {
            Some(os) if !os.is_empty() => {
                filter.expr_text_in(DaemonOrderField::Os.to_sql(), &serde_names(os))
            }
            _ => filter,
        };
        let filter = match &self.modes {
            Some(modes) if !modes.is_empty() => {
                filter.expr_text_in(DaemonOrderField::Mode.to_sql(), &serde_names(modes))
            }
            _ => filter,
        };
        let filter = match &self.maintainer_ids {
            Some(ids) if !ids.is_empty() => {
                let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
                filter.expr_text_in(DaemonOrderField::Maintainer.to_sql(), &ids)
            }
            _ => filter,
        };
        let filter = match &self.versions {
            Some(versions) if !versions.is_empty() => filter.text_column_in("version", versions),
            _ => filter,
        };
        Ok(match &self.interfaced_subnet_ids {
            Some(ids) if !ids.is_empty() => filter.linked_to(DAEMON_SUBNETS, ids),
            _ => filter,
        })
    }
}

impl FilterQueryExtractor for DaemonFilterQuery {
    fn apply_to_filter<T: Storable>(
        &self,
        filter: StorableFilter<T>,
        user_site_ids: &[Uuid],
        _user_organization_id: Uuid,
    ) -> StorableFilter<T> {
        on_requested_sites(filter, self.site_ids.as_deref(), user_site_ids)
    }

    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            limit: self.limit,
            offset: self.offset,
        }
    }
}

// Generated handlers for operations that use generic CRUD logic
mod generated {
    use super::*;
    crate::crud_delete_handler!(Daemon);
    crate::crud_bulk_delete_handler!(Daemon);
    crate::crud_export_csv_handler!(Daemon);
    crate::crud_get_field_values_handler!(Daemon);
}

/// Returns a conflict error when trying to delete a daemon with active discovery sessions.
fn active_session_error() -> ApiError {
    ApiError::coded(
        StatusCode::CONFLICT,
        ErrorCode::EntityDeleteForbidden {
            entity: "daemon".to_string(),
            reason: Some("has active discovery sessions — cancel the discovery first".to_string()),
        },
    )
}

/// Clear the way to delete `daemons`, all of which the caller may delete, or refuse. A daemon checking in that runs a session
/// the user can still cancel and hasn't refuses, since cancelling is the user's step. Otherwise
/// every unfinished session of the daemon ends here, queued ones included, so none outlives it: an
/// inactive daemon (never connected, or stopped checking in) can't confirm or end them, and a
/// daemon whose sessions all have a cancel requested won't finish them once deleted. Every daemon
/// is checked for such a session before any session ends.
async fn end_sessions_of_deleted_daemons(state: &AppState, daemons: &[Daemon]) -> ApiResult<()> {
    let discovery_service = &state.services.discovery_service;
    let mut ending = Vec::new();
    for daemon in daemons {
        let unfinished = discovery_service
            .sessions_on_daemon(&daemon.id)
            .await
            .iter()
            .any(|s| !s.phase.is_terminal());
        if !unfinished {
            continue;
        }
        let reason = if DaemonHealth::inactive(&daemon.base).is_some() {
            DiscoveryTerminalReason::DaemonOffline
        } else if discovery_service
            .has_uncancelled_session_for_daemon(&daemon.id)
            .await
        {
            return Err(active_session_error());
        } else {
            DiscoveryTerminalReason::UserCancelled
        };
        ending.push((daemon.id, reason));
    }
    for (id, reason) in ending {
        discovery_service
            .end_sessions_of_deleted_daemon(id, reason)
            .await;
    }
    Ok(())
}

/// Update a Daemon
///
/// Edits the server-side daemon record: its name, maintainer, tags, and — for ServerPoll —
/// the url the server dials and the port the daemon listens on behind a reverse proxy.
/// Identity and server-managed fields (site, mode, host, key binding, version, liveness) are
/// restored from the existing record by `preserve_immutable_fields`.
#[utoipa::path(
    put,
    path = "/{id}",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "update_daemon",
    summary = "Update daemon",
    params(("id" = Uuid, Path, description = "daemon ID")),
    request_body = Daemon,
    responses(
        (status = 200, description = "daemon updated", body = ApiResponse<Daemon>),
        (status = 400, description = "Invalid request", body = ApiErrorResponse),
        (status = 404, description = "daemon not found", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn update_daemon(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Write>>,
    Path(id): Path<Uuid>,
    ApiJson(mut request): ApiJson<Daemon>,
) -> ApiResult<Json<ApiResponse<Daemon>>> {
    // Tenant isolation: the caller must have access to the daemon's *current* site.
    // site_id is restored below, so an update cannot move a daemon between sites.
    let existing = load_accessible::<Daemon>(&state, &auth, &id).await?;

    // A DaemonPoll daemon dials out and is never dialed, so its url is unused — silently
    // storing one would suggest a reachability that does not exist.
    if existing.base.mode == DaemonMode::DaemonPoll && request.base.url != existing.base.url {
        return Err(ApiError::bad_request(
            "url only applies to ServerPoll daemons; a DaemonPoll daemon dials the server",
        ));
    }
    DaemonBase::check_listen_port(
        existing.base.mode,
        &request.base.url,
        request.base.listen_port,
    )?;
    if !DaemonUrlPolicy::from_config(&state.config)
        .accepts_address(&request.base.url, Some(&existing.base.url))
    {
        return Err(ApiError::validation(ErrorCode::DaemonUrlRequiresHttps));
    }

    request.preserve_immutable_fields(&existing);

    update_handler::<Daemon>(State(state), auth, Path(id), ApiJson(request)).await
}

/// Query for [`get_install_command`]. `purpose` is required; the rest are the client-settable
/// advanced daemon settings, folded into an `install` command. Lists are comma-joined
/// (`interfaces`, `credential_refs`).
#[derive(Deserialize, Serialize, Debug, Clone, IntoParams, utoipa::ToSchema)]
pub struct InstallCommandQuery {
    /// `install` or `rekey` (with the api-key placeholder), or `reconfigure` (credential-free).
    pub purpose: InstallCommandType,
    /// Log verbosity the daemon should run at (e.g. `info`, `debug`).
    pub log_level: Option<String>,
    /// Path the daemon should write its log file to.
    pub log_file: Option<String>,
    /// How often the daemon reports in, in seconds.
    pub heartbeat_interval: Option<u64>,
    /// Address and port the daemon should listen on, for server-polled mode.
    pub bind_address: Option<String>,
    /// Accept a self-signed certificate when connecting back to the server.
    pub allow_self_signed_certs: Option<bool>,
    /// Continue scanning targets that present an untrusted certificate.
    pub accept_invalid_scan_certs: Option<bool>,
    /// Comma-separated interface names. `\,` is a comma inside a name.
    pub interfaces: Option<String>,
    /// Comma-separated credential/integration tokens (for the docker-compose env).
    pub credential_refs: Option<String>,
    /// The daemon host has no internet access: download from this server's daemon bundle.
    /// Refused on Scanopy Cloud and on a server with no bundle.
    #[serde(default)]
    pub offline: bool,
    /// The daemon host has no outbound access: install from a `daemon-bundle` folder downloaded
    /// elsewhere and copied to it. The response carries that download. Not with `offline`.
    #[serde(default)]
    pub copied_folder: bool,
}

/// Query for [`get_upgrade_command`].
#[derive(Deserialize, Serialize, Debug, Clone, Default, IntoParams, utoipa::ToSchema)]
pub struct UpgradeCommandQuery {
    /// The daemon host has no internet access: download from this server's daemon bundle.
    /// Refused on Scanopy Cloud and on a server with no bundle.
    #[serde(default)]
    pub offline: bool,
}

impl InstallCommandQuery {
    /// The advanced settings as a `DaemonArgs`. Only the client-settable fields are read; the
    /// server-controlled ones stay `None` and are filled from the record by the builder.
    fn install_config(&self) -> DaemonArgs {
        DaemonArgs {
            log_level: self.log_level.clone(),
            log_file: self.log_file.clone(),
            heartbeat_interval: self.heartbeat_interval,
            bind_address: self.bind_address.clone(),
            allow_self_signed_certs: self.allow_self_signed_certs,
            accept_invalid_scan_certs: self.accept_invalid_scan_certs,
            // The daemon splits the list, so an escaped comma has to reach it as typed.
            interfaces: self
                .interfaces
                .clone()
                .filter(|list| !list.trim().is_empty())
                .map(|list| vec![list]),
            ..Default::default()
        }
    }

    fn credential_refs(&self) -> Vec<IntegrationTarget> {
        self.credential_refs
            .as_deref()
            .map(|s| {
                s.split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
            })
            .and_then(|tokens| parse_integration_target_tokens(&tokens).ok())
            .unwrap_or_default()
    }
}

/// Generate a Daemon install command
///
/// A pure, idempotent builder — it never mints or persists anything. The api key in an `install`
/// or `rekey` command is a placeholder (`<API_KEY>`) the caller substitutes from the plaintext it holds; a
/// `reconfigure` command carries no key at all. Minting is a separate mutation
/// (`POST /provision`), so regenerating a command here (advanced-setting change, OS switch, the
/// Details reconfigure view) never rotates the daemon's key.
///
/// The server derives the exact command shape from the record: DaemonPoll vs ServerPoll for the
/// flags, and — for `rekey` — whether the daemon has checked in (`last_seen`) to decide whether
/// the command names the existing install it re-keys. An `install` command reads the same before
/// and after the daemon's first handshake.
#[utoipa::path(
    get,
    path = "/{id}/install-command",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "get_daemon_install_command",
    summary = "Generate daemon install command",
    params(("id" = Uuid, Path, description = "daemon ID"), InstallCommandQuery),
    responses(
        (status = 200, description = "Install command", body = ApiResponse<crate::server::daemons::r#impl::install_artifacts::InstallArtifacts>),
        (status = 404, description = "daemon not found", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_install_command(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<DaemonApiKey, Read>>,
    Path(id): Path<Uuid>,
    Query(query): Query<InstallCommandQuery>,
) -> ApiResult<Json<ApiResponse<crate::server::daemons::r#impl::install_artifacts::InstallArtifacts>>>
{
    let daemon = load_accessible::<Daemon>(&state, &auth, &id).await?;

    let install_config = query.install_config();
    let artifacts = crate::server::daemons::r#impl::install_artifacts::build_install_artifacts(
        &state.config.public_url,
        &daemon,
        Some(&install_config),
        &query.credential_refs(),
        query.purpose,
        DaemonDownload::for_request(&state, query.offline, query.copied_folder).await?,
    );

    Ok(Json(ApiResponse::success(artifacts)))
}

/// Generate daemon upgrade commands
///
/// The steps to replace a daemon's binary and restart it, per OS, plus the docker method. Like the
/// install command, a pure builder over the daemon record.
#[utoipa::path(
    get,
    path = "/{id}/upgrade-command",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "get_daemon_upgrade_command",
    summary = "Generate daemon upgrade commands",
    params(("id" = Uuid, Path, description = "daemon ID"), UpgradeCommandQuery),
    responses(
        (status = 200, description = "Upgrade commands", body = ApiResponse<UpgradeArtifacts>),
        (status = 404, description = "daemon not found", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_upgrade_command(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<DaemonApiKey, Read>>,
    Path(id): Path<Uuid>,
    Query(query): Query<UpgradeCommandQuery>,
) -> ApiResult<Json<ApiResponse<UpgradeArtifacts>>> {
    let daemon = load_accessible::<Daemon>(&state, &auth, &id).await?;

    Ok(Json(ApiResponse::success(build_upgrade_artifacts(
        &daemon,
        DaemonDownload::for_request(&state, query.offline, false).await?,
    ))))
}

/// Get daemon bundle
///
/// Whether this server holds the daemon files it gives daemon hosts with no internet access, the
/// version they are for, and how to download them. Read from the server's folder on each call.
/// `null` on Scanopy Cloud, which has no bundle.
#[utoipa::path(
    get,
    path = "/bundle",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "get_daemon_bundle",
    summary = "Get daemon bundle",
    responses(
        (status = 200, description = "The server's daemon bundle", body = ApiResponse<Option<DaemonBundleStatus>>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_daemon_bundle(
    State(state): State<Arc<AppState>>,
    // Server-level facts with no tenant data, about public files.
    _auth: Authorized<InOrganization>,
) -> ApiResult<Json<ApiResponse<Option<DaemonBundleStatus>>>> {
    let status = match get_deployment_type(&state.config) {
        DeploymentType::Cloud => None,
        DeploymentType::Commercial | DeploymentType::Community => Some(
            DaemonBundleStatus::read(
                &daemon_bundle_dir(),
                DownloadSource::for_server(&state).await,
            )
            .await,
        ),
    };
    Ok(Json(ApiResponse::success(status)))
}

/// Download daemon bundle file
///
/// Streams one file of the server's daemon bundle to a daemon host with no internet access. Needs
/// no authentication: the files are the public release assets GitHub serves, and a daemon host has
/// no session. Only the bundle's own file names resolve.
#[utoipa::path(
    get,
    path = "/api/daemon-bundle/{file}",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "get_daemon_bundle_file",
    summary = "Download daemon bundle file",
    params(("file" = String, Path, description = "bundle file name, such as scanopy-daemon-linux-amd64")),
    responses(
        (status = 200, description = "The file", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 404, description = "Not a bundle file, or the server doesn't have it", body = ApiErrorResponse),
    )
)]
pub async fn get_daemon_bundle_file(Path(file): Path<String>) -> ApiResult<Response> {
    serve_bundle_file(&daemon_bundle_dir(), &file).await
}

/// Cache key for the proxied Windows MSI bytes (see [`get_windows_msi`]).
const WINDOWS_MSI_CACHE_KEY: &str = "windows_msi_bytes";

/// Proxy the Windows daemon MSI through our own origin.
///
/// The MSI itself carries no tenant-specific data (it's already a public, unauthenticated GitHub
/// release asset) — only the *filename* a client saves it under is per-daemon, and that's encoded
/// entirely client-side by the caller from the value `get_install_command` already returned. This
/// endpoint exists solely so a same-origin download can set that filename: linking directly to
/// GitHub doesn't work because its signed asset URL bakes in a fixed `Content-Disposition`, which
/// browsers always prefer over an `<a download>` attribute.
#[utoipa::path(
    get,
    path = "/api/install/windows-msi",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "get_windows_msi",
    summary = "Download Windows daemon MSI",
    description = "Proxies the Windows daemon MSI from GitHub so the browser can save it under a caller-chosen filename. Cached for an hour to avoid refetching from GitHub on every request.",
    responses(
        (status = 200, description = "Windows daemon MSI installer", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 502, description = "Failed to fetch the MSI from GitHub", body = ApiErrorResponse),
    )
)]
pub async fn get_windows_msi(
    State(state): State<Arc<AppState>>,
    Extension(cache): Extension<Arc<AppCache>>,
    ClientIp(client_ip): ClientIp,
) -> ApiResult<impl IntoResponse> {
    if DownloadSource::for_server(&state).await == DownloadSource::Scarf {
        count_msi_download(&state, client_ip);
    }

    let bytes = match cache.get::<bytes::Bytes>(WINDOWS_MSI_CACHE_KEY).await {
        Some(cached) => cached,
        None => {
            let client = outbound::client(OutboundConnection::WindowsInstallerDownload)
                .build()
                .map_err(|e| {
                    ApiError::bad_gateway(format!("Failed to build the GitHub client: {e}"))
                })?;
            let response = observe_http(Dependency::Github, client.get(WINDOWS_MSI_URL).send())
                .await
                .map_err(|e| {
                    ApiError::bad_gateway(format!("Failed to fetch MSI from GitHub: {e}"))
                })?;

            if !response.status().is_success() {
                return Err(ApiError::bad_gateway(format!(
                    "GitHub returned {} fetching the MSI",
                    response.status()
                )));
            }

            let fetched = response
                .bytes()
                .await
                .map_err(|e| ApiError::bad_gateway(format!("Failed to read MSI body: {e}")))?;

            cache.set(WINDOWS_MSI_CACHE_KEY, fetched.clone(), 1).await;
            fetched
        }
    };

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"scanopy-daemon-windows-amd64.msi\""),
    );

    Ok((headers, Body::from(bytes)))
}

/// Count one MSI download in Scarf without serving through it. The bytes above come from the
/// cache or GitHub, so this request only records the download: Scarf answers with a redirect,
/// which is not followed. `X-Scarf-IP` attributes the download to the browser's IP rather than
/// the server's; a private client IP (a self-host on its LAN) is left out, so Scarf falls back
/// to the server's own public IP. Runs in the background and ignores failures, so Scarf being
/// down or blocked never delays or fails the download. Called only when the server's
/// [`DownloadSource`] is Scarf.
fn count_msi_download(state: &AppState, client_ip: std::net::IpAddr) {
    // No default-client fallback: it follows redirects and would fetch the whole MSI.
    let Ok(client) = outbound::client(OutboundConnection::WindowsInstallerDownloadCount)
        .trusted_ca(state.services.trusted_ca.as_deref())
        .with(|b| b.timeout(std::time::Duration::from_secs(5)))
        .redirects(Redirects::None)
        .build()
    else {
        return;
    };

    let mut request = client.get(WINDOWS_MSI_SCARF_URL);
    if !crate::server::daemons::ssrf::is_private_ip(&client_ip) {
        request = request.header("X-Scarf-IP", client_ip.to_string());
    }

    tokio::spawn(async move {
        let _ = observe_http(Dependency::Scarf, request.send()).await;
    });
}

/// Delete daemon. Refused while a daemon that is checking in runs a discovery session; a daemon
/// that stopped checking in has its sessions ended and is deleted.
#[utoipa::path(
    delete,
    path = "/{id}",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "delete_daemon",
    summary = "Delete daemon",
    params(("id" = Uuid, Path, description = "daemon ID")),
    responses(
        (status = 200, description = "daemon deleted", body = EmptyApiResponse),
        (status = 404, description = "daemon not found", body = ApiErrorResponse),
        (status = 409, description = "daemon has active sessions", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn delete_daemon(
    state: State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Delete>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let daemon = load_accessible::<Daemon>(&state, &auth, &id).await?;
    end_sessions_of_deleted_daemons(&state, &[daemon]).await?;
    generated::delete(state, auth, Path(id)).await
}

/// Bulk delete daemons. Refused while any daemon that is checking in runs a discovery session; the
/// sessions of daemons that stopped checking in are ended.
#[utoipa::path(
    post,
    path = "/bulk-delete",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "bulk_delete_daemons",
    summary = "Bulk delete daemons",
    request_body(content = Vec<Uuid>, description = "Array of Daemon IDs to delete"),
    responses(
        (status = 200, description = "daemons deleted", body = ApiResponse<crate::server::shared::handlers::traits::BulkDeleteResponse>),
        (status = 409, description = "daemon has active sessions", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn bulk_delete_daemons(
    state: State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Delete>>,
    ApiJson(ids): ApiJson<Vec<Uuid>>,
) -> ApiResult<Json<ApiResponse<crate::server::shared::handlers::traits::BulkDeleteResponse>>> {
    let daemons = load_for_bulk_delete::<Daemon>(&state, &auth, &ids).await?;
    end_sessions_of_deleted_daemons(&state, &daemons).await?;
    generated::bulk_delete(state, auth, ApiJson(ids)).await
}

/// Request body for emailing an install command to the authenticated user. The server builds
/// the command from the daemon record, exactly as [`get_install_command`] does; the client only
/// picks which method's command to send.
#[derive(Deserialize, Serialize, utoipa::ToSchema)]
pub struct EmailInstallCommandRequest {
    /// The daemon whose command to send.
    pub daemon_id: Uuid,
    /// The same purpose and advanced settings `GET /{id}/install-command` takes.
    #[serde(flatten)]
    pub query: InstallCommandQuery,
    /// Operating system the command targets.
    pub os: DaemonOs,
    /// Send the docker compose instead of the binary command. Linux only.
    #[serde(default)]
    pub docker: bool,
    /// The daemon's api key, from the provision response. Required when `purpose` embeds the
    /// key (`install`, `rekey`) and rejected otherwise. The server stores only its hash, so it
    /// can't fill the key in itself; it checks this one against the daemon's bound key.
    pub api_key: Option<String>,
}

/// Email the install command to the authenticated user's email address.
///
/// Requires a verified email: the endpoint mails on demand, so an unproven address would let
/// anyone send Scanopy mail to an inbox they don't own.
///
/// Session-only, and `IsUser` says so at the extractor rather than in the body. "The current user"
/// has no answer for an automation identity: a user API key carries `user_id` but no address, so
/// this endpoint could never serve one. An API key that wants the command reads it directly from
/// `GET /api/v1/daemons/{id}/install-command`.
#[utoipa::path(
    post,
    path = "/email-install-command",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "email_install_command",
    summary = "Email install command to current user",
    request_body = EmailInstallCommandRequest,
    responses(
        (status = 200, description = "Email sent", body = EmptyApiResponse),
        (status = 400, description = "Email service not configured, no command for this method, or api key missing or not this daemon's", body = ApiErrorResponse),
        (status = 403, description = "User session or verified email required", body = ApiErrorResponse),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
async fn email_install_command(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<And<IsUser, Can<DaemonApiKey, Read>>>>,
    ApiJson(request): ApiJson<EmailInstallCommandRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    // Unreachable: `IsUser` has already rejected every variant that lacks an address, and the
    // `User` variant's email is a plain `EmailAddress`, not an `Option`. Kept as a fallback that
    // returns the same error the extractor would, so a future widening of the extractor fails
    // honestly instead of claiming the account has no email.
    let email = auth
        .entity
        .email()
        .cloned()
        .ok_or_else(ApiError::user_required)?;

    let email_service = state
        .services
        .email_service
        .as_ref()
        .ok_or_else(|| ApiError::bad_request("Email service is not configured"))?;

    let daemon = load_accessible::<Daemon>(&state, &auth, &request.daemon_id).await?;

    let artifacts = crate::server::daemons::r#impl::install_artifacts::build_install_artifacts(
        &state.config.public_url,
        &daemon,
        Some(&request.query.install_config()),
        &request.query.credential_refs(),
        request.query.purpose,
        DaemonDownload::for_request(&state, request.query.offline, request.query.copied_folder)
            .await?,
    );
    let command = artifacts
        .command(request.os, request.docker)
        .ok_or_else(|| ApiError::bad_request("No install command for this method"))?;
    // A copied folder's install starts with its download, as the wizard shows.
    let copied_folder = artifacts.copied_folder.as_ref();
    let download = copied_folder.map(|folder| match request.os {
        DaemonOs::Windows => folder.windows.as_str(),
        _ => folder.unix.as_str(),
    });

    let api_key = match (request.query.purpose.embeds_key(), &request.api_key) {
        (true, Some(api_key)) => {
            let bound_key = match daemon.base.api_key_id {
                Some(key_id) => {
                    state
                        .services
                        .daemon_api_key_service
                        .get_by_id(&key_id)
                        .await?
                }
                None => None,
            };
            if bound_key.is_none_or(|key| key.base.key != hash_api_key(api_key)) {
                return Err(ApiError::bad_request(
                    "Api key does not belong to this daemon",
                ));
            }
            Some(api_key.as_str())
        }
        (true, None) => {
            return Err(ApiError::bad_request(
                "This command needs the daemon's api key",
            ));
        }
        (false, Some(_)) => {
            return Err(ApiError::bad_request("This command carries no api key"));
        }
        (false, None) => None,
    };
    // Every command that names the key gets it: the install, and a copied folder's download,
    // which reports its progress with it.
    let with_key = |text: &str| match api_key {
        Some(api_key) => text.replace(API_KEY_PLACEHOLDER, api_key),
        None => text.to_string(),
    };
    let steps = crate::server::email::messages::install_command::InstallSteps {
        install_requires: &[],
        download: download.map(with_key),
        remove_download: None,
        install: with_key(command),
    };

    // `?` rather than a formatted `internal_error`: the latter put the mail server's raw
    // reply — relay hostname and provider diagnostics included — into the response body,
    // where the client's error middleware showed it to the user in a toast.
    email_service
        .send_install_command_email(
            email,
            steps,
            crate::server::email::messages::install_command::InstallTarget::Daemon,
        )
        .await?;

    publish_daemon_install_emailed(
        &state,
        &auth,
        InstallCommandTarget::Daemon {
            os: request.os,
            method: InstallMethod::from_docker(request.docker),
        },
    )
    .await?;

    Ok(Json(ApiResponse::success(())))
}

/// Publish a daemon install command email as the caller.
async fn publish_daemon_install_emailed<P: PermissionRequirement>(
    state: &AppState,
    auth: &Authorized<P>,
    target: InstallCommandTarget,
) -> Result<(), ApiError> {
    let organization_id = auth.require_organization_id()?;
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;
    state
        .services
        .event_bus
        .publish(Event::new(
            OrgScope { organization_id },
            AnalyticsOperation::InstallCommandEmailed {
                plan: organization.base.plan,
                target,
            },
            auth.entity.clone(),
        ))
        .await;
    Ok(())
}

/// Report daemon install progress
///
/// Internal endpoint for `scanopy daemon install`: the stage the install reached, or the coded
/// cause that stopped it. The report goes on the daemon the key belongs to, so it carries no id.
#[utoipa::path(
    post,
    path = "/install-report",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = InstallReportRequest,
    responses(
        (status = 200, description = "Accepted. Not stored while install reports are paused", body = EmptyApiResponse),
        (status = 400, description = "The failure belongs to another stage", body = ApiErrorResponse),
        // Install reports paused: comes back with the store.
        // (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn receive_install_report(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    ApiJson(request): ApiJson<InstallReportRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let report = request.into_report().ok_or_else(|| {
        ApiError::bad_request("The failure belongs to another stage than the one reported")
    })?;
    let entity = auth.into_entity();
    let (Some(_daemon_id), Some(_site_id)) = (entity.daemon_id(), entity.daemon_site_id()) else {
        return Err(ApiError::not_authenticated());
    };
    // Install reports paused until the Terms of Service update that allows install reports. An
    // older installer that still sends one gets a success, and nothing is stored. To bring them
    // back, restore this call.
    // state
    //     .services
    //     .daemon_service
    //     .record_install_report(daemon_id, site_id, report, entity)
    //     .await?;
    let _ = (state, report);
    Ok(Json(ApiResponse::success(())))
}

/// Check daemon install against the server
///
/// Internal endpoint for `scanopy daemon install`: whether the server would refuse the daemon
/// the key belongs to, given the version and OS the installer is about to install, and whether
/// that daemon has connected. Changes nothing.
#[utoipa::path(
    post,
    path = "/install-check",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = DaemonStartupRequest,
    responses(
        (status = 200, description = "What the daemon's connection would meet", body = ApiResponse<DaemonInstallCheck>),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn check_install(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    ApiJson(request): ApiJson<DaemonStartupRequest>,
) -> ApiResult<Json<ApiResponse<DaemonInstallCheck>>> {
    let entity = auth.into_entity();
    let (Some(daemon_id), Some(site_id)) = (entity.daemon_id(), entity.daemon_site_id()) else {
        return Err(ApiError::not_authenticated());
    };
    let check = state
        .services
        .daemon_service
        .install_check(daemon_id, site_id, &request.daemon_version, request.os)
        .await?;
    Ok(Json(ApiResponse::success(check)))
}

/// User-facing daemon management endpoints (versioned at /api/v1/daemons)
pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_all))
        .routes(routes!(get_by_id, update_daemon, delete_daemon))
        .routes(routes!(get_install_command))
        .routes(routes!(get_upgrade_command))
        .routes(routes!(get_daemon_bundle))
        .routes(routes!(bulk_delete_daemons))
        .routes(routes!(generated::export_csv))
        .routes(routes!(generated::get_field_values))
        .routes(routes!(provision_daemon))
        .routes(routes!(get_provision_eligibility))
        .merge(super::retry::create_router())
        .routes(routes!(test_reachability))
        .routes(routes!(email_install_command))
}

/// Daemon-internal endpoints (unversioned at /api/daemon)
/// These are called by daemons themselves, not by users.
pub fn create_internal_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(register_daemon))
        .routes(routes!(receive_install_report))
        .routes(routes!(check_install))
        .routes(routes!(daemon_startup))
        .routes(routes!(update_capabilities))
        .routes(routes!(receive_work_request))
        .routes(routes!(receive_heartbeat))
}

/// Get all Daemons
///
/// Returns all daemons accessible to the user.
/// Supports pagination via `limit` and `offset` query parameters,
/// and ordering via `group_by`, `order_by`, and `order_direction`.
#[utoipa::path(
    get,
    path = "",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "list_daemons",
    summary = "List daemons",
    params(DaemonFilterQuery),
    responses(
        (status = 200, description = "List of daemons", body = PaginatedApiResponse<DaemonResponse>),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn get_all(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Read>>,
    Query(query): Query<DaemonFilterQuery>,
) -> ApiResult<Json<PaginatedApiResponse<DaemonResponse>>> {
    let scope = ListScope::of(&auth)?;
    Ok(Json(list_page::<Daemon>(&state, &scope, &query).await?))
}

/// Get Daemon by ID
///
/// Returns a specific daemon with computed version status.
#[utoipa::path(
    get,
    path = "/{id}",
    tag = Daemon::ENTITY_NAME_PLURAL,
    operation_id = "get_daemon_by_id",
    summary = "Get daemon by ID",
    params(("id" = Uuid, Path, description = "Daemon ID")),
    responses(
        (status = 200, description = "Daemon found", body = ApiResponse<DaemonResponse>),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
        (status = 403, description = "Access denied", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn get_by_id(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Read>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<DaemonResponse>>> {
    let mut daemon = load_accessible::<Daemon>(&state, &auth, &id).await?;

    // Hydrate tags from junction table
    let tags_map = state
        .services
        .entity_tag_service
        .get_tags_map(&[daemon.id], EntityDiscriminants::Daemon, None)
        .await?;
    if let Some(tags) = tags_map.get(&daemon.id) {
        daemon.base.tags = tags.clone();
    }

    let policy = DaemonVersionPolicy::default();
    let version_status = policy.evaluate(daemon.base.version.as_ref());
    let interfaced_subnet_ids = state
        .services
        .daemon_service
        .get_interfaced_subnet_ids(&daemon.id)
        .await;
    let demo = state
        .services
        .daemon_service
        .site_is_demo(&daemon.base.site_id)
        .await?;

    Ok(Json(ApiResponse::success(DaemonResponse::new(
        daemon,
        version_status,
        interfaced_subnet_ids,
        demo,
    ))))
}

/// Register daemon
///
/// Internal endpoint for daemon self-registration. Creates a host entry
/// and sets up default discovery jobs for the daemon.
#[utoipa::path(
    post,
    path = "/register",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = DaemonRegistrationRequest,
    responses(
        (status = 200, description = "Daemon registered successfully", body = ApiResponse<DaemonRegistrationResponse>),
        (status = 403, description = "Daemon registration disabled in demo mode", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn register_daemon(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    ApiJson(request): ApiJson<DaemonRegistrationRequest>,
) -> ApiResult<Json<ApiResponse<DaemonRegistrationResponse>>> {
    // Delegate to processor for shared registration logic
    // This ensures both DaemonPoll and ServerPoll modes use the same logic
    let response = state
        .services
        .daemon_service
        .process_registration(request, auth.into_entity())
        .await?;

    Ok(Json(ApiResponse::success(response)))
}

/// Daemon startup handshake
///
/// Internal endpoint for daemons to report their version on startup.
/// Updates the daemon's version and last_seen timestamp, returns server capabilities.
#[utoipa::path(
    post,
    path = "/{id}/startup",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Daemon ID")),
    request_body = DaemonStartupRequest,
    responses(
        (status = 200, description = "Startup acknowledged", body = ApiResponse<ServerCapabilities>),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn daemon_startup(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    Path(id): Path<Uuid>,
    ApiJson(request): ApiJson<DaemonStartupRequest>,
) -> ApiResult<Json<ApiResponse<ServerCapabilities>>> {
    let daemon_site_id = auth.site_ids()[0];

    // Validate daemon exists and belongs to the authenticated daemon's site
    let daemon = state
        .services
        .daemon_service
        .get_by_id(&id)
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to get daemon: {}", e)))?
        .ok_or_else(|| ApiError::entity_not_found::<Daemon>(id))?;

    // Not "not found": a daemon registers again on that answer.
    if daemon.base.site_id != daemon_site_id {
        return Err(ApiError::entity_access_denied::<Daemon>(id));
    }

    // Use processor for shared startup logic
    let capabilities = state
        .services
        .daemon_service
        .process_startup(id, request.daemon_version, request.os, auth.into_entity())
        .await?;

    // Only DaemonPoll daemons announce their startup, once per boot.
    state
        .services
        .daemon_service
        .fail_sessions_lost_to_restart(id)
        .await;

    Ok(Json(ApiResponse::success(capabilities)))
}

/// Update daemon capabilities
///
/// Legacy internal endpoint for pre-0.15 daemons to report their interfaced
/// subnets as bare ids. Modern daemons report them via the status heartbeat's
/// `interfaced_subnets` channel; this remains functional so older daemons in a
/// rolling deploy keep reporting (and don't 404).
#[utoipa::path(
    post,
    path = "/{id}/update-capabilities",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Daemon ID")),
    request_body = LegacyCapabilities,
    responses(
        (status = 200, description = "Capabilities updated", body = EmptyApiResponse),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn update_capabilities(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    Path(id): Path<Uuid>,
    ApiJson(updated_capabilities): ApiJson<LegacyCapabilities>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let daemon_site_id = auth.site_ids()[0];

    // Validate daemon exists and belongs to the authenticated daemon's site
    let daemon = state
        .services
        .daemon_service
        .get_by_id(&id)
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to get daemon: {}", e)))?
        .ok_or_else(|| ApiError::entity_not_found::<Daemon>(id))?;

    if daemon.base.site_id != daemon_site_id {
        return Err(ApiError::entity_access_denied::<Daemon>(id));
    }

    // Use processor for shared capabilities update logic
    state
        .services
        .daemon_service
        .process_capabilities(id, updated_capabilities, auth.into_entity())
        .await?;

    Ok(Json(ApiResponse::success(())))
}

/// Request work from server
///
/// Internal endpoint for daemons to poll for pending discovery sessions.
/// Also updates heartbeat and returns any pending cancellation requests.
/// Returns `[next_session, should_cancel]`, plus the session to cancel for daemons that read it
/// (see [`DaemonWorkResponse`]).
#[utoipa::path(
    post,
    path = "/{id}/request-work",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Daemon ID")),
    request_body = DaemonStatus,
    responses(
        (status = 200, description = "Work request processed - returns [Option<Value>, bool, Option<Uuid>]"),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn receive_work_request(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    Path(daemon_id): Path<Uuid>,
    ApiJson(status): ApiJson<DaemonStatus>,
) -> ApiResult<Json<ApiResponse<DaemonWorkResponse<serde_json::Value>>>> {
    let daemon_site_id = auth.site_ids()[0];

    // Validate daemon exists and belongs to the authenticated daemon's site
    let daemon = state
        .services
        .daemon_service
        .get_by_id(&daemon_id)
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to get daemon: {}", e)))?;

    let daemon = match daemon {
        Some(d) => d,
        None => {
            // Daemon was deleted or DB was reset. Version-split the response:
            // - Daemons >= 0.15.0 get DaemonNotRegistered (they handle it explicitly)
            // - Older daemons get DaemonStandby (which they already handle by entering standby)
            let supports_not_registered =
                crate::server::daemons::r#impl::version::supports_unified_discovery(
                    status.version.as_ref(),
                );
            if supports_not_registered {
                return Err(ApiError::coded(
                    StatusCode::NOT_FOUND,
                    ErrorCode::DaemonNotRegistered,
                ));
            } else {
                return Err(ApiError::coded(
                    StatusCode::FORBIDDEN,
                    ErrorCode::DaemonStandby,
                ));
            }
        }
    };

    if daemon.base.site_id != daemon_site_id {
        return Err(ApiError::entity_access_denied::<Daemon>(daemon_id));
    }

    // A daemon on standby gets no work until a scan is started on it
    let daemon = if daemon.base.standby {
        let daemons = &state.services.daemon_service;
        daemons.check_in_on_standby(&daemon).await?
    } else {
        daemon
    };
    if daemon.base.standby {
        return Err(ApiError::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::DaemonStandby,
        ));
    }

    // Use processor for shared heartbeat logic
    state
        .services
        .daemon_service
        .process_status_for(daemon.clone(), status.clone(), auth.entity.clone())
        .await?;

    // Before dispatch and the cancellation read: a session the daemon dropped ends here, and the
    // one promoted in its place goes out in this response.
    state
        .services
        .daemon_service
        .fail_sessions_dropped_by_daemon(&daemon, status.ready_for_work)
        .await;

    // Only dispatch work if daemon reports ready
    let next_session = if status.ready_for_work {
        state
            .services
            .daemon_service
            .get_pending_work(&daemon)
            .await
    } else {
        None
    };
    let cancellation = state
        .services
        .daemon_service
        .get_pending_cancellation(daemon_id)
        .await;

    let has_cancellation = cancellation.is_some();

    // Log work request for tracing/debugging (previously done in service.receive_work_request)
    if next_session.is_some() || has_cancellation {
        tracing::debug!(
            daemon_id = %daemon_id,
            has_work = next_session.is_some(),
            has_cancellation = has_cancellation,
            "Daemon work request processed"
        );
    }

    // Serialize discovery payload for daemon transmission.
    // Unified: build credential_mappings via discovery_service and use with_exposed_credentials()
    // Legacy: use with_exposed_snmp() (SNMP inline in DiscoveryType::Network)
    let next_session_value = match next_session {
        Some(payload) if payload.discovery_type.carries_credential_mappings() => {
            let integration_targets = state
                .services
                .discovery_service
                .get_integration_targets_for_session(&payload.session_id)
                .await;
            let request = state
                .services
                .discovery_service
                .build_daemon_request(
                    &payload,
                    daemon_site_id,
                    &integration_targets,
                    daemon.base.version.as_ref(),
                    state
                        .services
                        .daemon_service
                        .site_subnets(daemon_site_id)
                        .await,
                    state
                        .services
                        .daemon_service
                        .subnets_scanned_elsewhere(&payload)
                        .await,
                )
                .await;
            Some(request.with_exposed_credentials())
        }
        Some(payload) => Some(payload.with_exposed_snmp()),
        None => None,
    };

    Ok(Json(ApiResponse::success(DaemonWorkResponse {
        next_session: next_session_value,
        cancel: has_cancellation,
        cancel_session_id: cancellation,
        sends_cancel_session_id: crate::server::daemons::r#impl::version::reads_cancel_session_id(
            status.version.as_ref(),
        ),
    })))
}

/// Receive daemon heartbeat (deprecated)
///
/// Internal endpoint for legacy daemons to send periodic heartbeats.
/// New daemons (v0.14.0+) use the /request-work endpoint which includes heartbeat functionality.
/// This endpoint is kept for backwards compatibility and will be removed in a future version.
#[utoipa::path(
    post,
    path = "/{id}/heartbeat",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Daemon ID")),
    request_body = DaemonHeartbeatPayload,
    responses(
        (status = 200, description = "Heartbeat received", body = EmptyApiResponse),
        (status = 404, description = "Daemon not found", body = ApiErrorResponse),
    ),
    security(("daemon_api_key" = []))
)]
async fn receive_heartbeat(
    State(state): State<Arc<AppState>>,
    auth: Authorized<IsDaemon>,
    Path(id): Path<Uuid>,
    ApiJson(request): ApiJson<DaemonHeartbeatPayload>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let daemon_site_id = auth.site_ids()[0];

    // Validate daemon exists and belongs to the authenticated daemon's site
    let daemon = state
        .services
        .daemon_service
        .get_by_id(&id)
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to get daemon: {}", e)))?
        .ok_or_else(|| ApiError::entity_not_found::<Daemon>(id))?;

    if daemon.base.site_id != daemon_site_id {
        return Err(ApiError::entity_access_denied::<Daemon>(id));
    }

    // Use processor for shared heartbeat logic (same as request-work)
    // Legacy daemons assumed ready (existing behavior)
    let status = crate::daemon::runtime::state::DaemonStatus {
        url: Some(request.url),
        name: request.name,
        mode: request.mode,
        version: None, // Old daemons don't send version in heartbeat
        capabilities: LegacyCapabilities::default(),
        interfaced_subnets: None,
        interfaces_fingerprint: None,
        ready_for_work: true,
        os: None, // Old daemons don't report their OS
    };
    state
        .services
        .daemon_service
        .process_status(id, status, auth.into_entity())
        .await?;

    Ok(Json(ApiResponse::success(())))
}

// ============================================================================
// Pre-provisioning (ServerPoll mode only)
// ============================================================================

/// Load the daemon a re-provision request targets, enforcing tenant access and the
/// mint-a-fresh-key safety guard.
///
/// Re-provisioning always mints a new key, which is safe in exactly two situations: a daemon
/// that has never checked in (the create flow re-running because advanced settings changed),
/// and a legacy daemon with no bound key (its separate site-shared key row is untouched, so
/// it keeps authenticating until it is reconfigured). For a live provisioned daemon the new key
/// would take effect with no way for the daemon to learn it — silently cutting it off — so that
/// case is refused. Rotating a live daemon's key has its own endpoint.
async fn load_reprovision_target(
    state: &AppState,
    daemon_id: Uuid,
    site_ids: &[Uuid],
) -> ApiResult<Daemon> {
    let daemon = state
        .services
        .daemon_service
        .get_by_id(&daemon_id)
        .await?
        .filter(|daemon| site_ids.contains(&daemon.base.site_id))
        .ok_or_else(|| ApiError::entity_not_found::<Daemon>(daemon_id))?;

    if daemon.base.last_seen.is_some() && daemon.base.api_key_id.is_some() {
        return Err(ApiError::conflict(
            "This daemon is already connected with its own API key. Rotate its key instead of re-provisioning it.",
        ));
    }

    Ok(daemon)
}

/// Whether a new daemon can be provisioned
///
/// The create wizard reads this before its first step, so a refusal from `POST /provision`
/// (no verified owner and a daemon already exists) stops the user up front rather than after
/// they have configured everything. Reads only the caller's own organization.
#[utoipa::path(
    get,
    path = "/provision-eligibility",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "get_provision_eligibility",
    summary = "Check whether a new daemon can be provisioned",
    responses(
        (status = 200, description = "Provisioning eligibility", body = ApiResponse<ProvisionEligibility>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_provision_eligibility(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Write>>,
) -> ApiResult<Json<ApiResponse<ProvisionEligibility>>> {
    let organization_id = auth.require_organization_id()?;
    let eligibility = state
        .services
        .daemon_service
        .provision_eligibility(organization_id, &auth.site_ids())
        .await?;

    Ok(Json(ApiResponse::success(eligibility)))
}

/// Provision a Daemon, or re-provision an existing one
///
/// Creates a daemon record on the server before the daemon is installed and mints an API key
/// bound to it 1:1. Returns the daemon record and that key, which is shown only once and must
/// be configured on the daemon.
///
/// When `daemon_id` is supplied the existing record is reused instead of creating a new one,
/// giving a legacy daemon (one with no bound key) a pathway to a dedicated key without losing
/// its host, discovery jobs, or history. Re-provisioning always mints a fresh key.
///
/// Install commands are not built here — fetch them from the install-command endpoint, which
/// builds them idempotently and fills in the key this returns. That keeps a display-only
/// regenerate (an OS switch, an advanced-setting change) from re-minting the key.
#[utoipa::path(
    post,
    path = "/provision",
    tags = [Daemon::ENTITY_NAME_PLURAL],
    operation_id = "provision_daemon",
    summary = "Provision or re-provision daemon",
    request_body = ProvisionDaemonRequest,
    responses(
        (status = 201, description = "Daemon provisioned successfully", body = ApiResponse<ProvisionDaemonResponse>),
        (status = 400, description = "Invalid request", body = ApiErrorResponse),
        (status = 403, description = "Forbidden", body = ApiErrorResponse),
        (status = 409, description = "Daemon is live and already has a bound key", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn provision_daemon(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Write>>,
    ApiJson(request): ApiJson<ProvisionDaemonRequest>,
) -> ApiResult<Json<ApiResponse<ProvisionDaemonResponse>>> {
    let site_ids = auth.site_ids();
    // The name goes into the install command and the compose file, where a line break ends its line.
    if let Some(name) = &request.name
        && name.chars().any(char::is_control)
    {
        return Err(ApiError::validation(ErrorCode::ValidationInvalidFormat {
            field: "name".to_string(),
        }));
    }

    let seeded_credential_ids: Vec<Uuid> = request
        .seed_credential_refs
        .iter()
        .map(|target| target.credential_id())
        .collect();
    state
        .services
        .credential_service
        .validate_ids_in_org(&seeded_credential_ids, auth.require_organization_id()?)
        .await?;

    // ---- Resolve the target daemon, enforcing tenant access ---------------------------
    // `load_reprovision_target` access-checks the existing record; the create path is checked
    // here against the requested site. Everything past this point is mechanics, and lives
    // in the service so the integrated-daemon bootstrap can share it.
    let existing_daemon = match request.daemon_id {
        Some(daemon_id) => Some(load_reprovision_target(&state, daemon_id, &site_ids).await?),
        None => {
            let site_id = request.site_id.ok_or_else(|| {
                ApiError::bad_request("site_id is required when provisioning a new daemon")
            })?;
            validate_site_access(Some(site_id), &site_ids, "provision daemon")?;
            None
        }
    };

    let (created_daemon, plaintext) = state
        .services
        .daemon_service
        .provision(&request, existing_daemon, auth.entity.clone())
        .await?;

    // Compute version status for response
    let policy = DaemonVersionPolicy::default();
    let version_status = policy.evaluate(created_daemon.base.version.as_ref());
    let demo = state
        .services
        .daemon_service
        .site_is_demo(&created_daemon.base.site_id)
        .await?;

    // Install commands are not built here — the caller fetches them from the install-command
    // endpoint (which fills in the key returned below). That keeps a display-only regenerate
    // from re-minting the key.
    Ok(Json(ApiResponse::success(ProvisionDaemonResponse {
        // Freshly provisioned; interfaced subnets populate on first heartbeat.
        daemon: DaemonResponse::new(created_daemon, version_status, Vec::new(), demo),
        daemon_api_key: plaintext,
    })))
}

// ============================================================================
// Reachability Testing
// ============================================================================

/// Test reachability of a daemon URL
///
/// Performs a TCP connection test and optionally an HTTP health check
/// to verify that a daemon URL is reachable from the server. With `daemon_id` it tests that daemon's
/// stored address, and checks its certificate the way the server's polls do.
#[utoipa::path(
    post,
    path = "/test-reachability",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "test_daemon_reachability",
    summary = "Test reachability of a daemon URL",
    request_body = TestReachabilityRequest,
    responses(
        (status = 200, description = "Reachability test result", body = ApiResponse<TestReachabilityResponse>),
        (status = 400, description = "Invalid URL", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn test_reachability(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Write>>,
    ApiJson(request): ApiJson<TestReachabilityRequest>,
) -> axum::response::Response {
    // Resolving, connecting to and health-checking a user-chosen address takes up to its
    // timeouts by design, so it stays out of the server's latency histogram.
    let mut response = check_reachability(&state, &auth, request)
        .await
        .into_response();
    response
        .extensions_mut()
        .insert(crate::server::shared::types::api::LatencyExempt);
    response
}

async fn check_reachability(
    state: &AppState,
    auth: &Authorized<Can<Daemon, Write>>,
    request: TestReachabilityRequest,
) -> ApiResult<Json<ApiResponse<TestReachabilityResponse>>> {
    let service = &state.services.daemon_service;
    let daemon = match &request.daemon_id {
        Some(id) => Some(load_accessible::<Daemon>(state, auth, id).await?),
        None => None,
    };
    let url = daemon
        .as_ref()
        .map_or(&request.url, |daemon| &daemon.base.url);

    // Parse the URL
    let parsed = url::Url::parse(url).map_err(|_| ApiError::bad_request("Invalid URL format"))?;

    let host = parsed
        .host_str()
        .ok_or_else(|| ApiError::bad_request("URL must contain a host"))?;

    // A name that doesn't resolve is a reachability answer, not a bad request: it's what the
    // wizard shows.
    let addrs = resolve_daemon_url(&parsed).await?;
    if addrs.is_empty() {
        return Ok(Json(ApiResponse::success(unreachable(
            DaemonReachProblem::Dns,
            format!("Could not resolve host: {host}"),
        ))));
    }

    // SSRF protection: reject private IPs in cloud mode only.
    // Self-hosted deployments (Commercial/Community) need to reach LAN daemons.
    if !may_connect(&addrs, DaemonUrlPolicy::from_config(&state.config)) {
        return Err(ApiError::bad_request(
            "Cannot test reachability to private/loopback addresses",
        ));
    }

    let port = addrs[0].port();
    if let Err((problem, message)) =
        dial(&addrs, host, port, std::time::Duration::from_secs(5)).await
    {
        return Ok(Json(ApiResponse::success(unreachable(problem, message))));
    }

    let peer = match &daemon {
        Some(daemon) => daemon.https_peer(),
        None => request.behind_proxy.then_some(HttpsPeer::Proxy),
    };
    // Optional health check. A proxy answers over HTTPS before the daemon behind it runs, so that much
    // is always checked.
    let health = if request.check_health || peer == Some(HttpsPeer::Proxy) {
        let health_url = format!("{}/api/health", url.trim_end_matches('/'));
        let tls = match &daemon {
            Some(daemon) if daemon.serves_own_https() => {
                let api_key = service.get_daemon_api_key(daemon).await?;
                DaemonTlsKey::from_api_key(&api_key).client_config()?
            }
            _ => TrustedCaBundle::daemon_client_config(state.services.trusted_ca.as_deref()),
        };
        // Pin the request to the already-validated resolved address so reqwest
        // does not independently re-resolve the hostname — this closes the
        // DNS-rebinding TOCTOU where a name resolves to a public IP during the
        // SSRF check above and to an internal IP for this request.
        let client = outbound::local_client()
            .timeout(std::time::Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .resolve(host, addrs[0])
            .use_preconfigured_tls(tls)
            .build()
            .map_err(|e| ApiError::internal_error(&e.to_string()))?;

        match check_health(&client, &health_url, port, peer).await {
            Ok(healthy) => request.check_health.then_some(healthy),
            Err((problem, message))
                if request.check_health
                    || problem.is_proxy_certificate()
                    || problem == DaemonReachProblem::NoHttps =>
            {
                return Ok(Json(ApiResponse::success(unreachable(problem, message))));
            }
            Err(_) => None,
        }
    } else {
        None
    };

    Ok(Json(ApiResponse::success(TestReachabilityResponse {
        reachable: true,
        error: None,
        health,
        problem: (health == Some(false)).then_some(DaemonReachProblem::NotScanopy),
    })))
}

fn unreachable(problem: DaemonReachProblem, message: String) -> TestReachabilityResponse {
    TestReachabilityResponse {
        reachable: false,
        error: Some(message),
        health: None,
        problem: Some(problem),
    }
}

/// Asks the daemon's health endpoint whether a Scanopy daemon answers. A connection that opens and
/// then gets no answer is a port forward or proxy in front of a host that drops the traffic (Docker's
/// published ports accept every connection), so it counts as no answer, not as another service.
/// `peer` is who answers at an `https://` address, which gives a failed handshake a name of its own.
async fn check_health(
    client: &reqwest::Client,
    url: &str,
    port: u16,
    peer: Option<HttpsPeer>,
) -> Result<bool, (DaemonReachProblem, String)> {
    match client.get(url).send().await {
        Ok(response) => Ok(response.status().is_success()),
        Err(e) if e.is_timeout() => Err((
            DaemonReachProblem::TimedOut,
            format!(
                "The connection to port {port} opened, but nothing answered. A firewall behind a port forward or proxy drops the traffic."
            ),
        )),
        Err(e) if e.is_connect() => match peer.and_then(|peer| peer.problem(&e)) {
            Some(problem) => Err((problem, problem.name().to_string())),
            // A failed handshake (TLS against a plain HTTP port, say) is something else answering.
            None => Ok(false),
        },
        // The connection opened and closed with no reply: a port forward or proxy accepted it,
        // and nothing listens behind it (Docker Desktop's published ports do this).
        Err(_) => Err((
            DaemonReachProblem::Refused,
            format!(
                "The connection to port {port} opened, then closed with no answer. A port forward or proxy accepts the connection, and nothing listens behind it."
            ),
        )),
    }
}

/// Opens a TCP connection to the daemon's address, the way the server's poll does, and names why
/// it failed.
async fn dial(
    addrs: &[std::net::SocketAddr],
    host: &str,
    port: u16,
    timeout: std::time::Duration,
) -> Result<(), (DaemonReachProblem, String)> {
    // The server testing a daemon URL, not a probe.
    #[allow(clippy::disallowed_methods)]
    let result = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addrs)).await;
    let error = match result {
        Ok(Ok(_stream)) => return Ok(()),
        Ok(Err(e)) => e,
        Err(_) => {
            return Err((
                DaemonReachProblem::TimedOut,
                format!(
                    "Connection timed out after {} seconds — could not reach {host}:{port}",
                    timeout.as_secs()
                ),
            ));
        }
    };
    Err(match error.kind() {
        std::io::ErrorKind::ConnectionRefused => (
            DaemonReachProblem::Refused,
            format!("Connection refused — no service is listening on port {port} at {host}"),
        ),
        std::io::ErrorKind::TimedOut => (
            DaemonReachProblem::TimedOut,
            format!(
                "Connection timed out — {host}:{port} may be unreachable or a firewall is blocking the port"
            ),
        ),
        std::io::ErrorKind::AddrNotAvailable
        | std::io::ErrorKind::HostUnreachable
        | std::io::ErrorKind::NetworkUnreachable => (
            DaemonReachProblem::AddressUnavailable,
            format!("Address not available — {host}"),
        ),
        _ => (
            DaemonReachProblem::Other,
            format!("Connection failed: {error}"),
        ),
    })
}

#[cfg(test)]
mod reachability_tests {
    use super::*;

    /// A host that answers with nothing on the port is refused, not timed out: the fix is to wait
    /// for the install, not to open a firewall.
    #[tokio::test]
    async fn a_closed_port_is_refused() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = closed.local_addr().unwrap();
        drop(closed);
        let refused = dial(
            &[addr],
            "127.0.0.1",
            addr.port(),
            std::time::Duration::from_secs(2),
        )
        .await;
        assert_eq!(refused.unwrap_err().0, DaemonReachProblem::Refused);
    }

    /// A port forward in front of a host that drops the traffic accepts the connection and never
    /// answers. That is no answer, not another service on the port.
    #[tokio::test]
    async fn a_connection_that_never_answers_is_timed_out_not_another_service() {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let _held = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((stream, _)) = silent.accept().await {
                open.push(stream);
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_millis(500))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        let answer = check_health(&client, &url, port, None).await;
        assert_eq!(answer.unwrap_err().0, DaemonReachProblem::TimedOut);
    }

    /// A port forward with nothing behind it accepts the connection and closes it unanswered:
    /// nothing listens, so it isn't another service.
    #[tokio::test]
    async fn a_connection_closed_with_no_answer_is_nothing_listening() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                drop(stream);
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        let answer = check_health(&client, &url, port, None).await;
        assert_eq!(answer.unwrap_err().0, DaemonReachProblem::Refused);
    }

    /// A service that answers with something other than a daemon's health check is another
    /// service on the port.
    #[tokio::test]
    async fn an_answer_that_is_not_a_daemon_is_another_service() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
                    .await;
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        assert_eq!(check_health(&client, &url, port, None).await, Ok(false));
    }

    /// The certificate is for `localhost`, signed by CA A.
    #[tokio::test]
    async fn a_proxys_certificate_problem_is_named() {
        use crate::server::shared::trusted_ca::test_support::{CA_A, serve_test_tls};
        use std::time::Duration;

        #[derive(Debug)]
        struct FarFuture;
        impl rustls::time_provider::TimeProvider for FarFuture {
            fn current_time(&self) -> Option<rustls::pki_types::UnixTime> {
                Some(rustls::pki_types::UnixTime::since_unix_epoch(
                    Duration::from_secs(400 * 366 * 24 * 60 * 60),
                ))
            }
        }

        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), CA_A).unwrap();
        let ca = TrustedCaBundle::load(file.path()).unwrap();
        let trusting = TrustedCaBundle::daemon_client_config(Some(&ca));
        let mut later = trusting.clone();
        later.time_provider = std::sync::Arc::new(FarFuture);
        let port = serve_test_tls().await;

        for (host, tls, expected) in [
            ("localhost", trusting.clone(), Ok(true)),
            (
                "localhost",
                TrustedCaBundle::daemon_client_config(None),
                Err(DaemonReachProblem::ProxyCertificateUntrusted),
            ),
            (
                "daemon.example.com",
                trusting,
                Err(DaemonReachProblem::ProxyCertificateOtherName),
            ),
            (
                "localhost",
                later,
                Err(DaemonReachProblem::ProxyCertificateNotCurrent),
            ),
        ] {
            let client = crate::server::shared::outbound::local_client()
                .resolve(host, std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .use_preconfigured_tls(tls)
                .build()
                .unwrap();
            let url = format!("https://{host}:{port}/api/health");
            let answer = check_health(&client, &url, port, Some(HttpsPeer::Proxy)).await;
            assert_eq!(answer.map_err(|(problem, _)| problem), expected, "{host}");
        }
    }

    #[tokio::test]
    async fn a_proxys_address_that_answers_without_https_is_named() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            axum::serve(listener, axum::Router::new()).await.unwrap();
        });
        let client = crate::server::shared::outbound::local_client()
            .use_preconfigured_tls(TrustedCaBundle::daemon_client_config(None))
            .build()
            .unwrap();
        let url = format!("https://127.0.0.1:{port}/api/health");
        let answer = check_health(&client, &url, port, Some(HttpsPeer::Proxy)).await;
        assert_eq!(answer.unwrap_err().0, DaemonReachProblem::NoHttps);
    }
}

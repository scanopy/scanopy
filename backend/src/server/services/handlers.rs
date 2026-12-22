use crate::server::auth::middleware::features::ensure_tagging_allowed;
use crate::server::auth::middleware::permissions::{Authorized, Can, Read, Write};
use crate::server::hosts::r#impl::base::{Host, host_primary_address_join};
use crate::server::services::definitions::ServiceDefinitionRegistry;
use crate::server::services::r#impl::categories::ServiceCategory;
use crate::server::services::r#impl::patterns::MatchConfidence;
use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::handlers::list::list_page;
use crate::server::shared::handlers::ordering::{OrderField, case_sql};
use crate::server::shared::handlers::query::{
    FilterQueryExtractor, OrderDirection, PaginationParams, narrow_by_tags_and_search,
};
use crate::server::shared::handlers::traits::ListScope;
use crate::server::shared::handlers::traits::update_handler;
use crate::server::shared::services::entity_fields::validate_references;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::{Entity, Storable};
use crate::server::shared::types::api::ApiJson;
use crate::server::shared::types::api::{
    ApiError, ApiErrorResponse, ApiResponse, ApiResult, PaginatedApiResponse,
};
use crate::server::shared::types::entities::{EntitySource, EntitySourceDiscriminants};
use crate::server::shared::types::guest_state::GuestState;
use crate::server::shared::types::metadata::HasId;
use crate::server::shared::validation::validate_site_access;
use crate::server::{
    config::AppState,
    services::r#impl::{api::CreateServiceRequest, base::Service},
};
use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

// ============================================================================
// Service Ordering
// ============================================================================

/// Fields that services can be ordered/grouped by.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, Default, utoipa::ToSchema, strum::EnumIter,
)]
#[serde(rename_all = "snake_case")]
pub enum ServiceOrderField {
    #[default]
    CreatedAt,
    Name,
    UpdatedAt,
    /// Sort by the parent host's title — the full [`Host::display_name`] ladder, so the Host
    /// column on the Services tab orders by the same strings it draws. Requires a JOIN to `hosts`
    /// and, for the ladder's last rung, to the primary-address subquery.
    ///
    /// The address rung is not optional here despite that extra join. This column is `groupable`,
    /// and the client renders its group headers from the full ladder: stopping at the chassis id
    /// would group an address-titled host together with one that has no title at all, interleave
    /// their services, and leave the client drawing two alternating headers over the mixture.
    ///
    /// [`Host::display_name`]: crate::server::hosts::r#impl::base::Host::display_name
    Host,
    SiteId,
    Position,
    /// Sort by what the service *is* (Postgres, Nginx, ...) rather than what it
    /// was named. Plain text column, no JOIN. The column holds the JSON-encoded id (`"Postgres"`),
    /// so the expression strips the quotes: a group value or field value is then the bare id the
    /// client groups and filters on.
    ServiceDefinition,
    /// Sort by when discovery last observed the service. Surfaces stale assets.
    LastSeenAt,
    /// Sort by the containerizing service's name. Requires JOIN to services table.
    ContainerizedBy,
    /// Sort by how confident discovery was in the match (`source.details.confidence`). Services
    /// matched without a confidence sort last.
    MatchConfidence,
    /// Sort by how the service came to exist (`source.type`).
    Source,
    /// The category of the service's definition (`Database`, `NetworkCore`, ...), in
    /// [`ServiceCategory::list_order`]: applications before network plumbing. The Services tab
    /// groups by it by default.
    Category,
}

/// The service's definition id, unquoted: the column holds it JSON-encoded.
const SERVICE_DEFINITION_SQL: &str = r#"btrim(services.service_definition, '"')"#;

/// The category each definition is listed under, from `ServiceDefinition::category`.
static SERVICE_CATEGORY_SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let definitions = ServiceDefinitionRegistry::all_service_definitions();
    case_sql(
        SERVICE_DEFINITION_SQL,
        definitions
            .iter()
            .map(|definition| (definition.id(), definition.category().id())),
    )
});

/// The position of each definition's category in [`ServiceCategory::list_order`], padded so it
/// sorts as text.
static SERVICE_CATEGORY_RANK_SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let order = ServiceCategory::list_order();
    let ranks: Vec<(&'static str, String)> = ServiceDefinitionRegistry::all_service_definitions()
        .iter()
        .map(|definition| {
            let rank = order
                .iter()
                .position(|category| *category == definition.category())
                .unwrap_or_default();
            (definition.id(), format!("{rank:03}"))
        })
        .collect();
    case_sql(
        SERVICE_DEFINITION_SQL,
        ranks.iter().map(|(id, rank)| (*id, rank.as_str())),
    )
});

/// The owning host's title in SQL, built once: `to_sql` hands out `&'static str`.
static SERVICE_HOST_TITLE_SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    crate::server::hosts::r#impl::name_ladder::display_name_sql("service_host", "primary_interface")
});

impl OrderField for ServiceOrderField {
    fn to_sql(&self) -> &'static str {
        match self {
            Self::CreatedAt => "services.created_at",
            Self::Name => "services.name",
            Self::UpdatedAt => "services.updated_at",
            Self::SiteId => "services.site_id",
            Self::Position => "services.position",
            Self::ServiceDefinition => SERVICE_DEFINITION_SQL,
            Self::Category => SERVICE_CATEGORY_SQL.as_str(),
            Self::LastSeenAt => "services.last_seen_at",
            Self::Host => SERVICE_HOST_TITLE_SQL.as_str(),
            Self::ContainerizedBy => "COALESCE(container_service.name, '')",
            Self::MatchConfidence => "services.source->'details'->>'confidence'",
            Self::Source => "services.source->>'type'",
        }
    }

    fn sorts_by_site_name(&self) -> bool {
        matches!(self, Self::SiteId)
    }

    fn nulls_last(&self) -> bool {
        matches!(self, Self::MatchConfidence)
    }

    fn rank_sql(&self) -> Option<&'static str> {
        match self {
            Self::Category => Some(SERVICE_CATEGORY_RANK_SQL.as_str()),
            _ => None,
        }
    }

    fn join_sql(&self) -> Option<&'static str> {
        match self {
            Self::Host => Some(concat!(
                "LEFT JOIN hosts AS service_host ON services.host_id = service_host.id ",
                host_primary_address_join!("service_host")
            )),
            Self::ContainerizedBy => Some(
                "LEFT JOIN services AS container_service ON \
                 services.virtualization_service_id = container_service.id",
            ),
            _ => None,
        }
    }
}

// ============================================================================
// Service Filter Query
// ============================================================================

/// Query parameters for filtering and ordering services.
#[derive(Deserialize, Default, Debug, Clone, IntoParams)]
pub struct ServiceFilterQuery {
    /// Filter by site ID. Repeat the parameter to pass several.
    #[serde(alias = "site_id")]
    pub site_ids: Option<Vec<Uuid>>,
    /// Filter by host ID. Repeat the parameter to pass several.
    #[serde(alias = "host_id")]
    pub host_ids: Option<Vec<Uuid>>,
    /// Filter by specific entity IDs (for selective loading)
    pub ids: Option<Vec<Uuid>>,
    /// Only services with one of these definitions.
    pub service_definitions: Option<Vec<String>>,
    /// Filter by the service containerizing this one. Repeat for several.
    pub virtualization_service_ids: Option<Vec<Uuid>>,
    /// Filter by the name of the service containerizing this one, the value "Containerized"
    /// groups on. Repeat for several.
    pub virtualization_service_names: Option<Vec<String>>,
    /// `true` also returns services nothing containerizes. Set on its own it
    /// returns only those — the "Not Containerized" choice in the UI's filter.
    pub include_uncontainerized: Option<bool>,
    /// Filter by how the service came to exist (`source.type`). Repeat for several.
    pub sources: Option<Vec<EntitySourceDiscriminants>>,
    /// Filter by match confidence (`source.details.confidence`). Repeat for several. Only
    /// services discovery matched to a definition carry one.
    pub match_confidences: Option<Vec<MatchConfidence>>,
    /// Filter by the run state of the container a service is, at the last scan. Repeat for several.
    pub guest_states: Option<Vec<GuestState>>,
    /// Filter by tag IDs (returns services that have ANY of the specified tags)
    pub tag_ids: Option<Vec<Uuid>>,
    /// Tag sets the service must hold one tag from each of. Each entry is a comma-separated
    /// list of tag ids; a service matches when it holds at least one tag of every entry. One
    /// entry per tag group the list is filtered by.
    pub tag_sets: Option<Vec<String>>,
    /// Free-text search. Case-insensitive substring match against the service's
    /// name and definition, and against the name of the host it runs on.
    pub search: Option<String>,
    /// Primary ordering field (used for grouping). Always sorts ASC to keep groups together.
    pub group_by: Option<ServiceOrderField>,
    /// Secondary ordering field (sorting within groups or standalone sort).
    pub order_by: Option<ServiceOrderField>,
    /// Group by the tag each row holds from this tag group, in the group's tag order. Takes
    /// the place of `group_by`.
    pub group_by_tag_group: Option<Uuid>,
    /// Sort by the position of the tag each row holds from this tag group. Takes the place of
    /// `order_by`.
    pub order_by_tag_group: Option<Uuid>,
    /// Direction for order_by field (group_by always uses ASC).
    pub order_direction: Option<OrderDirection>,
    /// Only services exposed on one of these port numbers, over either protocol.
    pub ports: Option<Vec<u16>>,
    /// Exclude services belonging to these categories.
    pub exclude_categories: Option<Vec<ServiceCategory>>,
    /// Maximum number of results to return (1-1000, default: 50). Use 0 for no limit.
    #[param(minimum = 0, maximum = 1000)]
    pub limit: Option<u32>,
    /// Number of results to skip. Default: 0.
    #[param(minimum = 0)]
    pub offset: Option<u32>,
    /// As-of timestamp (ISO 8601). When set, returns SCD2 state as of this
    /// instant (snapshot view) instead of live state.
    pub at: Option<chrono::DateTime<chrono::Utc>>,
    /// `true` returns only services discovery hasn't observed within their
    /// site's staleness window; `false` returns only those it has. Omit for
    /// both. Evaluated per row against the service's own site's window.
    pub stale: Option<bool>,
    /// Only services discovery last observed at or after this time (ISO 8601).
    pub last_seen_after: Option<chrono::DateTime<chrono::Utc>>,
    /// Only services discovery last observed before this time (ISO 8601).
    pub last_seen_before: Option<chrono::DateTime<chrono::Utc>>,
}

impl ServiceFilterQuery {
    /// Everything the Services list narrows by except staleness, which needs each site's cutoff:
    /// access, the query's own fields, tags, search and the field filters.
    pub fn narrow(
        &self,
        site_ids: &[Uuid],
        organization_id: Uuid,
    ) -> ApiResult<StorableFilter<Service>> {
        let base_filter = StorableFilter::<Service>::new_from_site_ids(site_ids);
        let filter = self.apply_to_filter(base_filter, site_ids, organization_id);

        // SCD2 read path: live by default, or as-of the snapshot timestamp when set.
        // Hides close-and-clone's closed historical copies from the services list.
        let filter = filter
            .live_or_as_of(self.at)
            .last_seen_window(self.last_seen_after, self.last_seen_before);

        let filter = narrow_by_tags_and_search(
            filter,
            self.tag_ids.as_deref(),
            self.tag_sets.as_deref(),
            self.search.as_deref(),
        )?;

        // Ports reach services through the bindings junction.
        let filter = match &self.ports {
            Some(ports) if !ports.is_empty() => filter.bound_to_port(ports),
            _ => filter,
        };

        // Exclude services by category if specified
        let filter = match &self.exclude_categories {
            Some(categories) if !categories.is_empty() => {
                let excluded_ids: Vec<String> =
                    ServiceDefinitionRegistry::all_service_definitions()
                        .iter()
                        .filter(|def| categories.contains(&def.category()))
                        .map(|def| serde_json::to_string(def.id()).unwrap_or_default())
                        .collect();
                if !excluded_ids.is_empty() {
                    filter.service_definition_not_in(&excluded_ids)
                } else {
                    filter
                }
            }
            _ => filter,
        };

        // The column holds the JSON-encoded definition id, so encode the requested
        // ids the same way the category exclusion above does.
        let filter = match &self.service_definitions {
            Some(definitions) if !definitions.is_empty() => {
                let encoded: Vec<String> = definitions
                    .iter()
                    .map(|id| serde_json::to_string(id).unwrap_or_default())
                    .collect();
                filter.service_definition_in(&encoded)
            }
            _ => filter,
        };

        // "Not Containerized" is a choice about absence, so it can arrive without
        // any service ids or names beside it.
        let filter = filter.virtualization_parent(
            self.virtualization_service_ids.as_deref().unwrap_or(&[]),
            self.virtualization_service_names.as_deref().unwrap_or(&[]),
            self.include_uncontainerized.unwrap_or(false),
        );

        let filter = match &self.sources {
            Some(sources) if !sources.is_empty() => filter.source_type_in(sources),
            _ => filter,
        };

        let filter = match &self.match_confidences {
            Some(confidences) if !confidences.is_empty() => {
                let ids: Vec<&str> = confidences.iter().map(|c| c.id()).collect();
                filter.json_text_in("source", &["details", "confidence"], &ids)
            }
            _ => filter,
        };

        let filter = match &self.guest_states {
            Some(states) if !states.is_empty() => {
                let ids: Vec<&str> = states.iter().map(|s| s.id()).collect();
                filter.json_text_in_defaulting(
                    "virtualization_metadata",
                    &["details", "state"],
                    &ids,
                    GuestState::default().id(),
                )
            }
            _ => filter,
        };

        Ok(filter)
    }
}

impl FilterQueryExtractor for ServiceFilterQuery {
    fn apply_to_filter<T: Storable>(
        &self,
        filter: StorableFilter<T>,
        user_site_ids: &[Uuid],
        _user_organization_id: Uuid,
    ) -> StorableFilter<T> {
        // Apply IDs filter first if provided
        let filter = match &self.ids {
            Some(ids) if !ids.is_empty() => filter.entity_ids(ids),
            _ => filter,
        };
        // Apply host filter if provided
        let filter = match &self.host_ids {
            Some(ids) => filter.host_ids(ids),
            None => filter,
        };
        // Then apply site filter. Intersect with what the caller can see —
        // a requested site they have no access to must narrow the result to
        // nothing, never widen it.
        match &self.site_ids {
            Some(requested) => {
                let accessible: Vec<Uuid> = requested
                    .iter()
                    .copied()
                    .filter(|id| user_site_ids.contains(id))
                    .collect();
                filter.site_ids(&accessible)
            }
            None => filter.site_ids(user_site_ids),
        }
    }

    fn at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.at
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
    crate::crud_get_by_id_handler!(Service);
    crate::crud_delete_handler!(Service);
    crate::crud_bulk_delete_handler!(Service);
    crate::crud_export_csv_handler!(Service);
    crate::crud_get_field_values_handler!(Service);
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_all_services, create_service))
        .routes(routes!(
            generated::get_by_id,
            update_service,
            generated::delete
        ))
        .routes(routes!(generated::bulk_delete))
        .routes(routes!(generated::export_csv))
        .routes(routes!(generated::get_field_values))
}

/// List services
///
/// Returns all services the authenticated user has access to.
/// Supports pagination via `limit` and `offset` query parameters,
/// and ordering via `group_by`, `order_by`, and `order_direction`.
#[utoipa::path(
    get,
    operation_id = "list_services",
    path = "",
    tag = Service::ENTITY_NAME_PLURAL,
    params(ServiceFilterQuery),
    responses(
        (status = 200, description = "List of services", body = PaginatedApiResponse<Service>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_all_services(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Service, Read>>,
    crate::server::shared::extractors::Query(query): crate::server::shared::extractors::Query<
        ServiceFilterQuery,
    >,
) -> ApiResult<Json<PaginatedApiResponse<Service>>> {
    let scope = ListScope::of(&auth)?;
    Ok(Json(list_page::<Service>(&state, &scope, &query).await?))
}

/// Create service
///
/// Creates a service with optional bindings to ip_addresses or ports.
/// The `id`, `created_at`, `updated_at`, and `source` fields are generated server-side.
/// Bindings are specified without `service_id` or `site_id` - these are assigned automatically.
///
/// ### Binding Validation Rules
///
/// - **Cross-host validation**: All bindings must reference ports/interfaces that belong to the
///   service's host. Bindings referencing entities from other hosts will be rejected.
/// - **Deduplication**: Duplicate bindings in the same request are automatically deduplicated.
/// - **All-interfaces precedence**: If a port binding with `ip_address_id: null` (all ip_addresses)
///   is included, any specific-interface bindings for the same port are automatically removed.
/// - **Conflict detection**: Interface bindings conflict with port bindings on the same interface.
///   A port binding on all ip_addresses conflicts with any interface binding.
#[utoipa::path(
    post,
    path = "",
    tag = Service::ENTITY_NAME_PLURAL,
    request_body = CreateServiceRequest,
    responses(
        (status = 200, description = "Service created successfully", body = ApiResponse<Service>),
        (status = 400, description = "Validation error: host site mismatch, cross-host binding, or binding conflict", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
pub async fn create_service(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Service, Write>>,
    ApiJson(request): ApiJson<CreateServiceRequest>,
) -> ApiResult<Json<ApiResponse<Service>>> {
    // Validate user has access to the site
    validate_site_access(Some(request.site_id()), &auth.site_ids(), "create")?;

    validate_references(
        &state.services,
        EntityDiscriminants::Service,
        &serde_json::to_value(&request).map_err(|e| ApiError::internal_error(&e.to_string()))?,
        None,
        &[],
        &auth.entity,
        auth.require_organization_id()?,
    )
    .await?;

    // Custom validation: Check host site matches service site
    if let Some(host) = state
        .services
        .host_service
        .get_by_id(&request.host_id())
        .await?
        && host.base.site_id != request.site_id()
    {
        return Err(ApiError::entity_site_mismatch::<Host>());
    }

    if !request.tags.is_empty() {
        let organization_id = auth
            .organization_id()
            .ok_or_else(ApiError::organization_required)?;
        ensure_tagging_allowed(&state, &organization_id).await?;
    }

    // Convert request to Service entity
    let service = request.into_service(EntitySource::Manual);

    // Create the service
    let created = state
        .services
        .service_service
        .create(service, auth.into_entity())
        .await?;

    Ok(Json(ApiResponse::success(created)))
}

/// Update service
///
/// Updates an existing service. All binding validation rules from service creation apply here as well.
///
/// ## Binding Validation Rules
///
/// - **Cross-host validation**: All bindings must reference ports/interfaces that belong to the
///   service's host. Bindings referencing entities from other hosts will be rejected.
/// - **Deduplication**: Duplicate bindings are automatically deduplicated.
/// - **All-interfaces precedence**: If a port binding with `ip_address_id: null` (all ip_addresses)
///   is included, any specific-interface bindings for the same port are automatically removed.
/// - **Conflict detection**: Interface bindings conflict with port bindings on the same interface.
#[utoipa::path(
    put,
    path = "/{id}",
    tag = Service::ENTITY_NAME_PLURAL,
    params(("id" = Uuid, Path, description = "Service ID")),
    request_body = Service,
    responses(
        (status = 200, description = "Service updated", body = ApiResponse<Service>),
        (status = 400, description = "Validation error: host site mismatch, cross-host binding, or binding conflict", body = ApiErrorResponse),
        (status = 404, description = "Service not found", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
pub async fn update_service(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Service, Write>>,
    Path(id): Path<Uuid>,
    ApiJson(service): ApiJson<Service>,
) -> ApiResult<Json<ApiResponse<Service>>> {
    // Custom validation: Check host site matches service site
    if let Some(host) = state
        .services
        .host_service
        .get_by_id(&service.base.host_id)
        .await?
        && host.base.site_id != service.base.site_id
    {
        return Err(ApiError::entity_site_mismatch::<Host>());
    }

    // Delegate to generic handler (handles validation, auth checks, update)
    update_handler::<Service>(State(state), auth, Path(id), ApiJson(service)).await
}

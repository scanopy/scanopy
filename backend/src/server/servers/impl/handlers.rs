use async_trait::async_trait;
use strum::IntoEnumIterator;

use crate::server::{
    config::AppState,
    openapi::SERVER_VERSION,
    organizations::r#impl::base::Organization,
    servers::{
        handlers::{ServerFilterQuery, ServerOrderField, ServerSummary},
        r#impl::{base::Server, health::ServerHealth},
        service::ServerService,
    },
    shared::{
        handlers::{
            list::{Computed, ComputedValue, ListOrdering, ListRows, PaginatedList},
            ordering::TagGroupOrdering,
            query::narrow_by_tags_and_search,
            traits::{CrudHandlers, ListScope, base_list_filter},
        },
        services::traits::CrudService,
        storage::filter::StorableFilter,
        types::api::{ApiError, ApiResult},
    },
};

#[async_trait]
impl CrudHandlers for Server {
    type Service = ServerService;
    type FilterQuery = ServerFilterQuery;
    type OrderField = ServerOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.server_service
    }

    fn search_order() -> Option<Self::OrderField> {
        Some(Self::OrderField::Name)
    }

    /// Servers belong to the organization, not to a site.
    fn access_filter(scope: &ListScope) -> StorableFilter<Self> {
        StorableFilter::new_from_org_id(&scope.organization_id)
    }

    async fn list_filter(
        _state: &AppState,
        query: &ServerFilterQuery,
        scope: &ListScope,
    ) -> ApiResult<StorableFilter<Server>> {
        narrow_by_tags_and_search(
            base_list_filter::<Server>(scope, query),
            None,
            None,
            query.search.as_deref(),
        )
    }
}

impl ListRows for Server {
    type Item = ServerSummary;
    type Field = ServerOrderField;
    type Query = ServerFilterQuery;

    fn ordering(query: &ServerFilterQuery) -> ListOrdering<ServerOrderField> {
        ListOrdering {
            group_by: query.group_by,
            order_by: query.order_by,
            direction: query.order_direction,
            tag_group: TagGroupOrdering::default(),
        }
    }

    fn is_computed(field: &ServerOrderField) -> bool {
        matches!(
            field,
            ServerOrderField::Status | ServerOrderField::ServerVersion
        )
    }

    fn computed(field: &ServerOrderField, item: &ServerSummary) -> Option<Computed> {
        match field {
            // Most severe first: the order the statuses are declared in.
            ServerOrderField::Status => Some(Computed {
                value: ServerHealth::iter()
                    .position(|health| health == item.health)
                    .map(|rank| ComputedValue::Number(rank as f64)),
                group: Some(<&str>::from(item.health).to_string()),
            }),
            ServerOrderField::ServerVersion => {
                let version = item
                    .server
                    .base
                    .server_version
                    .as_deref()
                    .and_then(|v| semver::Version::parse(v).ok());
                Some(Computed {
                    value: version.as_ref().map(|v| {
                        ComputedValue::Number(
                            v.major as f64 * 1e12 + v.minor as f64 * 1e6 + v.patch as f64,
                        )
                    }),
                    group: item.server.base.server_version.clone(),
                })
            }
            _ => None,
        }
    }

    fn keep(query: &ServerFilterQuery, item: &ServerSummary) -> bool {
        query
            .statuses
            .as_ref()
            .is_none_or(|statuses| statuses.is_empty() || statuses.contains(&item.health))
    }
}

#[async_trait]
impl PaginatedList for Server {
    /// Each server with its status, worked out among all of the organization's servers: whether
    /// one is over the limit depends on the others.
    async fn items(
        state: &AppState,
        rows: Vec<Server>,
        _query: &ServerFilterQuery,
    ) -> ApiResult<Vec<ServerSummary>> {
        let Some(organization_id) = rows.first().map(|s| s.base.organization_id) else {
            return Ok(Vec::new());
        };
        let organization = state
            .services
            .organization_service
            .get_by_id(&organization_id)
            .await?
            .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;
        let servers = state.services.server_service.list(organization_id).await?;
        let limits = organization.license_instance_limits();
        let latest = semver::Version::parse(SERVER_VERSION).ok();
        let now = crate::server::shared::clock::now();
        Ok(rows
            .into_iter()
            .map(|server| ServerSummary {
                health: ServerHealth::of(&server, &servers, limits, latest.as_ref(), now),
                server,
            })
            .collect())
    }

    fn filters_in_memory(query: &ServerFilterQuery) -> bool {
        query.statuses.as_ref().is_some_and(|s| !s.is_empty())
    }
}

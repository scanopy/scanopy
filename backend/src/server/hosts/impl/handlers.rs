use std::collections::HashMap;

use crate::server::{
    config::AppState,
    hosts::{
        handlers::{HostFilterQuery, HostOrderField},
        r#impl::{api::HostResponse, base::Host},
        service::{HostService, TierMatches},
    },
    shared::{
        handlers::{
            list::{ListOrdering, ListRows, PaginatedList},
            ordering::TagGroupOrdering,
            traits::{CrudHandlers, ListScope},
            tree::TreePosition,
        },
        storage::filter::StorableFilter,
        types::api::ApiResult,
    },
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

#[async_trait]
impl CrudHandlers for Host {
    type Service = HostService;
    type FilterQuery = HostFilterQuery;
    type OrderField = crate::server::hosts::handlers::HostOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.host_service
    }

    fn search_order() -> Option<Self::OrderField> {
        Some(Self::OrderField::Name)
    }

    /// Everything the Hosts list narrows by, shared by the list and both exports so an export
    /// returns exactly the rows the list showed for the same query.
    async fn list_filter(
        state: &AppState,
        query: &HostFilterQuery,
        scope: &ListScope,
    ) -> ApiResult<StorableFilter<Host>> {
        // An as-of read shows no tiers (`place_in_tiers`), so none match.
        let tiers = match query.at {
            Some(_) => TierMatches::default(),
            None => {
                state
                    .services
                    .host_service
                    .tier_matches(
                        &scope.organization_id,
                        &scope.site_ids,
                        query.search.as_deref().unwrap_or_default(),
                        query.network_tier_tag_ids.as_deref().unwrap_or_default(),
                    )
                    .await?
            }
        };
        let filter = query.narrow(&scope.site_ids, scope.organization_id, &tiers)?;

        // Staleness is per-site, so resolve each accessible site's cutoff and
        // let the filter compare every row against its own.
        Ok(match query.stale {
            Some(stale) => {
                let cutoffs = state
                    .services
                    .site_service
                    .stale_cutoffs(&scope.site_ids)
                    .await?;
                filter.stale_by_site(&cutoffs, stale)
            }
            None => filter,
        })
    }

    /// Each host with its site's tier row, upstream and downstream hosts and root bridge, as the
    /// app shows them.
    async fn csv_roots(
        state: &AppState,
        items: &[Self],
        at: Option<DateTime<Utc>>,
    ) -> anyhow::Result<Vec<serde_json::Value>> {
        let tiers = match at {
            Some(_) => HashMap::new(),
            None => {
                state
                    .services
                    .host_service
                    .site_tiers(items.iter().map(|h| h.base.site_id))
                    .await?
            }
        };
        let mut downstream: HashMap<Uuid, Vec<serde_json::Value>> = HashMap::new();
        let mut linked: Vec<_> = tiers.iter().collect();
        linked.sort_by_key(|(id, _)| **id);
        for (id, tier) in linked {
            if let Some(upstream) = tier.parent_host_id {
                downstream
                    .entry(upstream)
                    .or_default()
                    .push(serde_json::json!({ "id": id }));
            }
        }
        // Only the tier keys: a `TopologyHost` wrapper would add a device type and title worked
        // out without the host's services and addresses.
        items
            .iter()
            .map(|host| {
                let mut root = serde_json::to_value(host)?;
                if let (Some(tier), Some(object)) = (tiers.get(&host.id), root.as_object_mut()) {
                    object.insert(
                        "network_tier_tag_id".into(),
                        serde_json::to_value(tier.tag_id)?,
                    );
                    object.insert(
                        "upstream_host_id".into(),
                        serde_json::to_value(tier.parent_host_id)?,
                    );
                    object.insert(
                        "root_bridge_host_id".into(),
                        serde_json::to_value(tier.root_bridge_host_id())?,
                    );
                    object.insert(
                        "downstream_hosts".into(),
                        downstream.remove(&host.id).into(),
                    );
                }
                Ok(root)
            })
            .collect()
    }
}

impl ListRows for Host {
    type Item = HostResponse;
    type Field = HostOrderField;
    type Query = HostFilterQuery;

    fn ordering(query: &HostFilterQuery) -> ListOrdering<HostOrderField> {
        ListOrdering {
            group_by: query.group_by,
            order_by: query.order_by,
            direction: query.order_direction,
            tag_group: TagGroupOrdering {
                group_by: query.group_by_tag_group,
                order_by: query.order_by_tag_group,
            },
        }
    }
}

#[async_trait]
impl PaginatedList for Host {
    /// Each host with its children, tags, tree placement and credential assignments.
    async fn items(
        state: &AppState,
        rows: Vec<Host>,
        query: &HostFilterQuery,
    ) -> ApiResult<Vec<HostResponse>> {
        let mut items = state
            .services
            .host_service
            .host_responses(rows, query.at, query.include_children.unwrap_or(true))
            .await?;

        let host_ids: Vec<Uuid> = items.iter().map(|h| h.id).collect();
        let cred_map = state
            .services
            .credential_service
            .get_credential_assignments_for_hosts(&host_ids)
            .await?;
        for host in &mut items {
            if let Some(assignments) = cred_map.get(&host.id) {
                host.credential_assignments = assignments.clone();
            }
        }
        Ok(items)
    }

    /// "Virtualized By" groups each host under the top of its virtualization chain, while sorting
    /// and filter options stay on the immediate service's name.
    fn groups_as_tree(field: &HostOrderField) -> bool {
        matches!(field, HostOrderField::VirtualizedBy)
    }

    async fn tree_positions(
        state: &AppState,
        ids: &[Uuid],
    ) -> ApiResult<HashMap<Uuid, TreePosition>> {
        Ok(state.services.host_service.tree_positions_of(ids).await?)
    }
}

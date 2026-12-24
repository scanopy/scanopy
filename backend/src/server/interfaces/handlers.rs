use crate::server::shared::types::api::ApiJson;
use axum::Json;
use axum::extract::{Path, State};
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::server::auth::middleware::permissions::{Authorized, Can, Read, Write};
use crate::server::config::AppState;
use crate::server::hosts::r#impl::base::Host;
use crate::server::interface_neighbors::r#impl::base::{
    InterfaceNeighbours, neighbors_by_interface,
};
use crate::server::interfaces::r#impl::base::Interface;
use crate::server::interfaces::service::InterfaceService;
use crate::server::shared::attribution::AttributeSource;
use crate::server::shared::handlers::query::HostChildQuery;
use crate::server::shared::handlers::traits::{CrudHandlers, create_handler, update_handler};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::api::{ApiError, ApiErrorResponse, ApiResponse, ApiResult};
use crate::server::topology::types::api::TopologyInterface;
use std::collections::HashMap;

#[async_trait::async_trait]
impl CrudHandlers for Interface {
    type Service = InterfaceService;
    type FilterQuery = HostChildQuery;
    type OrderField = crate::server::shared::handlers::ordering::NoOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.interface_service
    }

    /// Each interface with its resolved neighbors: the far ports and the devices at the far end.
    async fn csv_roots(
        state: &AppState,
        items: &[Self],
        at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> anyhow::Result<Vec<serde_json::Value>> {
        let item_ids: Vec<Uuid> = match at {
            Some(_) => Vec::new(),
            None => items.iter().map(|i| i.id).collect(),
        };
        let rows: Vec<_> = state
            .services
            .interface_neighbor_service
            .resolved_for_interfaces(&item_ids)
            .await?
            .into_values()
            .flatten()
            .collect();
        // The far ports' devices, for ports that aren't among `items`.
        let mut host_of: HashMap<Uuid, Uuid> =
            items.iter().map(|i| (i.id, i.base.host_id)).collect();
        let far: Vec<Uuid> = rows
            .iter()
            .filter_map(|r| r.neighbor.interface_id())
            .filter(|id| !host_of.contains_key(id))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        host_of.extend(
            state
                .services
                .interface_service
                .get_all(StorableFilter::<Interface>::new_from_entity_ids(&far).live())
                .await?
                .into_iter()
                .map(|i| (i.id, i.base.host_id)),
        );
        let mut neighbors = neighbors_by_interface(&rows, |id| host_of.get(&id).copied());
        items
            .iter()
            .map(|interface| {
                let mut row = TopologyInterface::from(interface.clone());
                (row.neighbor_interface_ids, row.neighbor_host_ids) =
                    neighbors.remove(&interface.id).unwrap_or_default();
                Ok(serde_json::to_value(row)?)
            })
            .collect()
    }
}

// Generated handlers
mod generated {
    use super::*;
    crate::crud_get_all_handler!(Interface);
    crate::crud_get_by_id_handler!(Interface);
    crate::crud_delete_handler!(Interface);
    crate::crud_bulk_delete_handler!(Interface);
    crate::crud_export_csv_handler!(Interface);
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(generated::get_all, create_interface))
        .routes(routes!(generated::export_csv))
        .routes(routes!(
            generated::get_by_id,
            update_interface,
            generated::delete
        ))
        .routes(routes!(generated::bulk_delete))
        .routes(routes!(get_interface_neighbours))
}

/// Validate that if entry's host is on the same site as the entry
async fn validate_interface_site_consistency(
    state: &AppState,
    interface: &Interface,
) -> Result<(), ApiError> {
    if let Some(host) = state
        .services
        .host_service
        .get_by_id(&interface.base.host_id)
        .await?
        && host.base.site_id != interface.base.site_id
    {
        return Err(ApiError::entity_site_mismatch::<Host>());
    }

    Ok(())
}

/// Create interface
///
/// Creates an SNMP ifTable entry for a host. These are typically created by
/// SNMP discovery, but can also be created manually.
#[utoipa::path(
    post,
    path = "",
    tag = Interface::ENTITY_NAME_PLURAL,
    request_body = Interface,
    responses(
        (status = 200, description = "If entry created successfully", body = ApiResponse<Interface>),
        (status = 400, description = "Site mismatch or duplicate if_index", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn create_interface(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Interface, Write>>,
    ApiJson(mut interface): ApiJson<Interface>,
) -> ApiResult<Json<ApiResponse<Interface>>> {
    // A person's row, so the port merge never takes it for a duplicate.
    interface.base.interface_source = AttributeSource::Manual;
    validate_interface_site_consistency(&state, &interface).await?;
    state
        .services
        .interface_service
        .validate_relationships(&interface)
        .await
        .map_err(|e| ApiError::bad_request(&e.to_string()))?;
    create_handler::<Interface>(State(state), auth, ApiJson(interface)).await
}

/// Update interface
#[utoipa::path(
    put,
    path = "/{id}",
    tag = Interface::ENTITY_NAME_PLURAL,
    params(("id" = Uuid, Path, description = "If entry ID")),
    request_body = Interface,
    responses(
        (status = 200, description = "If entry updated successfully", body = ApiResponse<Interface>),
        (status = 400, description = "Site mismatch or invalid request", body = ApiErrorResponse),
        (status = 404, description = "If entry not found", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn update_interface(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Interface, Write>>,
    path: Path<Uuid>,
    ApiJson(interface): ApiJson<Interface>,
) -> ApiResult<Json<ApiResponse<Interface>>> {
    validate_interface_site_consistency(&state, &interface).await?;
    state
        .services
        .interface_service
        .validate_relationships(&interface)
        .await
        .map_err(|e| ApiError::bad_request(&e.to_string()))?;
    update_handler::<Interface>(State(state), auth, path, ApiJson(interface)).await
}

/// Get interface neighbours
///
/// Returns the adjacencies resolved for the interface and the raw LLDP/CDP evidence behind them,
/// including records that resolved to nothing.
#[utoipa::path(
    get,
    path = "/{id}/neighbours",
    tag = Interface::ENTITY_NAME_PLURAL,
    params(("id" = Uuid, Path, description = "If entry ID")),
    responses(
        (status = 200, description = "Resolved neighbours and raw evidence", body = ApiResponse<InterfaceNeighbours>),
        (status = 403, description = "Access denied", body = ApiErrorResponse),
        (status = 404, description = "If entry not found", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_interface_neighbours(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Interface, Read>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<InterfaceNeighbours>>> {
    let interface = state
        .services
        .interface_service
        .get_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Interface>(id))?;
    if !auth.site_ids().contains(&interface.base.site_id) {
        return Err(ApiError::forbidden("You don't have access to this site"));
    }

    let neighbour_service = &state.services.interface_neighbor_service;
    let neighbours = neighbour_service.resolved_for_interface(&id).await?;
    let candidates = neighbour_service.candidates_for_interface(&id).await?;

    let mut response = InterfaceNeighbours {
        neighbours,
        candidates,
        ..Default::default()
    };
    response.compute_neighbour_protocols();
    state
        .services
        .host_service
        .compute_far_end_neighbours(&interface, &mut response)
        .await?;
    if response
        .neighbours
        .iter()
        .any(|row| row.source == AttributeSource::Manual)
    {
        state
            .services
            .host_service
            .compute_manual_neighbour_warnings(&interface, &mut response)
            .await?;
    }
    Ok(Json(ApiResponse::success(response)))
}

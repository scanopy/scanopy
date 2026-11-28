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
    InterfaceNeighborRow, InterfaceNeighbours, Neighbor,
};
use crate::server::interfaces::r#impl::base::{IfOperStatus, Interface};
use crate::server::interfaces::service::InterfaceService;
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::shared::attribution::AttributeSource;
use crate::server::shared::handlers::query::HostChildQuery;
use crate::server::shared::handlers::traits::{CrudHandlers, create_handler, update_handler};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::api::{ApiError, ApiErrorResponse, ApiResponse, ApiResult};
use std::collections::HashMap;

impl CrudHandlers for Interface {
    type Service = InterfaceService;
    type FilterQuery = HostChildQuery;
    type OrderField = crate::server::shared::handlers::ordering::NoOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.interface_service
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
    ApiJson(interface): ApiJson<Interface>,
) -> ApiResult<Json<ApiResponse<Interface>>> {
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
        manual_neighbour_warnings: Vec::new(),
        neighbour_protocols: Vec::new(),
    };
    response.compute_neighbour_protocols();
    if response
        .neighbours
        .iter()
        .any(|row| row.source == AttributeSource::Manual)
    {
        compute_manual_warnings(&state, &interface, &mut response).await?;
    }
    Ok(Json(ApiResponse::success(response)))
}

/// The MACs each far end of `interface`'s adjacencies carries, then the warnings for its
/// person-set rows.
async fn compute_manual_warnings(
    state: &AppState,
    interface: &Interface,
    response: &mut InterfaceNeighbours,
) -> Result<(), ApiError> {
    let far_interface_ids: Vec<Uuid> = response
        .neighbours
        .iter()
        .filter_map(|row| row.neighbor.interface_id())
        .collect();
    let far_interfaces = if far_interface_ids.is_empty() {
        Vec::new()
    } else {
        state
            .services
            .interface_service
            .get_all(StorableFilter::<Interface>::new().entity_ids(&far_interface_ids))
            .await?
    };
    let host_of_interface: HashMap<Uuid, Uuid> = far_interfaces
        .iter()
        .map(|i| (i.id, i.base.host_id))
        .collect();
    let far_host = |row: &InterfaceNeighborRow| match row.neighbor {
        Neighbor::Host(host_id) => Some(host_id),
        Neighbor::Interface(id) => host_of_interface.get(&id).copied(),
    };
    let far_host_ids: Vec<Uuid> = response.neighbours.iter().filter_map(far_host).collect();

    // Every MAC each far host carries, on its interfaces and its addresses.
    let mut macs_of_host: HashMap<Uuid, Vec<String>> = HashMap::new();
    let mut mac_of_interface: HashMap<Uuid, String> = HashMap::new();
    for far in state
        .services
        .interface_service
        .get_all(StorableFilter::<Interface>::new_from_host_ids(&far_host_ids).live())
        .await?
    {
        if let Some(mac) = &far.base.mac_address {
            let mac = mac.value().0.to_string();
            macs_of_host
                .entry(far.base.host_id)
                .or_default()
                .push(mac.clone());
            mac_of_interface.insert(far.id, mac);
        }
    }
    for ip in state
        .services
        .ip_address_service
        .get_all(StorableFilter::<IPAddress>::new_from_host_ids(&far_host_ids).live())
        .await?
    {
        if let Some(mac) = &ip.base.mac_address {
            macs_of_host
                .entry(ip.base.host_id)
                .or_default()
                .push(mac.value().0.to_string());
        }
    }

    response.compute_manual_warnings(
        interface.base.oper_status == Some(IfOperStatus::Down),
        interface.base.fdb_macs(),
        |row| match row.neighbor {
            Neighbor::Interface(id) => mac_of_interface.get(&id).cloned().into_iter().collect(),
            Neighbor::Host(host_id) => macs_of_host.get(&host_id).cloned().unwrap_or_default(),
        },
        far_host,
    );
    Ok(())
}

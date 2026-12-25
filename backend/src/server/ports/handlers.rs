use crate::server::shared::types::api::ApiJson;
use axum::Json;
use axum::extract::{Path, State};
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::server::auth::middleware::permissions::{Authorized, Can, Write};
use crate::server::config::AppState;
use crate::server::ports::{r#impl::base::Port, service::PortService};
use crate::server::shared::handlers::query::HostChildQuery;
use crate::server::shared::handlers::traits::{CrudHandlers, create_handler, update_handler};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::api::{ApiError, ApiErrorResponse, ApiResponse, ApiResult};

impl CrudHandlers for Port {
    type Service = PortService;
    type FilterQuery = HostChildQuery;
    type OrderField = crate::server::shared::handlers::ordering::NoOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.port_service
    }
}

mod generated {
    use super::*;
    crate::crud_get_all_handler!(Port);
    crate::crud_get_by_id_handler!(Port);
    crate::crud_delete_handler!(Port);
    crate::crud_bulk_delete_handler!(Port);
    crate::crud_export_csv_handler!(Port);
}

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(generated::get_all, create_port))
        .routes(routes!(
            generated::get_by_id,
            update_port,
            generated::delete
        ))
        .routes(routes!(generated::bulk_delete))
        .routes(routes!(generated::export_csv))
}

/// Create port
#[utoipa::path(
    post,
    path = "",
    tag = Port::ENTITY_NAME_PLURAL,
    request_body = Port,
    responses(
        (status = 200, description = "Port created successfully", body = ApiResponse<Port>),
        (status = 400, description = "Site mismatch or duplicate port", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn create_port(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Port, Write>>,
    ApiJson(port): ApiJson<Port>,
) -> ApiResult<Json<ApiResponse<Port>>> {
    create_handler::<Port>(State(state), auth, ApiJson(port)).await
}

/// Update port
#[utoipa::path(
    put,
    path = "/{id}",
    tag = Port::ENTITY_NAME_PLURAL,
    params(("id" = Uuid, Path, description = "Port ID")),
    request_body = Port,
    responses(
        (status = 200, description = "Port updated successfully", body = ApiResponse<Port>),
        (status = 400, description = "Site mismatch or invalid request", body = ApiErrorResponse),
        (status = 404, description = "Port not found", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn update_port(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Port, Write>>,
    path: Path<Uuid>,
    ApiJson(port): ApiJson<Port>,
) -> ApiResult<Json<ApiResponse<Port>>> {
    update_handler::<Port>(State(state), auth, path, ApiJson(port)).await
}

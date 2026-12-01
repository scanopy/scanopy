use std::sync::Arc;

use axum::{extract::State, response::Json};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::types::SetupListEntry;
use crate::server::openapi::tags as api_tags;
use crate::server::{
    auth::middleware::permissions::{Authorized, InOrganization},
    config::AppState,
    shared::{
        services::traits::CrudService,
        types::api::{ApiError, ApiResponse, ApiResult},
    },
};

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new().routes(routes!(get_setup_items))
}

/// Get the Setup list
///
/// The organization's Setup steps that apply to the caller, each with its state. A step the
/// organization's rows show done is recorded as done on the way.
#[utoipa::path(
    get,
    path = "",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Setup steps", body = ApiResponse<Vec<SetupListEntry>>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_setup_items(
    State(state): State<Arc<AppState>>,
    auth: Authorized<InOrganization>,
) -> ApiResult<Json<ApiResponse<Vec<SetupListEntry>>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(|| ApiError::forbidden("Organization context required"))?;
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Organization not found".to_string()))?;
    let entries = state
        .services
        .setup_service
        .for_user(&organization, &auth.entity)
        .await
        .map_err(|e| ApiError::internal_error(&e.to_string()))?;
    Ok(Json(ApiResponse::success(entries)))
}

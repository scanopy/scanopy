use std::{convert::Infallible, sync::Arc};

use axum::{
    extract::{FromRequestParts, State},
    http::request::Parts,
    response::{IntoResponse, Json},
};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    export::issues_csv,
    service::{IssueList, IssueRequest},
    types::{IssueEntry, IssueFilterQuery, IssueSummary},
};
use crate::server::openapi::tags as api_tags;
use crate::server::{
    auth::middleware::permissions::{Authorized, InOrganization},
    config::{AppState, get_deployment_type},
    github::latest_release,
    organizations::r#impl::base::Organization,
    shared::{
        extractors::{Query, RequestOrigin},
        handlers::{
            cache::AppCache,
            csv::csv_response,
            list::{computed_page, computed_rows},
        },
        services::{entity_fields::ServiceSource, traits::CrudService},
        types::api::{ApiError, ApiResponse, ApiResult, PaginatedApiResponse},
    },
};

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_issues))
        .routes(routes!(get_issue_summary))
        .routes(routes!(export_issues_csv))
}

/// List Issues
///
/// One page of the Issues the caller sees, sorted, grouped and filtered as asked.
#[utoipa::path(
    get,
    path = "",
    tags = [api_tags::INTERNAL],
    params(IssueFilterQuery),
    responses(
        (status = 200, description = "Issues", body = PaginatedApiResponse<IssueEntry>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_issues(
    State(state): State<Arc<AppState>>,
    auth: Authorized<InOrganization>,
    request: IssueRequest,
    Query(query): Query<IssueFilterQuery>,
) -> ApiResult<Json<PaginatedApiResponse<IssueEntry>>> {
    let (_, issues) = issues_for(&state, &auth, request).await?;
    Ok(Json(computed_page::<IssueList>(
        issues,
        &query,
        query.pagination(),
    )))
}

/// Get Issue summary
///
/// The Issues the caller sees, counted by priority, with the most urgent priority open, the
/// sites they are on and the entities each one names.
#[utoipa::path(
    get,
    path = "/summary",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Issue summary", body = ApiResponse<IssueSummary>),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_issue_summary(
    State(state): State<Arc<AppState>>,
    auth: Authorized<InOrganization>,
    request: IssueRequest,
) -> ApiResult<Json<ApiResponse<IssueSummary>>> {
    let (_, issues) = issues_for(&state, &auth, request).await?;
    Ok(Json(ApiResponse::success(IssueSummary::of(&issues))))
}

/// Export Issues to CSV
///
/// Every Issue the caller sees that matches the filters, in the list's order, ignoring `limit`
/// and `offset`.
#[utoipa::path(
    get,
    path = "/export/csv",
    tags = [api_tags::INTERNAL],
    params(IssueFilterQuery),
    responses(
        (status = 200, description = "CSV file containing Issues", content_type = "text/csv", body = String),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn export_issues_csv(
    State(state): State<Arc<AppState>>,
    auth: Authorized<InOrganization>,
    request: IssueRequest,
    Query(query): Query<IssueFilterQuery>,
) -> ApiResult<impl IntoResponse> {
    let (organization, issues) = issues_for(&state, &auth, request).await?;
    let issues = computed_rows::<IssueList>(issues, &query);
    let source = ServiceSource {
        services: &state.services,
        reader: &auth.entity,
        organization_id: organization.id,
    };
    let csv_data = issues_csv(
        &source,
        &issues,
        &organization.base.notifications.issues_open,
    )
    .await
    .map_err(|e| ApiError::internal_error(&format!("Failed to build CSV: {e}")))?;
    Ok(csv_response("issues", csv_data))
}

/// The caller's org and every Issue on it they may read. Already cut to what the caller may read,
/// so a `site_ids` filter only narrows it: a site the caller can't read matches nothing.
async fn issues_for(
    state: &AppState,
    auth: &Authorized<InOrganization>,
    request: IssueRequest,
) -> ApiResult<(Organization, Vec<IssueEntry>)> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(|| ApiError::forbidden("Organization context required"))?;
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Organization not found".to_string()))?;
    let issues = state
        .services
        .issue_service
        .for_user(&organization, &auth.entity, &request)
        .await
        .map_err(|e| ApiError::internal_error(&e.to_string()))?;
    Ok((organization, issues))
}

/// The request's origin and the release check's answer, which the Server and Account Issues read.
/// The release check's answer lives in the router's cache, so a router without one (a test's)
/// reads no upgrade.
impl FromRequestParts<Arc<AppState>> for IssueRequest {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let RequestOrigin(origin) = RequestOrigin::from_headers(&parts.headers);
        let cache = parts.extensions.get::<Arc<AppCache>>().cloned();
        let available_upgrade = match cache {
            Some(cache) if get_deployment_type(&state.config).is_self_hosted() => {
                latest_release::available_upgrade(&cache).await
            }
            _ => None,
        };
        Ok(Self {
            origin,
            available_upgrade,
        })
    }
}

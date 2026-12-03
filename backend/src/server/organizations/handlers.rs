use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::permissions::{
    And, Authorized, Can, Delete, IsUser, Read, SetupList, Write,
};
use crate::server::config::AppState;
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::demo_seed::seed_demo_data;
use crate::server::organizations::demo_status::DemoPopulateStatus;
use crate::server::organizations::r#impl::api::OrganizationResponse;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::setup::service::SetupService;
use crate::server::setup::types::{SetupAnswers, SetupItemDiscriminants, SetupOperation};
use crate::server::shared::events::types::{DeletionReason, UpdateReason};
use crate::server::shared::handlers::traits::CrudHandlers;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::{Entity, Storage};
use crate::server::shared::types::api::ApiJson;
use crate::server::shared::types::api::ApiResponse;
use crate::server::shared::types::api::ApiResult;
use crate::server::shared::types::api::{ApiError, ApiErrorResponse, EmptyApiResponse};
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::shared::validation::validate_entity;
use crate::server::sites::r#impl::Site;
use crate::server::users::r#impl::base::User;
use crate::server::users::r#impl::permissions::UserOrgPermissions;
use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use std::sync::Arc;
use tower_sessions::Session;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub const DEMO_USER_ID: Uuid = Uuid::from_u128(0x550e8400_e29b_41d4_a716_446655440050);

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_organization))
        .routes(routes!(update_org_name))
        .routes(routes!(update_profile))
        .routes(routes!(submit_referral_source))
        .routes(routes!(record_setup_item))
        .routes(routes!(reset))
        .routes(routes!(delete_organization))
        .routes(routes!(populate_demo_data))
        .routes(routes!(populate_demo_status))
}

/// Get current organization
///
/// The organization of the signed-in user.
#[utoipa::path(
    get,
    operation_id = "get_current_organization",
    path = "/current",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    responses(
        (status = 200, description = "Organization details", body = ApiResponse<OrganizationResponse>),
        (status = 404, description = "Organization not found", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn get_organization(
    State(state): State<Arc<AppState>>,
    auth: Authorized<And<IsUser, Can<Organization, Read>>>,
) -> ApiResult<Json<ApiResponse<OrganizationResponse>>> {
    let organization_id = auth.require_organization_id()?;
    let service = Organization::get_service(&state);
    let entity = service
        .get_by_id(&organization_id)
        .await
        .map_err(|e| ApiError::internal_error(&e.to_string()))?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;

    Ok(Json(ApiResponse::success(
        organization_response(&state, entity).await?,
    )))
}

/// Update organization name
#[utoipa::path(
    put,
    operation_id = "update_organization",
    path = "/{id}",
    tag = Organization::ENTITY_NAME_PLURAL,
    params(("id" = Uuid, Path, description = "Organization ID")),
    request_body = String,
    responses(
        (status = 200, description = "Organization updated", body = ApiResponse<OrganizationResponse>),
        (status = 403, description = "Only owners can update organization", body = ApiErrorResponse),
        (status = 404, description = "Organization not found", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
pub async fn update_org_name(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Organization, Write>>,
    Path(id): Path<Uuid>,
    ApiJson(name): ApiJson<String>,
) -> ApiResult<Json<ApiResponse<OrganizationResponse>>> {
    // Organization's scoping fields are both None, so the generic update_handler
    // below cannot enforce tenant ownership — check it explicitly here, matching
    // the sibling reset/delete/populate-demo handlers.
    let user_org_id = auth.require_organization_id()?;
    if id != user_org_id {
        return Err(ApiError::permission_denied());
    }

    // Only the name changes, on a fresh read under the org lock, so a billing or notification
    // write landing meanwhile isn't reverted.
    let mut locked = state
        .services
        .organization_service
        .lock_for_update(id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(id))?;
    locked.org.base.name = name;
    validate_entity(
        || CrudHandlers::validate(&locked.org),
        Organization::entity_name(),
    )?;
    let updated = locked
        .save(auth.into_entity(), UpdateReason::EntityRequested)
        .await?;

    Ok(Json(ApiResponse::success(
        organization_response(&state, updated).await?,
    )))
}

/// `organization` with what the server derives about it.
async fn organization_response(
    state: &AppState,
    organization: Organization,
) -> Result<OrganizationResponse, ApiError> {
    let daemon_connected = state
        .services
        .daemon_service
        .org_has_connected_daemon(organization.id)
        .await?;
    let plan_recommendation =
        crate::server::billing::recommendation::PlanRecommendations::for_intents(
            organization.base.intents.as_deref(),
        );
    Ok(OrganizationResponse {
        organization,
        daemon_connected,
        plan_recommendation,
    })
}

/// Request to update user profile (deferred marketing fields)
#[derive(Debug, Deserialize, ToSchema)]
pub struct ProfileUpdateRequest {
    /// The user's job title, collected during onboarding.
    pub job_title: Option<String>,
    /// Company size bracket, collected during onboarding.
    pub company_size: Option<String>,
}

/// Update user profile with deferred marketing fields
#[utoipa::path(
    post,
    path = "/profile",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = ProfileUpdateRequest,
    responses(
        (status = 200, description = "Profile updated", body = EmptyApiResponse),
    )
)]
async fn update_profile(
    auth: Authorized<IsUser>,
    State(state): State<Arc<AppState>>,
    ApiJson(request): ApiJson<ProfileUpdateRequest>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let org_id = auth.organization_id().unwrap();
    let authentication: AuthenticatedEntity = auth.into();

    state
        .services
        .organization_service
        .record_setup(
            org_id,
            SetupOperation::Completed {
                item_type: SetupItemDiscriminants::AnswerProfile,
                subject_id: None,
                answers: Some(SetupAnswers::Profile {
                    job_title: request.job_title,
                    company_size: request.company_size,
                }),
            },
            authentication,
        )
        .await?;

    Ok(Json(ApiResponse::success(())))
}

/// How a user first heard about Scanopy, as offered by the onboarding prompt.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferralSource {
    SearchEngine,
    AiAssistant,
    Youtube,
    Tiktok,
    BlogArticle,
    Reddit,
    HackerNews,
    SocialMedia,
    WordOfMouth,
    ProxmoxCommunityScripts,
    SelfHosted,
    Other,
    PreferNotToSay,
}

/// Request to submit referral source
#[derive(Debug, Deserialize, ToSchema)]
pub struct ReferralSourceRequest {
    /// How the user heard about Scanopy.
    pub referral_source: ReferralSource,
    /// Free-text detail, sent when `referral_source` is `other`.
    pub referral_source_other: Option<String>,
}

/// Submit referral source (how did you hear about us)
#[utoipa::path(
    post,
    path = "/referral-source",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = ReferralSourceRequest,
    responses(
        (status = 200, description = "Referral source recorded", body = EmptyApiResponse),
    )
)]
async fn submit_referral_source(
    auth: Authorized<IsUser>,
    State(state): State<Arc<AppState>>,
    ApiJson(request): ApiJson<ReferralSourceRequest>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let org_id = auth.organization_id().unwrap();
    let authentication: AuthenticatedEntity = auth.into();

    state
        .services
        .organization_service
        .record_setup(
            org_id,
            SetupOperation::Completed {
                item_type: SetupItemDiscriminants::AnswerReferralSource,
                subject_id: None,
                answers: Some(SetupAnswers::ReferralSource {
                    referral_source: request.referral_source,
                    referral_source_other: request.referral_source_other,
                }),
            },
            authentication,
        )
        .await?;

    Ok(Json(ApiResponse::success(())))
}

/// The Setup item a client finished.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RecordSetupRequest {
    /// The item, which must be one the app records itself: the dependency tutorial, or a
    /// dismissable step dismissed.
    pub item: SetupItemDiscriminants,
}

/// Record Setup item
///
/// Marks done a Setup item that is finished in the app with no other request to record it on: the
/// dependency tutorial, or a dismissable step dismissed. The step then reads as done for the
/// whole organization, so the caller needs Setup write (a Viewer has none) and can record only a
/// step on their own Setup list, which holds the steps whose resources they can write. Recording
/// an item already done changes nothing.
#[utoipa::path(
    post,
    path = "/setup",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    request_body = RecordSetupRequest,
    responses(
        (status = 200, description = "Setup item recorded", body = EmptyApiResponse),
        (status = 400, description = "The item is not recorded by the app", body = ApiErrorResponse),
        (status = 403, description = "The caller lacks Setup write, or the step is not on their Setup list", body = ApiErrorResponse),
    )
)]
pub(crate) async fn record_setup_item(
    auth: Authorized<And<IsUser, Can<SetupList, Write>>>,
    State(state): State<Arc<AppState>>,
    ApiJson(request): ApiJson<RecordSetupRequest>,
) -> ApiResult<Json<ApiResponse<()>>> {
    if !request.item.recorded_by_client() {
        return Err(ApiError::bad_request(
            "This Setup item is recorded by the server, not the app",
        ));
    }
    let org_id = auth.organization_id().unwrap();
    let org = state
        .services
        .organization_service
        .get_by_id(&org_id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(org_id))?;
    if org.has_setup(request.item) {
        return Ok(Json(ApiResponse::success(())));
    }
    // The caller's own list carries each step's gate (a plan feature, a write permission), so a
    // step the caller isn't shown is one they can't dismiss.
    let ctx = state
        .services
        .setup_service
        .gather(&org, Some(&auth.entity))
        .await
        .map_err(|e| ApiError::internal_error(&e.to_string()))?;
    if !SetupService::list(&ctx)
        .iter()
        .any(|entry| SetupItemDiscriminants::from(&entry.item) == request.item)
    {
        return Err(ApiError::permission_denied());
    }
    let authentication: AuthenticatedEntity = auth.into();

    state
        .services
        .organization_service
        .record_setup(
            org_id,
            SetupOperation::Completed {
                item_type: request.item,
                subject_id: None,
                answers: None,
            },
            authentication,
        )
        .await?;

    Ok(Json(ApiResponse::success(())))
}

/// Reset organization data
///
/// Deletes every entity except the organization and its owner.
#[utoipa::path(
    post,
    path = "/{id}/reset",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Organization ID")),
    responses(
        (status = 200, description = "Organization reset", body = EmptyApiResponse),
        (status = 403, description = "Cannot reset another organization", body = ApiErrorResponse),
        (status = 404, description = "Organization not found", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
pub async fn reset(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Organization, Delete>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<()>>> {
    let user_org_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    // Verify organization exists
    let org = state
        .services
        .organization_service
        .get_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(id))?;

    if org.id != user_org_id {
        return Err(ApiError::permission_denied());
    }

    reset_organization(&state, org.id, auth.into_entity()).await?;

    Ok(Json(ApiResponse::success(())))
}

/// Delete organization
///
/// Deletes the organization with all its data and users.
#[utoipa::path(
    delete,
    path = "/{id}",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Organization ID")),
    responses(
        (status = 200, description = "Organization deleted", body = EmptyApiResponse),
        (status = 403, description = "Cannot delete another organization", body = ApiErrorResponse),
        (status = 404, description = "Organization not found", body = ApiErrorResponse),
    ),
     security(("session" = []))
)]
pub async fn delete_organization(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Organization, Delete>>,
    Path(id): Path<Uuid>,
    session: Session,
) -> ApiResult<Json<ApiResponse<()>>> {
    let user_org_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    // Verify organization exists
    let org = state
        .services
        .organization_service
        .get_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(id))?;

    if org.id != user_org_id {
        return Err(ApiError::permission_denied());
    }

    let has_active_paid_sub = if let Some(billing) = &state.services.billing_service {
        billing.has_active_paid_subscription(org.id).await?
    } else {
        false
    };
    if has_active_paid_sub {
        return Err(ApiError::coded(
            axum::http::StatusCode::CONFLICT,
            ErrorCode::OrganizationHasActiveSubscription,
        ));
    }

    let entity: AuthenticatedEntity = auth.into_entity();

    // Best-effort Stripe teardown. Stripe auto-cancels active subscriptions
    // on customer-delete; failures here don't block deletion — the webhook
    // handlers no-op on missing org if Stripe still fires events afterwards.
    if let (Some(customer_id), Some(billing)) = (
        org.base.stripe_customer_id.as_deref(),
        state.services.billing_service.as_ref(),
    ) && let Err(e) = billing.delete_stripe_customer(customer_id).await
    {
        tracing::error!(
            organization_id = %org.id,
            stripe_customer_id = %customer_id,
            error = %e,
            "Failed to delete Stripe customer during org deletion — proceeding"
        );
    }

    // 1. Delete all child entities (reuse reset logic)
    reset_organization_data(&state, &org.id, entity.clone()).await?;

    // 2. Delete ALL users (including owner)
    let user_filter = StorableFilter::<User>::new_from_org_id(&org.id);
    let all_user_ids: Vec<Uuid> = state
        .services
        .user_service
        .get_all(user_filter)
        .await?
        .iter()
        .map(|u| u.id)
        .collect();

    // Org-deleted confirmation email is dispatched by the email subscriber
    // reacting to `EntityOperation::Deleted` for `Entity::Organization`. The
    // event's `authentication` field carries the initiating user's email.

    if !all_user_ids.is_empty() {
        state
            .services
            .user_service
            .storage()
            .delete_many(&all_user_ids)
            .await?;
    }

    // 3. Delete the organization itself via the CRUD service so the
    //    `EntityOperation::Deleted` event fires; the email subscriber for
    //    `Entity::Organization { Deleted }` dispatches the confirmation
    //    email to the initiating user (carried on `event.authentication`).
    state
        .services
        .organization_service
        .delete(&org.id, entity, DeletionReason::EntityRequested)
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to delete organization: {}", e)))?;

    // 4. Invalidate caller's session
    session
        .delete()
        .await
        .map_err(|e| ApiError::internal_error(&format!("Failed to delete session: {}", e)))?;

    Ok(Json(ApiResponse::success(())))
}

/// Populate demo data
///
/// Only available for demo organizations.
///
/// Runs the population off the request thread (a `tokio::spawn`) and returns
/// `202` immediately — the work is a few hundred sequential DB round-trips and
/// would otherwise exceed the reverse-proxy request timeout against a remote
/// database. Poll `GET /{id}/populate-demo/status` for completion/failure.
#[utoipa::path(
    post,
    path = "/{id}/populate-demo",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Organization ID")),
    responses(
        (status = 202, description = "Demo data population started", body = ApiResponse<DemoPopulateStatus>),
        (status = 403, description = "Only available for demo organizations", body = ApiErrorResponse),
        (status = 404, description = "Organization not found", body = ApiErrorResponse),
        (status = 409, description = "Population already in progress", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
pub async fn populate_demo_data(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Organization, Write>>,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<ApiResponse<DemoPopulateStatus>>)> {
    let user_org_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;
    let user_id = auth.user_id().ok_or_else(ApiError::user_required)?;

    let org = state
        .services
        .organization_service
        .get_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(id))?;

    if org.id != user_org_id {
        return Err(ApiError::permission_denied());
    }

    // Only available for demo organizations
    let plan = org.base.plan;
    if !plan.is_demo() {
        return Err(ApiError::forbidden(
            "Populate demo data is only available for demo organizations",
        ));
    }

    let entity: AuthenticatedEntity = auth.into_entity();

    // Single-flight per org: a retry while a run is in flight must not stack a
    // second population (it would race the reset). `try_begin_demo` sets the
    // `Running` status we hand back in the 202 body.
    let Some(started) = state.services.organization_service.try_begin_demo(id).await else {
        return Err(ApiError::conflict(
            "Demo data population is already in progress for this organization",
        ));
    };

    let task_state = state.clone();
    tokio::spawn(async move {
        let org_service = task_state.services.organization_service.clone();
        let terminal = match run_populate_demo(task_state.clone(), id, user_id, entity, org).await {
            Ok(()) => DemoPopulateStatus::Complete {
                finished_at: crate::server::shared::clock::now(),
            },
            Err(e) => {
                tracing::error!(
                    organization_id = %id,
                    error = %e,
                    "Demo data population failed",
                );
                DemoPopulateStatus::Failed {
                    error: e.to_string(),
                    finished_at: crate::server::shared::clock::now(),
                }
            }
        };
        org_service.set_demo_status(id, terminal).await;
    });

    Ok((StatusCode::ACCEPTED, Json(ApiResponse::success(started))))
}

/// Get demo data population status
#[utoipa::path(
    get,
    path = "/{id}/populate-demo/status",
    tags = [Organization::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "Organization ID")),
    responses(
        (status = 200, description = "Demo populate status", body = ApiResponse<DemoPopulateStatus>),
        (status = 404, description = "No demo-populate task for this organization", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn populate_demo_status(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Organization, Write>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ApiResponse<DemoPopulateStatus>>> {
    let user_org_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;
    if id != user_org_id {
        return Err(ApiError::permission_denied());
    }
    let status = state
        .services
        .organization_service
        .get_demo_status(&id)
        .await
        .ok_or_else(|| {
            ApiError::not_found("No demo-populate task for this organization".to_string())
        })?;
    Ok(Json(ApiResponse::success(status)))
}

/// The population work itself — runs in the spawned task, off the request
/// thread. Returns `Ok(())` on success; the caller records the terminal status.
async fn run_populate_demo(
    state: Arc<AppState>,
    id: Uuid,
    user_id: Uuid,
    entity: AuthenticatedEntity,
    org: Organization,
) -> ApiResult<()> {
    // First, reset all existing data
    reset_organization_data(&state, &id, entity.clone()).await?;

    state
        .services
        .organization_service
        .modify(
            id,
            entity.clone(),
            UpdateReason::OrganizationDemoPopulated,
            // The demo shows a set-up network, so its first steps are done. The rest are done as
            // far as the demo's rows show.
            |org| {
                org.base.setup = vec![
                    SetupItemDiscriminants::InstallDaemon,
                    SetupItemDiscriminants::RunFirstScan,
                    SetupItemDiscriminants::OpenTopology,
                ];
            },
        )
        .await?;

    seed_demo_data(&state.services, id, user_id, org.base.use_case, entity).await
}

/// Delete the org's data, then publish `OrganizationReset`: `OrgSetupService` gives it back the
/// setup data it started with.
pub(crate) async fn reset_organization(
    state: &Arc<AppState>,
    organization_id: Uuid,
    authentication: AuthenticatedEntity,
) -> Result<(), ApiError> {
    // Read before the delete: an org that hasn't picked a plan gets its site back only if it had one.
    let had_sites = !state
        .services
        .site_service
        .get_all(StorableFilter::<Site>::new_from_org_id(&organization_id))
        .await?
        .is_empty();

    reset_organization_data(state, &organization_id, authentication.clone()).await?;

    state
        .services
        .organization_service
        .modify(
            organization_id,
            authentication,
            UpdateReason::OrganizationReset { had_sites },
            |_| {},
        )
        .await?;
    Ok(())
}

/// Internal function to reset organization data (reused by populate_demo_data).
///
/// Uses direct storage-level bulk deletes instead of service-level `delete_all_for_org`
/// to avoid O(N) per-entity tag removal and event publishing. This is safe because:
/// - We're deleting the entire org's data, not selective entities
/// - Tags are deleted first, and `tag_id REFERENCES tags(id) ON DELETE CASCADE`
///   automatically cleans up all entity_tags — no per-entity removal needed
/// - Event publishing during a full demo reset is unnecessary
async fn reset_organization_data(
    state: &Arc<AppState>,
    organization_id: &Uuid,
    _auth: AuthenticatedEntity,
) -> Result<(), ApiError> {
    use crate::server::credentials::r#impl::base::Credential;
    use crate::server::invites::r#impl::base::Invite;
    use crate::server::tags::groups::base::TagGroup;
    use crate::server::tags::r#impl::base::Tag;
    use crate::server::user_api_keys::r#impl::base::UserApiKey;

    // Deletes run sequentially: several of these cascades overlap on shared
    // junction rows (e.g. networks and user_api_keys both cascade
    // site_assignments; tags cascade entity_tags), so running them
    // concurrently risks lock-ordering deadlocks for negligible gain — the
    // reset is a handful of deletes and was never the slow part.

    // 1. Delete tags — CASCADE on tag_id cleans up entity_tags automatically.
    state
        .services
        .tag_service
        .storage()
        .delete_by_filter(StorableFilter::<Tag>::new_from_org_id(organization_id))
        .await?;
    // Then the groups those tags were in, system groups included: a reset gets them back from
    // `OrgSetupService`, and demo data seeds its own.
    state
        .services
        .tag_group_service
        .storage()
        .delete_by_filter(StorableFilter::<TagGroup>::new_from_org_id(organization_id))
        .await?;

    // 2. Delete sites — CASCADE handles all site-scoped entities
    //    (hosts, services, subnets, topologies, shares, daemons, discoveries,
    //    ports, bindings, interfaces, IP addresses, daemon API keys, etc.)
    state
        .services
        .site_service
        .storage()
        .delete_by_filter(StorableFilter::<Site>::new_from_org_id(organization_id))
        .await?;

    // 3. Delete org-scoped entities not tied to sites
    state
        .services
        .user_api_key_service
        .storage()
        .delete_by_filter(StorableFilter::<UserApiKey>::new_from_org_id(
            organization_id,
        ))
        .await?;
    state
        .services
        .invite_service
        .storage()
        .delete_by_filter(StorableFilter::<Invite>::new_from_org_id(organization_id))
        .await?;
    state
        .services
        .credential_service
        .storage()
        .delete_by_filter(StorableFilter::<Credential>::new_from_org_id(
            organization_id,
        ))
        .await?;

    // 4. Delete non-owner users
    let user_filter = StorableFilter::<User>::new_from_org_id(organization_id);
    let non_owner_user_ids: Vec<Uuid> = state
        .services
        .user_service
        .get_all(user_filter)
        .await?
        .iter()
        .filter_map(|u| {
            if u.base.permissions != UserOrgPermissions::Owner {
                Some(u.id)
            } else {
                None
            }
        })
        .collect();

    if !non_owner_user_ids.is_empty() {
        state
            .services
            .user_service
            .storage()
            .delete_many(&non_owner_user_ids)
            .await?;
    }

    Ok(())
}

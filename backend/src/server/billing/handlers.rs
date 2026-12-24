use crate::server::auth::middleware::permissions::{Authorized, Billing, Can, Read, Write};
use crate::server::billing::types::api::{
    CancelSubscriptionRequest, CancelSubscriptionResponse, CardBillingDetails, ChangePlanPreview,
    ChangePlanRequest, ChoosePlanRequest, FinalizePaymentMethodRequest, PauseSubscriptionRequest,
    SaveOfferCoupon, SetupIntentResponse,
};
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::AppState;
use crate::server::openapi::tags as api_tags;
use crate::server::servers::handlers::require_agreed;
use crate::server::shared::types::ErrorCode;
use crate::server::shared::types::api::{ApiError, ApiJson, ApiResult};
use crate::server::shared::types::api::{ApiErrorResponse, ApiResponse, EmptyApiResponse};
use crate::server::shared::types::metadata::TypeMetadataProvider;
use axum::Json;
use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_billing_plans))
        .routes(routes!(choose_plan))
        .routes(routes!(create_payment_method_setup_intent))
        .routes(routes!(finalize_payment_method))
        .routes(routes!(save_card_billing_details))
        .routes(routes!(change_plan))
        .routes(routes!(preview_plan_change))
        .routes(routes!(handle_webhook))
        .routes(routes!(pause_subscription))
        .routes(routes!(resume_subscription))
        .routes(routes!(extend_trial))
        .routes(routes!(cancel_subscription))
        .routes(routes!(reactivate_subscription))
        .routes(routes!(apply_discount_save_offer))
        .routes(routes!(get_save_offer_coupon))
        .merge(super::invoicing_handlers::create_router())
}

/// Get available billing plans
#[utoipa::path(
    get,
    path = "/plans",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "List of available billing plans", body = ApiResponse<Vec<BillingPlan>>),
        (status = 400, description = "Billing not enabled", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn get_billing_plans(
    State(state): State<Arc<AppState>>,
    _auth: Authorized<Can<Billing, Read>>,
) -> Result<impl IntoResponse, ApiError> {
    if let Some(billing_service) = state.services.billing_service.clone() {
        let plans = billing_service.get_plans();
        Ok((
            [(CACHE_CONTROL, "no-store, no-cache, must-revalidate")],
            Json(ApiResponse::success(plans)),
        ))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// `unpaid` for an agent: how far the plan change got, and what its user does before the agent goes
/// on with the setup.
fn unpaid_setup(progress: String, unpaid: ApiError) -> ApiError {
    let next = match &unpaid.error_code {
        // The message says to wait, and there is nothing to pay.
        Some(ErrorCode::BillingPaymentProcessing) => String::new(),
        Some(ErrorCode::BillingPaymentUnfinished { url }) => {
            format!(" The user pays at {url}. Set up the server again after that.")
        }
        _ => " The user pays in Settings > Billing in Scanopy. Set up the server again after that."
            .to_string(),
    };
    ApiError::new(
        unpaid.status,
        format!("{progress} {}{next}", unpaid.message),
    )
}

/// The answer to an agent whose move to `plan` failed. Stripe holds a change until it is paid, and
/// drops one whose card was declined, so then there is nothing to pay, only a card to replace.
fn not_moved(plan: BillingPlan, error: anyhow::Error) -> ApiError {
    let error = ApiError::from(error);
    if error.status != StatusCode::PAYMENT_REQUIRED {
        return error;
    }
    let progress = format!("The plan hasn't changed to {} yet.", plan.name());
    if matches!(error.error_code, Some(ErrorCode::BillingCardDeclined)) {
        return ApiError::new(
            error.status,
            format!(
                "{progress} {} The user updates the payment method in Settings > Billing in Scanopy. Set up the server again after that.",
                error.message
            ),
        );
    }
    unpaid_setup(progress, error)
}

/// The answer to an agent whose user moved to `plan` while the money for it is missing. The plan
/// has moved, so repeating the setup would not buy it again.
fn moved_unpaid(plan: BillingPlan, error: anyhow::Error) -> ApiError {
    let name = plan.name();
    match error.downcast::<ApiError>() {
        Ok(unpaid) => unpaid_setup(
            format!("The plan changed to {name}, but its payment is open."),
            unpaid,
        ),
        Err(error) => {
            tracing::error!(error = %error, "Could not read whether a plan change was paid");
            ApiError::internal_error(&format!(
                "The plan changed to {name}, but Scanopy could not read whether it is paid. The user checks Settings > Billing in Scanopy before the server is set up again."
            ))
        }
    }
}

/// Choose plan
///
/// Starts a trial, changes the plan in place, or starts a paid subscription, in the app. Refuses
/// when a payment method is needed and none is on file.
#[utoipa::path(
    post,
    path = "/checkout",
    tags = [api_tags::INTERNAL],
    request_body = ChoosePlanRequest,
    responses(
        (status = 200, description = "What changed, for the user", body = ApiResponse<String>),
        (status = 400, description = "Invalid plan, no payment method, or billing not enabled", body = ApiErrorResponse),
        (status = 409, description = "The setup does more than the user agreed to", body = ApiErrorResponse),
    ),
     security(("user_api_key" = []), ("session" = []))
)]
async fn choose_plan(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(request): ApiJson<ChoosePlanRequest>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let current_plans = billing_service.get_plans();

        if !current_plans.contains(&request.plan) {
            return Err(ApiError::validation(ErrorCode::ValidationInvalidFormat {
                field: "plan".to_string(),
            }));
        }

        let org = billing_service.get_organization(organization_id).await?;

        // An air-gapped key carries the plan it was issued for and validates
        // offline, so a move to another license plan would leave a key on the
        // customer's server naming a plan they no longer hold, with no way to
        // retire it. Refused until the period they paid for ends; a cloud plan
        // and cancelling stay open. Checked before the routing, because a new
        // subscription is a plan change too.
        if let Some(current_until) = org.air_gapped_plan_change_blocked_until(request.plan) {
            return Err(ApiError::air_gapped_plan_change_blocked(
                current_until.format("%B %-d, %Y").to_string(),
            ));
        }

        // Free is where a cloud org starts and where an ended cloud plan
        // lands; nobody picks it. Ending a subscription is Cancel Subscription.
        if request.plan.is_free() {
            return Err(ApiError::bad_request(
                "Free can't be chosen. Cancel your subscription to move to Free when it ends.",
            ));
        }

        let agreed = request.agreed.as_ref();
        require_agreed(&state, &auth.entity, agreed, Some(request.plan), |_| true).await?;

        let result = billing_service
            .choose_plan(organization_id, request.plan, auth.into_entity())
            .await;
        if request.agreed.is_none() {
            return Ok(Json(ApiResponse::success(result?)));
        }
        let result = result.map_err(|error| not_moved(request.plan, error))?;
        // The setup goes on to a license key, which works only once the plan is paid.
        let paid = billing_service.require_paid(organization_id).await;
        paid.map_err(|error| moved_unpaid(request.plan, error))?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Create payment method setup intent
///
/// A SetupIntent for collecting a card in the app with the Stripe Payment Element.
#[utoipa::path(
    post,
    path = "/payment-method-setup-intent",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "SetupIntent client secret", body = ApiResponse<SetupIntentResponse>),
        (status = 400, description = "Billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn create_payment_method_setup_intent(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
) -> ApiResult<Json<ApiResponse<SetupIntentResponse>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let client_secret = billing_service
            .create_setup_intent(organization_id, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(SetupIntentResponse {
            client_secret,
        })))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Finalize payment method
///
/// Sets the card from a client-confirmed SetupIntent as the default.
#[utoipa::path(
    post,
    path = "/finalize-payment-method",
    tags = [api_tags::INTERNAL],
    request_body = FinalizePaymentMethodRequest,
    responses(
        (status = 200, description = "Payment method finalized", body = EmptyApiResponse),
        (status = 400, description = "Billing not enabled or SetupIntent invalid", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn finalize_payment_method(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(request): ApiJson<FinalizePaymentMethodRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        billing_service
            .finalize_payment_method(
                organization_id,
                request.setup_intent_id,
                request.billing_details,
                auth.into_entity(),
            )
            .await?;
        Ok(Json(ApiResponse::success(())))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Save card billing details
///
/// Writes the name, address and tax ID from the card form to the Stripe customer before the card
/// is entered, so an invalid tax ID is refused on that step.
#[utoipa::path(
    post,
    path = "/billing-details",
    tags = [api_tags::INTERNAL],
    request_body = CardBillingDetails,
    responses(
        (status = 200, description = "Billing details saved", body = EmptyApiResponse),
        (status = 400, description = "Billing not enabled or tax ID invalid", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn save_card_billing_details(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(details): ApiJson<CardBillingDetails>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        billing_service
            .save_card_billing_details(organization_id, details, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(())))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Change billing plan
///
/// Upgrades or downgrades the organization's billing plan.
#[utoipa::path(
    post,
    path = "/change-plan",
    tags = [api_tags::INTERNAL],
    request_body = ChangePlanRequest,
    responses(
        (status = 200, description = "Plan change initiated", body = ApiResponse<String>),
        (status = 400, description = "Invalid plan or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn change_plan(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(request): ApiJson<ChangePlanRequest>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        // Same rule as `choose_plan`: an air-gapped key commits the
        // org to its license tier until the period it paid for ends.
        let org = billing_service.get_organization(organization_id).await?;
        if let Some(current_until) = org.air_gapped_plan_change_blocked_until(request.plan) {
            return Err(ApiError::air_gapped_plan_change_blocked(
                current_until.format("%B %-d, %Y").to_string(),
            ));
        }

        let result = billing_service
            .change_plan(organization_id, request.plan, auth.into_entity())
            .await?;

        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Preview plan change (shows overage counts)
#[utoipa::path(
    get,
    path = "/change-plan/preview",
    tags = [api_tags::INTERNAL],
    params(
        ("plan" = String, Query, description = "Target plan (JSON)"),
    ),
    responses(
        (status = 200, description = "Plan change preview", body = ApiResponse<ChangePlanPreview>),
        (status = 400, description = "Billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn preview_plan_change(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Read>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<ApiResponse<ChangePlanPreview>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    let plan_str = params
        .get("plan")
        .ok_or_else(|| ApiError::bad_request("Missing plan parameter"))?;

    let plan: BillingPlan =
        serde_json::from_str(plan_str).map_err(|_| ApiError::bad_request("Invalid plan format"))?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let preview = billing_service
            .preview_plan_change(organization_id, plan)
            .await?;

        Ok(Json(ApiResponse::success(preview)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Handle Stripe webhook
///
/// Internal endpoint for Stripe webhook callbacks.
#[utoipa::path(
    post,
    path = "/webhooks",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Webhook processed", body = EmptyApiResponse),
        (status = 400, description = "Invalid signature or billing not enabled", body = ApiErrorResponse),
    )
)]
async fn handle_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> ApiResult<Json<ApiResponse<()>>> {
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            ApiError::validation(ErrorCode::ValidationRequired {
                field: "stripe-signature".to_string(),
            })
        })?;

    if let Some(billing_service) = &state.services.billing_service {
        billing_service.handle_webhook(&body, signature).await?;
        Ok(Json(ApiResponse::success(())))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Pause subscription billing
///
/// Pauses billing for a 30/60/90 day window. Eligibility: rolling 6-month
/// cooldown anchored on the org's `last_paused_at`.
#[utoipa::path(
    post,
    path = "/pause",
    tags = [api_tags::INTERNAL],
    request_body = PauseSubscriptionRequest,
    responses(
        (status = 200, description = "Subscription paused", body = ApiResponse<String>),
        (status = 400, description = "Ineligible or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn pause_subscription(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(request): ApiJson<PauseSubscriptionRequest>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .pause_subscription(organization_id, request.duration_days, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Resume paused subscription
///
/// Clears Stripe pause collection and re-activates billing. Available while
/// `plan_status === 'paused'`. The prorated pause credit is posted to the
/// customer's Stripe balance asynchronously by the webhook arm that fires
/// for the `pause_collection` clear — the endpoint just returns success.
#[utoipa::path(
    post,
    path = "/resume",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Subscription resumed", body = ApiResponse<String>),
        (status = 400, description = "No paused subscription or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn resume_subscription(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .resume_subscription(organization_id, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Reactivate subscription pending cancellation
///
/// Clears Stripe's scheduled-cancellation state (`cancel_at` → None).
/// Available while `plan_status === 'pending_cancellation'`.
#[utoipa::path(
    post,
    path = "/reactivate",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Subscription reactivated", body = ApiResponse<String>),
        (status = 400, description = "No pending cancellation or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn reactivate_subscription(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .reactivate_subscription(organization_id, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Self-serve trial extend (+7 days, once per org lifetime)
#[utoipa::path(
    post,
    path = "/extend-trial",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Trial extended", body = ApiResponse<String>),
        (status = 400, description = "Ineligible or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn extend_trial(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .extend_trial(organization_id, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Cancel subscription
///
/// In-app cancel modal endpoint. Sets Stripe `cancel_at` to the current
/// period end (via Stripe's `MaxPeriodEnd` sentinel), stashes the canonical
/// Scanopy reason in subscription metadata, returns the period end so the
/// modal can render the retention disclosure.
#[utoipa::path(
    post,
    path = "/cancel",
    tags = [api_tags::INTERNAL],
    request_body = CancelSubscriptionRequest,
    responses(
        (status = 200, description = "Cancellation initiated", body = ApiResponse<CancelSubscriptionResponse>),
        (status = 400, description = "No active subscription or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn cancel_subscription(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
    ApiJson(request): ApiJson<CancelSubscriptionRequest>,
) -> ApiResult<Json<ApiResponse<CancelSubscriptionResponse>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .cancel_subscription(organization_id, request, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Apply discount save offer
///
/// Applies the configured Stripe coupon to the subscription. Returns 400
/// when `STRIPE_SAVE_OFFER_COUPON_ID` is unset.
#[utoipa::path(
    post,
    path = "/cancel/apply-discount",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Discount applied", body = ApiResponse<String>),
        (status = 400, description = "Discount not configured or billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn apply_discount_save_offer(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Write>>,
) -> ApiResult<Json<ApiResponse<String>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let result = billing_service
            .apply_discount_save_offer(organization_id, auth.into_entity())
            .await?;
        Ok(Json(ApiResponse::success(result)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

/// Read live terms for the configured save-offer coupon
///
/// Returns the coupon's `percent_off` and `duration_in_months` so the
/// cancel modal's Discount panel can render the offer dynamically. The
/// payload is `null` when `STRIPE_SAVE_OFFER_COUPON_ID` is unset — the
/// modal hides the panel in that case.
#[utoipa::path(
    get,
    path = "/save-offer-coupon",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Save-offer coupon terms, or null when not configured", body = ApiResponse<Option<SaveOfferCoupon>>),
        (status = 400, description = "Billing not enabled", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn get_save_offer_coupon(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Billing, Read>>,
) -> ApiResult<Json<ApiResponse<Option<SaveOfferCoupon>>>> {
    let organization_id = auth
        .organization_id()
        .ok_or_else(ApiError::organization_required)?;

    if let Some(billing_service) = state.services.billing_service.clone() {
        let coupon = billing_service
            .get_save_offer_coupon(organization_id)
            .await?;
        Ok(Json(ApiResponse::success(coupon)))
    } else {
        Err(ApiError::billing_setup_incomplete())
    }
}

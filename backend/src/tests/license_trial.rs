//! A license buyer's trial starts when they are first issued a license key
//! (`BillingService::ensure_license_trial`), against a stand-in Stripe: once,
//! never for an org that has trialed, and not at all when Stripe fails, so no
//! key is handed out that its first check-in would refuse.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post};
use serde_json::Value;
use uuid::Uuid;

use super::self_hosted_licensing::{reload, test_state_with_email_dir};
use super::stripe_webhooks::{
    EMPTY_LIST, STRIPE_OUTAGE, billing_events, billing_with, checked_out_org, published,
    subscription_for,
};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::get_self_hosted_standard_plan;
use crate::server::billing::types::base::{BillingPlan, PlanStatus};
use crate::server::license::mint::MintError;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::events::types::{BillingOperation, UpdateReason};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::error_codes::ErrorCode;

/// The recorded subscription, rewritten as a running trial of `plan` for `org_id`.
fn trial_subscription(org_id: Uuid, plan: BillingPlan) -> (String, Value) {
    let mut subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    let now = crate::server::shared::clock::now();
    subscription["metadata"]["plan"] = Value::String(serde_json::to_string(&plan).unwrap());
    subscription["status"] = Value::String("trialing".into());
    subscription["trial_start"] = now.timestamp().into();
    subscription["trial_end"] = (now + chrono::Duration::days(30)).timestamp().into();
    let price = subscription["items"]["data"][0]["price"].clone();
    (subscription.to_string(), price)
}

/// A stand-in Stripe that creates the trial subscription, counting creations,
/// and fails every creation while `outage` is set.
fn trial_stripe(org_id: Uuid, creations: Arc<AtomicUsize>, outage: Arc<AtomicBool>) -> Router {
    let (subscription, price) = trial_subscription(org_id, get_self_hosted_standard_plan());
    let prices = serde_json::json!({
        "object": "search_result",
        "data": [price],
        "has_more": false,
        "next_page": null,
        "url": "/v1/prices/search"
    })
    .to_string();
    let retrieved = subscription.clone();
    Router::new()
        .route("/v1/prices/search", get(move || async move { prices }))
        .route(
            "/v1/subscriptions",
            post(move || async move {
                if outage.load(Ordering::SeqCst) {
                    return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                }
                creations.fetch_add(1, Ordering::SeqCst);
                (StatusCode::OK, subscription)
            })
            .get(|| async { EMPTY_LIST }),
        )
        .route(
            "/v1/subscriptions/{id}",
            get(move || async move { retrieved }),
        )
}

/// A license buyer just signed up: a license plan, no subscription, never trialed.
async fn license_buyer(state: &crate::server::config::AppState, org_id: Uuid) -> Organization {
    let mut org = checked_out_org(state, org_id).await;
    org.base.plan = get_self_hosted_standard_plan();
    org.base.plan_status = None;
    org.base.trial_end_date = None;
    state
        .services
        .organization_service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_key_request_starts_one_trial_and_its_key_checks_in() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let creations = Arc::new(AtomicUsize::new(0));
    let billing = billing_with(
        &state,
        trial_stripe(org_id, creations.clone(), Arc::default()),
    )
    .await;
    let org = license_buyer(&state, org_id).await;
    let mut events = billing_events(&state);

    // Before the trial, the entitlement a key would be exchanged for is refused.
    let issuer = state.license_issuer.clone().unwrap();
    assert!(matches!(
        issuer.mint_entitlement(&org, crate::server::shared::clock::now()),
        Err(MintError::NoPaidThrough)
    ));

    billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap();
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Trialing));
    assert!(org.base.trial_end_date.is_some());
    assert_eq!(org.base.license_paid_through, org.base.trial_end_date);
    assert!(
        issuer
            .mint_entitlement(&org, crate::server::shared::clock::now())
            .is_ok()
    );

    // A repeat, as every later key request makes, starts nothing.
    billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(creations.load(Ordering::SeqCst), 1);
    assert_eq!(
        published(&mut events, |op| matches!(
            op,
            BillingOperation::CheckoutStarted {
                auto_started: true,
                ..
            }
        )),
        1
    );
}

#[tokio::test]
async fn an_org_that_has_trialed_chooses_a_plan_instead() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let creations = Arc::new(AtomicUsize::new(0));
    let billing = billing_with(
        &state,
        trial_stripe(org_id, creations.clone(), Arc::default()),
    )
    .await;
    let mut org = license_buyer(&state, org_id).await;
    org.base.trial_end_date = Some(crate::server::shared::clock::now() - chrono::Duration::days(3));
    let org = state
        .services
        .organization_service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    let error = billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap_err();
    assert!(matches!(
        error.error_code,
        Some(ErrorCode::BillingSubscriptionRequired)
    ));
    assert_eq!(creations.load(Ordering::SeqCst), 0);
    assert_eq!(reload(&state, org_id).await.base.plan_status, None);
}

#[tokio::test]
async fn a_stripe_failure_issues_nothing_and_a_retry_starts_the_trial() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let creations = Arc::new(AtomicUsize::new(0));
    let outage = Arc::new(AtomicBool::new(true));
    let billing = billing_with(
        &state,
        trial_stripe(org_id, creations.clone(), outage.clone()),
    )
    .await;
    let org = license_buyer(&state, org_id).await;

    let error = billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap_err();
    assert!(matches!(
        error.error_code,
        Some(ErrorCode::BillingTrialStartFailed)
    ));
    let unchanged = reload(&state, org_id).await;
    assert_eq!(unchanged.base.plan_status, None);
    assert_eq!(unchanged.base.license_paid_through, None);

    outage.store(false, Ordering::SeqCst);
    billing
        .ensure_license_trial(&unchanged, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(
        reload(&state, org_id).await.base.plan_status,
        Some(PlanStatus::Trialing)
    );
    assert_eq!(creations.load(Ordering::SeqCst), 1);
}

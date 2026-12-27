//! A trial starts from the plan picker (`BillingService::choose_plan`) or with the first license
//! key (`BillingService::ensure_license_trial`): once per org, and on the next try after Stripe
//! failed. No key is handed out that its first check-in would refuse.

use std::sync::{Arc, Mutex};

use stripe_billing::SubscriptionStatus;
use uuid::Uuid;

use super::paid_subscription::save;
use super::plan_choice::pro;
use super::self_hosted_licensing::{reload, test_state_with_email_dir};
use super::stand_in_stripe::{Stripe, router, standard_subscription};
use super::stripe_webhooks::{billing_events, billing_with, checked_out_org, published};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_free_plan, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::{BillingPlan, PlanStatus};
use crate::server::config::AppState;
use crate::server::license::mint::MintError;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::events::types::BillingOperation;
use crate::server::shared::types::api::ApiError;
use crate::server::shared::types::error_codes::ErrorCode;

/// A license buyer just signed up: a license plan, no subscription, never trialed.
async fn license_buyer(state: &AppState, org_id: Uuid) -> Organization {
    let mut org = checked_out_org(state, org_id).await;
    org.base.plan = get_self_hosted_standard_plan();
    org.base.plan_status = None;
    org.base.trial_end_date = None;
    save(state, &mut org).await;
    reload(state, org_id).await
}

/// A license buyer Stripe holds no customer for yet.
async fn buyer_without_customer(state: &AppState, org_id: Uuid) {
    let mut org = license_buyer(state, org_id).await;
    org.base.stripe_customer_id = None;
    save(state, &mut org).await;
}

async fn pick(billing: &BillingService, org_id: Uuid, plan: BillingPlan) -> anyhow::Result<String> {
    billing
        .choose_plan(org_id, plan, AuthenticatedEntity::System)
        .await
}

/// Where a trial starts.
#[derive(Clone, Copy, PartialEq)]
enum Route {
    Picker,
    FirstKey,
}

/// Starts a trial of Standard.
async fn start(
    state: &AppState,
    billing: &BillingService,
    org_id: Uuid,
    route: Route,
) -> Result<(), ApiError> {
    if route == Route::Picker {
        pick(billing, org_id, get_self_hosted_standard_plan()).await?;
        return Ok(());
    }
    let org = reload(state, org_id).await;
    billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
}

fn is_trial_start(operation: &BillingOperation) -> bool {
    matches!(
        operation,
        BillingOperation::CheckoutStarted {
            has_trial: true,
            ..
        }
    )
}

/// One trial in Stripe, and the org is on it.
async fn assert_one_trial(state: &AppState, org_id: Uuid, stripe: &Mutex<Stripe>) {
    let org = reload(state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Trialing));
    assert!(org.base.trial_end_date.is_some());
    let stripe = stripe.lock().unwrap();
    assert_eq!(stripe.with_status("trialing"), 1);
    assert_eq!(stripe.subscriptions.len(), 1);
}

/// A subscription to `plan` that Stripe holds and the org doesn't name.
fn unrecorded(org_id: Uuid, plan: BillingPlan, status: SubscriptionStatus) -> serde_json::Value {
    let now = crate::server::shared::clock::now();
    let mut subscription = standard_subscription(org_id);
    subscription["metadata"]["plan"] = serde_json::to_string(&plan).unwrap().into();
    subscription["status"] = status.as_str().into();
    if status == SubscriptionStatus::Trialing {
        subscription["trial_start"] = now.timestamp().into();
        subscription["trial_end"] = (now + chrono::Duration::days(30)).timestamp().into();
    }
    subscription
}

#[tokio::test]
async fn the_first_key_request_starts_one_trial_and_its_key_checks_in() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    let org = license_buyer(&state, org_id).await;
    let mut events = billing_events(&state);

    // Before the trial, the entitlement a key would be exchanged for is refused.
    let issuer = state.license_issuer.clone().unwrap();
    assert!(matches!(
        issuer.mint_entitlement(&org, crate::server::shared::clock::now()),
        Err(MintError::NoPaidThrough)
    ));

    start(&state, &billing, org_id, Route::FirstKey)
        .await
        .unwrap();
    assert_one_trial(&state, org_id, &stripe).await;
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.license_paid_through, org.base.trial_end_date);
    assert!(
        issuer
            .mint_entitlement(&org, crate::server::shared::clock::now())
            .is_ok()
    );

    // A repeat, as every later key request makes, starts nothing.
    start(&state, &billing, org_id, Route::FirstKey)
        .await
        .unwrap();
    assert_one_trial(&state, org_id, &stripe).await;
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
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    let before_its_trial = license_buyer(&state, org_id).await;
    let mut org = before_its_trial.clone();
    org.base.trial_end_date = Some(crate::server::shared::clock::now() - chrono::Duration::days(3));
    save(&state, &mut org).await;

    let error = start(&state, &billing, org_id, Route::FirstKey)
        .await
        .unwrap_err();
    assert!(matches!(
        error.error_code,
        Some(ErrorCode::BillingSubscriptionRequired)
    ));
    // A request that read the org before its trial gets none either.
    billing
        .ensure_license_trial(&before_its_trial, AuthenticatedEntity::System)
        .await
        .unwrap_err();
    assert!(stripe.lock().unwrap().subscriptions.is_empty());
    assert_eq!(reload(&state, org_id).await.base.plan_status, None);
}

#[tokio::test]
async fn a_trial_starts_on_the_next_try_after_stripe_failed() {
    for route in [Route::Picker, Route::FirstKey] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let stripe = Arc::new(Mutex::new(Stripe {
            is_down: true,
            ..Default::default()
        }));
        let billing = billing_with(&state, router(org_id, stripe.clone())).await;
        license_buyer(&state, org_id).await;

        let error = start(&state, &billing, org_id, route).await.unwrap_err();
        if route == Route::FirstKey {
            assert!(matches!(
                error.error_code,
                Some(ErrorCode::BillingTrialStartFailed)
            ));
        }
        let unchanged = reload(&state, org_id).await;
        assert_eq!(unchanged.base.plan_status, None);
        assert_eq!(unchanged.base.license_paid_through, None);

        stripe.lock().unwrap().is_down = false;
        start(&state, &billing, org_id, route).await.unwrap();
        assert_one_trial(&state, org_id, &stripe).await;
    }
}

#[tokio::test]
async fn a_customer_is_created_on_the_next_try_after_stripe_failed() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        customers_are_down: true,
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    buyer_without_customer(&state, org_id).await;

    start(&state, &billing, org_id, Route::Picker)
        .await
        .unwrap_err();
    stripe.lock().unwrap().customers_are_down = false;
    start(&state, &billing, org_id, Route::Picker)
        .await
        .unwrap();
    assert_eq!(stripe.lock().unwrap().customers.len(), 1);
    assert_one_trial(&state, org_id, &stripe).await;
}

#[tokio::test]
async fn two_first_requests_at_once_make_one_customer_and_one_trial() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    buyer_without_customer(&state, org_id).await;
    let mut events = billing_events(&state);

    let (first, second) = tokio::join!(
        start(&state, &billing, org_id, Route::Picker),
        start(&state, &billing, org_id, Route::FirstKey)
    );
    first.unwrap();
    second.unwrap();

    assert_one_trial(&state, org_id, &stripe).await;
    assert_eq!(published(&mut events, is_trial_start), 1);
    let customers = stripe.lock().unwrap().customers.clone();
    assert_eq!(customers.len(), 1);
    let org = reload(&state, org_id).await;
    assert_eq!(
        org.base.stripe_customer_id.as_deref(),
        customers[0]["id"].as_str()
    );
}

/// Stripe created the customer, and the org never learned its id.
#[tokio::test]
async fn a_customer_the_org_does_not_name_is_found_before_search_shows_it() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    buyer_without_customer(&state, org_id).await;
    let create = || billing.get_or_create_customer(org_id, AuthenticatedEntity::System);

    let created = create().await.unwrap();
    let mut org = reload(&state, org_id).await;
    org.base.stripe_customer_id = None;
    save(&state, &mut org).await;

    assert_eq!(create().await.unwrap(), created);
    assert_eq!(stripe.lock().unwrap().customers.len(), 1);
}

/// Search finds a customer created under an address the owner has since changed. It is older than the
/// one the list shows, so its subscriptions count.
#[tokio::test]
async fn the_oldest_customer_is_used_whatever_its_email() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    buyer_without_customer(&state, org_id).await;
    let find = || billing.get_or_create_customer(org_id, AuthenticatedEntity::System);

    find().await.unwrap();
    {
        let mut stripe = stripe.lock().unwrap();
        let mut older = stripe.customers[0].clone();
        older["id"] = "cus_older".into();
        older["email"] = "before@example.com".into();
        older["created"] = 1_780_000_000.into();
        stripe.customers.push(older);
        stripe.search_is_current = true;
    }
    let mut org = reload(&state, org_id).await;
    org.base.stripe_customer_id = None;
    save(&state, &mut org).await;

    assert_eq!(find().await.unwrap().as_str(), "cus_older");
    assert_eq!(stripe.lock().unwrap().customers.len(), 2);
}

#[tokio::test]
async fn a_dropped_trial_request_and_its_retry_make_one_trial() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    license_buyer(&state, org_id).await;
    let mut events = billing_events(&state);

    let creating = stripe.lock().unwrap().creating.clone();
    tokio::select! {
        _ = start(&state, &billing, org_id, Route::Picker) => panic!("the trial started before the request was dropped"),
        _ = creating.notified() => {}
    }
    start(&state, &billing, org_id, Route::Picker)
        .await
        .unwrap();
    assert_one_trial(&state, org_id, &stripe).await;
    assert_eq!(published(&mut events, is_trial_start), 1);
}

#[tokio::test]
async fn a_trial_that_was_not_recorded_is_recorded_on_the_next_try() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        failing_lists_after_create: 1,
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    license_buyer(&state, org_id).await;
    let mut events = billing_events(&state);

    start(&state, &billing, org_id, Route::FirstKey)
        .await
        .unwrap_err();
    assert_eq!(stripe.lock().unwrap().with_status("trialing"), 1);
    assert_eq!(reload(&state, org_id).await.base.plan_status, None);

    start(&state, &billing, org_id, Route::FirstKey)
        .await
        .unwrap();
    assert_one_trial(&state, org_id, &stripe).await;
    assert_eq!(published(&mut events, is_trial_start), 1);
}

/// The picker names a plan, so a trial found on another one moves to it. A license key request names
/// none, so the plan the customer picked stays.
#[tokio::test]
async fn a_trial_found_on_another_plan_moves_only_for_the_picker() {
    let (standard, plus) = (get_self_hosted_standard_plan(), get_self_hosted_plus_plan());
    for route in [Route::Picker, Route::FirstKey] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let stripe = Arc::new(Mutex::new(Stripe {
            subscriptions: vec![unrecorded(org_id, plus, SubscriptionStatus::Trialing)],
            ..Default::default()
        }));
        let billing = billing_with(&state, router(org_id, stripe.clone())).await;
        license_buyer(&state, org_id).await;

        start(&state, &billing, org_id, route).await.unwrap();

        assert_one_trial(&state, org_id, &stripe).await;
        let stripe = stripe.lock().unwrap();
        assert_eq!(stripe.updated.len(), (route == Route::Picker) as usize);
        let plan = stripe.subscriptions[0]["metadata"]["plan"].as_str();
        let plan: BillingPlan = serde_json::from_str(plan.unwrap()).unwrap();
        assert_eq!(
            plan,
            if route == Route::Picker {
                standard
            } else {
                plus
            }
        );
    }
}

#[tokio::test]
async fn a_paid_plan_found_instead_of_a_trial_is_not_called_one() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let standard = get_self_hosted_standard_plan();
    let stripe = Arc::new(Mutex::new(Stripe {
        subscriptions: vec![unrecorded(org_id, standard, SubscriptionStatus::Active)],
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    license_buyer(&state, org_id).await;

    let message = pick(&billing, org_id, standard).await.unwrap();
    assert!(!message.contains("trial"), "{message}");
    assert_eq!(stripe.lock().unwrap().subscriptions.len(), 1);
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
}

/// While Stripe is down, the picker says that the trial didn't start and nothing of Stripe's answer.
/// It has no code: the app shows no message for the trial's code, which server setup shows itself.
#[tokio::test]
async fn the_picker_keeps_stripes_error_to_the_log() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        is_down: true,
        cards_are_down: true,
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    let mut org = license_buyer(&state, org_id).await;

    for (from, picked) in [
        (
            get_self_hosted_standard_plan(),
            get_self_hosted_standard_plan(),
        ),
        (get_free_plan(), pro()),
    ] {
        org.base.plan = from;
        save(&state, &mut org).await;
        let error = ApiError::from(pick(&billing, org_id, picked).await.unwrap_err());
        assert_eq!(error.status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        assert!(error.error_code.is_none());
        assert_eq!(error.message, ApiError::trial_start_failed().message);
    }
}

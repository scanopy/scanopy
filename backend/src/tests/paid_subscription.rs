//! Buying a paid plan with a card on file (`BillingService::create_paid_subscription`), against a
//! stand-in Stripe that keeps subscriptions, honors idempotency keys and leaves payments open on
//! request.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use serde_json::{Value, json};
use uuid::Uuid;

use super::self_hosted_licensing::{reload, test_state_with_email_dir};
use super::stripe_webhooks::{billing_with, checked_out_org, subscription_for};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::get_self_hosted_standard_plan;
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::PlanStatus;
use crate::server::config::AppState;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::ApiError;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::shared::types::metadata::HasId;

const INVOICE: &str = include_str!("../server/billing/service/fixtures/invoice.dahlia.json");
const INVOICE_PAYMENT: &str =
    include_str!("../server/billing/service/fixtures/invoice_payment.dahlia.json");

const PAY_PAGE: &str = "https://invoice.stripe.test/pay";

#[derive(Default)]
struct Stripe {
    /// Newest first, as Stripe lists them.
    subscriptions: Vec<Value>,
    by_key: HashMap<String, Value>,
    /// Where a new subscription's first payment stops. `None` when it goes through.
    stops_at: Option<&'static str>,
    /// The status of each invoice's payment.
    payments: HashMap<String, &'static str>,
}

impl Stripe {
    fn with_status(&self, status: &str) -> usize {
        let has = |s: &&Value| s["status"] == status;
        self.subscriptions.iter().filter(has).count()
    }

    fn create(&mut self, template: &Value, key: Option<String>) -> Value {
        if let Some(first) = key.as_ref().and_then(|key| self.by_key.get(key)) {
            return first.clone();
        }
        let n = self.subscriptions.len();
        let mut subscription = template.clone();
        subscription["id"] = format!("sub_{n}").into();
        subscription["latest_invoice"] = format!("in_{n}").into();
        subscription["created"] = (1_700_000_000 + n).into();
        subscription["status"] = match self.stops_at {
            Some(_) => "incomplete",
            None => "active",
        }
        .into();
        self.payments
            .insert(format!("in_{n}"), self.stops_at.unwrap_or("succeeded"));
        self.subscriptions.insert(0, subscription.clone());
        if let Some(key) = key {
            self.by_key.insert(key, subscription.clone());
        }
        subscription
    }
}

/// The org's subscription to Standard, as Stripe returns it.
fn standard_subscription(org_id: Uuid) -> Value {
    let mut subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    subscription["metadata"]["plan"] = serde_json::to_string(&get_self_hosted_standard_plan())
        .unwrap()
        .into();
    subscription
}

fn router(org_id: Uuid, stripe: Arc<Mutex<Stripe>>) -> Router {
    let template = standard_subscription(org_id);
    let price = template["items"]["data"][0]["price"].clone();
    let prices = json!({
        "object": "search_result", "data": [price], "has_more": false, "next_page": null,
        "url": "/v1/prices/search"
    })
    .to_string();
    let (created, listed, read, voided) = (
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
    );
    Router::new()
        .route("/v1/prices/search", get(move || async move { prices }))
        .route(
            "/v1/subscriptions",
            post(move |headers: HeaderMap| async move {
                let key = headers
                    .get("idempotency-key")
                    .map(|key| key.to_str().unwrap().to_string());
                created.lock().unwrap().create(&template, key).to_string()
            })
            .get(move |Query(query): Query<HashMap<String, String>>| async move {
                let all = query.get("status").is_some_and(|status| status == "all");
                let over = |s: &Value| s["status"] == "canceled" || s["status"] == "incomplete_expired";
                let mut data = listed.lock().unwrap().subscriptions.clone();
                data.retain(|s| all || !over(s));
                json!({ "object": "list", "data": data, "has_more": false, "url": "/v1/subscriptions" })
                    .to_string()
            }),
        )
        .route(
            "/v1/subscriptions/{id}",
            delete(move |Path(id): Path<String>| async move {
                let mut stripe = stripe.lock().unwrap();
                let mut all = stripe.subscriptions.iter_mut();
                let subscription = all.find(|s| s["id"] == id.as_str()).unwrap();
                subscription["status"] = "canceled".into();
                subscription.to_string()
            }),
        )
        .route(
            "/v1/invoices/{id}",
            get(move |Path(id): Path<String>| async move {
                let mut payment: Value = serde_json::from_str(INVOICE_PAYMENT).unwrap();
                payment["payment"]["payment_intent"]["status"] =
                    read.lock().unwrap().payments[&id].into();
                let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
                invoice["id"] = id.into();
                invoice["hosted_invoice_url"] = PAY_PAGE.into();
                invoice["payments"] = json!({
                    "object": "list", "data": [payment], "has_more": false, "url": "/v1/payments"
                });
                invoice.to_string()
            }),
        )
        .route(
            "/v1/invoices/{id}/void",
            post(move |Path(id): Path<String>| async move {
                let mut stripe = voided.lock().unwrap();
                let unpaid = stripe
                    .subscriptions
                    .iter_mut()
                    .find(|s| s["latest_invoice"] == id.as_str() && s["status"] == "incomplete");
                match unpaid {
                    Some(subscription) => {
                        subscription["status"] = "incomplete_expired".into();
                        (StatusCode::OK, INVOICE.to_string())
                    }
                    None => (
                        StatusCode::BAD_REQUEST,
                        json!({ "error": { "type": "invalid_request_error" } }).to_string(),
                    ),
                }
            }),
        )
}

/// An org whose self-hosted plan has ended.
async fn returning_customer(state: &AppState, org_id: Uuid) {
    let mut org = checked_out_org(state, org_id).await;
    org.base.plan = get_self_hosted_standard_plan();
    org.base.plan_status = Some(PlanStatus::Cancelled);
    org.base.has_payment_method = true;
    save(state, &mut org).await;
}

async fn save(
    state: &AppState,
    org: &mut crate::server::organizations::r#impl::base::Organization,
) {
    state
        .services
        .organization_service
        .update(
            org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
}

async fn buy(billing: &BillingService, org_id: Uuid) -> anyhow::Result<String> {
    billing
        .create_paid_subscription(
            org_id,
            get_self_hosted_standard_plan(),
            AuthenticatedEntity::System,
        )
        .await
}

#[tokio::test]
async fn a_repeated_or_parallel_purchase_makes_one_subscription() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    let (first, second) = tokio::join!(buy(&billing, org_id), buy(&billing, org_id));
    first.unwrap();
    second.unwrap();
    buy(&billing, org_id).await.unwrap();
    assert_eq!(stripe.lock().unwrap().subscriptions.len(), 1);

    // On the plan when the purchase returns, not when the webhook arrives.
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
    assert_eq!(org.base.plan.id(), get_self_hosted_standard_plan().id());
}

#[tokio::test]
async fn a_retry_after_a_declined_card_leaves_one_subscription_to_pay() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        stops_at: Some("requires_payment_method"),
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    assert!(buy(&billing, org_id).await.is_err());
    assert!(buy(&billing, org_id).await.is_err());
    assert_eq!(stripe.lock().unwrap().with_status("incomplete"), 1);
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Cancelled));

    stripe.lock().unwrap().stops_at = None;
    buy(&billing, org_id).await.unwrap();
    assert_eq!(stripe.lock().unwrap().with_status("incomplete"), 0);
    assert_eq!(stripe.lock().unwrap().with_status("active"), 1);

    // Stripe reports the declined subscription's end after the plan is bought.
    let declined = stripe.lock().unwrap().subscriptions.last().unwrap().clone();
    assert_eq!(declined["status"], "incomplete_expired");
    let declined = serde_json::from_value(declined).unwrap();
    let now = crate::server::shared::clock::now().timestamp();
    billing
        .handle_subscription_update(declined, false, now)
        .await
        .unwrap();
    assert_eq!(stripe.lock().unwrap().with_status("active"), 1);
}

#[tokio::test]
async fn a_failed_payment_leaves_a_lapsed_org_lapsed() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let billing = billing_with(&state, Router::new()).await;
    returning_customer(&state, org_id).await;

    let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
    invoice["customer"] = reload(&state, org_id).await.base.stripe_customer_id.into();
    let invoice: stripe_billing::Invoice = serde_json::from_value(invoice).unwrap();
    billing
        .handle_invoice_payment_failed(invoice.clone())
        .await
        .unwrap();
    billing
        .handle_invoice_payment_action_required(invoice)
        .await
        .unwrap();

    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Cancelled));
}

#[tokio::test]
async fn a_payment_the_customer_can_still_approve_is_kept() {
    for state_of_payment in ["requires_action", "processing"] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let stripe = Arc::new(Mutex::new(Stripe {
            stops_at: Some(state_of_payment),
            ..Default::default()
        }));
        let billing = billing_with(&state, router(org_id, stripe.clone())).await;
        returning_customer(&state, org_id).await;

        for _ in 0..2 {
            let error = buy(&billing, org_id).await.unwrap_err();
            let error = error.downcast_ref::<ApiError>().unwrap();
            assert!(matches!(
                &error.error_code,
                Some(ErrorCode::BillingPaymentUnfinished { url }) if url == PAY_PAGE
            ));
        }
        assert_eq!(stripe.lock().unwrap().with_status("incomplete"), 1);

        // Approved in the other tab. The next attempt finds the plan bought.
        {
            let mut stripe = stripe.lock().unwrap();
            stripe.stops_at = None;
            stripe.subscriptions[0]["status"] = "active".into();
        }
        buy(&billing, org_id).await.unwrap();
        assert_eq!(stripe.lock().unwrap().subscriptions.len(), 1);
        let org = reload(&state, org_id).await;
        assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
    }
}

#[tokio::test]
async fn buying_again_after_a_cancellation_makes_a_new_subscription() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    buy(&billing, org_id).await.unwrap();
    stripe.lock().unwrap().subscriptions[0]["status"] = "canceled".into();
    let mut org = reload(&state, org_id).await;
    org.base.plan_status = Some(PlanStatus::Cancelled);
    save(&state, &mut org).await;

    buy(&billing, org_id).await.unwrap();
    assert_eq!(stripe.lock().unwrap().with_status("active"), 1);
    assert_eq!(stripe.lock().unwrap().subscriptions.len(), 2);
}

/// An accepted quote makes a paid subscription beside the trial. Stripe reports both, in any order,
/// and the trial can end meanwhile.
#[tokio::test]
async fn the_newest_subscription_stays_whichever_update_arrives_first() {
    for trial_status in ["trialing", "active"] {
        for order in [["sub_trial", "sub_paid"], ["sub_paid", "sub_trial"]] {
            let (state, _db) = test_state_with_email_dir(None).await;
            let org_id = Uuid::new_v4();
            let mut trial = standard_subscription(org_id);
            trial["id"] = "sub_trial".into();
            trial["status"] = trial_status.into();
            trial["created"] = 1_700_000_000.into();
            let mut paid = trial.clone();
            paid["id"] = "sub_paid".into();
            paid["status"] = "active".into();
            paid["created"] = 1_700_000_500.into();
            let stripe = Arc::new(Mutex::new(Stripe {
                subscriptions: vec![paid.clone(), trial.clone()],
                ..Default::default()
            }));
            let billing = billing_with(&state, router(org_id, stripe.clone())).await;
            returning_customer(&state, org_id).await;

            for id in order {
                let update = if id == "sub_paid" { &paid } else { &trial };
                let update = serde_json::from_value(update.clone()).unwrap();
                let now = crate::server::shared::clock::now().timestamp();
                billing
                    .handle_subscription_update(update, false, now)
                    .await
                    .unwrap();
            }

            let stripe = stripe.lock().unwrap();
            assert_eq!(stripe.subscriptions[0]["status"], "active", "{order:?}");
            assert_eq!(stripe.subscriptions[1]["status"], "canceled", "{order:?}");
            let org = reload(&state, org_id).await;
            assert_eq!(org.base.plan_status, Some(PlanStatus::Active), "{order:?}");
        }
    }
}

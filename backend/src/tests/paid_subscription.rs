//! Buying a paid plan with a card on file (`BillingService::create_paid_subscription`), against a
//! stand-in Stripe that keeps subscriptions, honors idempotency keys and leaves payments open on
//! request.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use serde_json::{Value, json};
use uuid::Uuid;

use super::plan_choice::pro;
use super::plan_choice::quote;
use super::self_hosted_licensing::{reload, test_state_with_email_dir};
use super::stripe_webhooks::{STRIPE_OUTAGE, billing_with, checked_out_org, subscription_for};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_free_plan, get_purchasable_plans, get_self_hosted_standard_plan,
};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::api::{
    InvoiceBillingAddress, InvoiceBillingDetails, InvoiceBillingMode,
};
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
    failed_keys: HashSet<String>,
    /// Where a new subscription's first payment stops. `None` when it goes through.
    stops_at: Option<&'static str>,
    /// The status of each invoice's payment.
    payments: HashMap<String, &'static str>,
    /// Creating a subscription fails, as while Stripe is down.
    is_down: bool,
    /// How many of the next requests to list subscriptions fail.
    failing_lists: usize,
    /// Told when Stripe starts creating a subscription.
    creating: Arc<tokio::sync::Notify>,
    /// The subscriptions updated.
    updated: Vec<String>,
    /// Reading an invoice fails.
    invoices_are_down: bool,
    /// An active subscription's latest invoice is still open.
    renewal_is_open: bool,
    /// The quotes accepted.
    accepted: usize,
    /// The bodies of the cancellations asked for.
    cancellations: Vec<String>,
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
    let customer = json!({
        "id": "cus_1", "object": "customer", "created": 1_790_000_000, "livemode": false
    })
    .to_string();
    let updated_customer = customer.clone();
    let quotes = json!({
        "object": "list", "has_more": false, "url": "/v1/quotes",
        "data": [quote("qt_open", get_self_hosted_standard_plan(), "open")]
    })
    .to_string();
    let no_invoices =
        json!({ "object": "list", "data": [], "has_more": false, "url": "/v1/invoices" })
            .to_string();
    let (created, listed, read, voided, updated, accepting, retrieved) = (
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
    );
    Router::new()
        .route("/v1/prices/search", get(move || async move { prices }))
        .route("/v1/invoices", get(move || async move { no_invoices }))
        .route(
            "/v1/customers/{id}",
            get(move || async move { customer }).post(move || async move { updated_customer }),
        )
        .route("/v1/quotes", get(move || async move { quotes }))
        .route(
            "/v1/quotes/{id}/accept",
            post(move |Path(id): Path<String>| async move {
                accepting.lock().unwrap().accepted += 1;
                quote(&id, get_self_hosted_standard_plan(), "accepted").to_string()
            }),
        )
        .route(
            "/v1/subscriptions",
            post(move |headers: HeaderMap| async move {
                let key = headers
                    .get("idempotency-key")
                    .map(|key| key.to_str().unwrap().to_string());
                created.lock().unwrap().creating.notify_one();
                // In its own task: Stripe finishes what it was asked when the caller is gone.
                tokio::spawn(async move {
                    // Long enough for a second request to run beside this one.
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let mut stripe = created.lock().unwrap();
                    // Stripe stores an error under its key and answers with it again.
                    let stored = key.as_ref().is_some_and(|key| stripe.failed_keys.contains(key));
                    if stripe.is_down || stored {
                        stripe.failed_keys.extend(key);
                        return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                    }
                    (StatusCode::OK, stripe.create(&template, key).to_string())
                })
                .await
                .unwrap()
            })
            .get(move |Query(query): Query<HashMap<String, String>>| async move {
                let all = query.get("status").is_some_and(|status| status == "all");
                let over = |s: &Value| s["status"] == "canceled" || s["status"] == "incomplete_expired";
                let mut stripe = listed.lock().unwrap();
                if stripe.failing_lists > 0 {
                    stripe.failing_lists -= 1;
                    return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                }
                let mut data = stripe.subscriptions.clone();
                data.retain(|s| all || !over(s));
                let list = json!({
                    "object": "list", "data": data, "has_more": false, "url": "/v1/subscriptions"
                });
                (StatusCode::OK, list.to_string())
            }),
        )
        .route(
            "/v1/subscriptions/{id}",
            delete(move |Path(id): Path<String>, asked: String| async move {
                let mut stripe = stripe.lock().unwrap();
                stripe.cancellations.push(asked);
                let mut all = stripe.subscriptions.iter_mut();
                let subscription = all.find(|s| s["id"] == id.as_str()).unwrap();
                subscription["status"] = "canceled".into();
                subscription.to_string()
            })
            .get(move |Path(id): Path<String>| async move {
                let stripe = retrieved.lock().unwrap();
                let mut all = stripe.subscriptions.iter();
                all.find(|s| s["id"] == id.as_str()).unwrap().to_string()
            })
            .post(move |Path(id): Path<String>| async move {
                let mut stripe = updated.lock().unwrap();
                stripe.updated.push(id.clone());
                let mut all = stripe.subscriptions.iter();
                all.find(|s| s["id"] == id.as_str()).unwrap().to_string()
            }),
        )
        .route(
            "/v1/invoices/{id}",
            get(move |Path(id): Path<String>| async move {
                if read.lock().unwrap().invoices_are_down {
                    return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                }
                let mut payment: Value = serde_json::from_str(INVOICE_PAYMENT).unwrap();
                payment["payment"]["payment_intent"]["status"] =
                    read.lock().unwrap().payments.get(&id).copied().unwrap_or("succeeded").into();
                let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
                invoice["status"] = {
                    let stripe = read.lock().unwrap();
                    let mut all = stripe.subscriptions.iter();
                    let of = all.find(|s| s["latest_invoice"] == id.as_str()).unwrap();
                    match of["status"].as_str().unwrap() {
                        "incomplete" | "past_due" => "open",
                        "incomplete_expired" => "void",
                        _ if stripe.renewal_is_open => "open",
                        _ => "paid",
                    }
                }
                .into();
                if invoice["status"] == "paid" {
                    invoice["amount_paid"] = 600_000.into();
                }
                invoice["id"] = id.into();
                invoice["hosted_invoice_url"] = PAY_PAGE.into();
                invoice["payments"] = json!({
                    "object": "list", "data": [payment], "has_more": false, "url": "/v1/payments"
                });
                (StatusCode::OK, invoice.to_string())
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

pub(super) async fn save(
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

/// An org that Stripe reports a failed payment for, after the purchase it belonged to was retried.
#[tokio::test]
async fn a_late_failure_event_leaves_a_paid_org_active() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        stops_at: Some("requires_payment_method"),
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;
    buy(&billing, org_id).await.unwrap_err();
    stripe.lock().unwrap().stops_at = None;
    buy(&billing, org_id).await.unwrap();

    // The first attempt's invoice, as the event was read before the retry voided it.
    let invoice = open_invoice(&state, org_id, "in_0").await;
    billing
        .handle_invoice_payment_failed(invoice.clone())
        .await
        .unwrap();
    billing
        .handle_invoice_payment_action_required(invoice)
        .await
        .unwrap();
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Active));

    // A renewal that fails still counts.
    stripe.lock().unwrap().subscriptions[0]["status"] = "past_due".into();
    let renewal = open_invoice(&state, org_id, "in_1").await;
    billing
        .handle_invoice_payment_failed(renewal)
        .await
        .unwrap();
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::PastDue));
}

async fn open_invoice(state: &AppState, org_id: Uuid, id: &str) -> stripe_billing::Invoice {
    let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
    invoice["id"] = id.into();
    invoice["status"] = "open".into();
    invoice["customer"] = reload(state, org_id).await.base.stripe_customer_id.into();
    serde_json::from_value(invoice).unwrap()
}

#[tokio::test]
async fn a_purchase_works_again_once_stripe_does() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe {
        is_down: true,
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    buy(&billing, org_id).await.unwrap_err();
    stripe.lock().unwrap().is_down = false;
    buy(&billing, org_id).await.unwrap();
    assert_eq!(stripe.lock().unwrap().with_status("active"), 1);
}

/// Past due on our side, with no subscription left in Stripe.
#[tokio::test]
async fn a_past_due_org_without_a_subscription_can_buy() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let attached: Value = serde_json::from_str(include_str!(
        "../server/billing/service/fixtures/payment_method_attached.dahlia.json"
    ))
    .unwrap();
    let cards = json!({
        "object": "list", "data": [attached["data"]["object"]], "has_more": false,
        "url": "/v1/customers/payment_methods"
    })
    .to_string();
    let router = router(org_id, stripe.clone()).route(
        "/v1/customers/{id}/payment_methods",
        get(move || async move { cards }),
    );
    let billing = billing_with(&state, router).await;
    returning_customer(&state, org_id).await;
    let mut org = reload(&state, org_id).await;
    org.base.plan_status = Some(PlanStatus::PastDue);
    save(&state, &mut org).await;

    billing
        .choose_plan(
            org_id,
            get_self_hosted_standard_plan(),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert_eq!(stripe.lock().unwrap().with_status("active"), 1);
}

/// A card payment approved after the customer switched to paying by invoice.
#[tokio::test]
async fn a_replaced_plan_is_canceled_without_moving_the_license_date() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let mut by_card = standard_subscription(org_id);
    by_card["id"] = "sub_card".into();
    by_card["status"] = "active".into();
    by_card["created"] = 1_700_000_000.into();
    // An older subscription says nothing about the org, a scheduled end included.
    by_card["cancel_at"] = 1_900_000_000.into();
    let mut by_invoice = standard_subscription(org_id);
    by_invoice["id"] = "sub_invoice".into();
    by_invoice["status"] = "active".into();
    by_invoice["created"] = 1_700_000_500.into();
    let stripe = Arc::new(Mutex::new(Stripe {
        subscriptions: vec![by_invoice.clone(), by_card.clone()],
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;
    let mut org = reload(&state, org_id).await;
    org.base.plan_status = Some(PlanStatus::Active);
    org.base.license_paid_through =
        Some(crate::server::shared::clock::now() + chrono::Duration::days(60));
    save(&state, &mut org).await;
    let paid_through = reload(&state, org_id).await.base.license_paid_through;
    assert!(paid_through.is_some());

    let now = crate::server::shared::clock::now().timestamp();
    billing
        .handle_subscription_update(serde_json::from_value(by_card).unwrap(), false, now)
        .await
        .unwrap();

    let stripe = stripe.lock().unwrap();
    assert_eq!(stripe.subscriptions[0]["status"], "active");
    assert_eq!(stripe.subscriptions[1]["status"], "canceled");
    // Stripe reports a credit invoice as paid, and its period would become the license date.
    for asked in ["prorate=true", "invoice_now=true"] {
        assert!(!stripe.cancellations[0].contains(asked));
    }
    drop(stripe);
    let org = reload(&state, org_id).await;
    assert_eq!(org.base.license_paid_through, paid_through);
    assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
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
async fn a_payment_that_can_still_go_through_is_kept() {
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
            match state_of_payment {
                "processing" => assert!(matches!(
                    error.error_code,
                    Some(ErrorCode::BillingPaymentProcessing)
                )),
                _ => assert!(matches!(
                    &error.error_code,
                    Some(ErrorCode::BillingPaymentUnfinished { url }) if url == PAY_PAGE
                )),
            }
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

#[tokio::test]
async fn a_subscription_made_by_hand_in_stripe_is_left_alone() {
    for by_hand_created in [1_600_000_000, 1_800_000_000] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let mut paid = standard_subscription(org_id);
        paid["id"] = "sub_paid".into();
        paid["status"] = "active".into();
        paid["created"] = 1_700_000_000.into();
        let mut by_hand = paid.clone();
        by_hand["id"] = "sub_by_hand".into();
        by_hand["created"] = by_hand_created.into();
        by_hand["metadata"] = json!({});
        let stripe = Arc::new(Mutex::new(Stripe {
            subscriptions: vec![by_hand, paid.clone()],
            ..Default::default()
        }));
        let billing = billing_with(&state, router(org_id, stripe.clone())).await;
        returning_customer(&state, org_id).await;

        let now = crate::server::shared::clock::now().timestamp();
        billing
            .handle_subscription_update(serde_json::from_value(paid).unwrap(), false, now)
            .await
            .unwrap();

        assert_eq!(stripe.lock().unwrap().with_status("active"), 2);
        let org = reload(&state, org_id).await;
        assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
    }
}

async fn pay_by_invoice(billing: &BillingService, org_id: Uuid) -> anyhow::Result<String> {
    let details = InvoiceBillingDetails {
        entity_name: "Lone Oak Networks".to_string(),
        billing_email: "billing@example.test".to_string(),
        address: InvoiceBillingAddress {
            line1: "1 Main St".to_string(),
            line2: None,
            city: "Austin".to_string(),
            state: Some("TX".to_string()),
            postal_code: "78701".to_string(),
            country: "US".to_string(),
        },
        tax_id: None,
        po_number: None,
    };
    billing.plans.get_or_init(get_purchasable_plans);
    billing
        .set_up_invoice_billing(
            org_id,
            details,
            InvoiceBillingMode::SendInvoice,
            Some(get_self_hosted_standard_plan()),
            AuthenticatedEntity::System,
        )
        .await
}

#[tokio::test]
async fn a_dropped_request_and_its_retry_make_one_subscription() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    let creating = stripe.lock().unwrap().creating.clone();
    tokio::select! {
        _ = buy(&billing, org_id) => panic!("the purchase finished before the request was dropped"),
        _ = creating.notified() => {}
    }
    buy(&billing, org_id).await.unwrap();
    assert_eq!(stripe.lock().unwrap().subscriptions.len(), 1);
}

#[tokio::test]
async fn paying_by_invoice_twice_at_once_makes_one_subscription() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    let (first, second) = tokio::join!(
        pay_by_invoice(&billing, org_id),
        pay_by_invoice(&billing, org_id)
    );
    first.unwrap();
    second.unwrap();
    assert_eq!(stripe.lock().unwrap().subscriptions.len(), 1);
}

#[tokio::test]
async fn paying_by_invoice_buys_nothing_while_the_running_plan_is_unknown() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let stripe = Arc::new(Mutex::new(Stripe::default()));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    stripe.lock().unwrap().failing_lists = 1;
    pay_by_invoice(&billing, org_id).await.unwrap_err();
    assert!(stripe.lock().unwrap().subscriptions.is_empty());
}

/// A quote accepted, or an invoice asked for, beside an open card payment.
#[tokio::test]
async fn an_open_card_payment_ends_unless_it_is_going_through() {
    for (payment, ends) in [
        ("requires_action", true),
        ("requires_payment_method", true),
        ("processing", false),
        ("succeeded", false),
    ] {
        for by_quote in [true, false] {
            let (state, _db) = test_state_with_email_dir(None).await;
            let org_id = Uuid::new_v4();
            let stripe = Arc::new(Mutex::new(Stripe {
                stops_at: Some(payment),
                ..Default::default()
            }));
            let billing = billing_with(&state, router(org_id, stripe.clone())).await;
            returning_customer(&state, org_id).await;
            buy(&billing, org_id).await.unwrap_err();
            stripe.lock().unwrap().stops_at = None;

            let switched = if by_quote {
                billing.accept_quote(org_id).await
            } else {
                pay_by_invoice(&billing, org_id).await
            };

            let stripe = stripe.lock().unwrap();
            let case = format!("{payment}, by quote: {by_quote}");
            assert_eq!(switched.is_ok(), ends, "{case}: {switched:?}");
            assert_eq!(stripe.with_status("incomplete"), !ends as usize, "{case}");
            assert_eq!(stripe.accepted, (ends && by_quote) as usize, "{case}");
            assert_eq!(
                stripe.with_status("active"),
                (ends && !by_quote) as usize,
                "{case}"
            );
        }
    }
}

/// Money a customer paid for a replaced plan goes back by hand, from this log line.
#[tokio::test]
async fn a_replaced_plan_that_may_have_been_paid_for_is_logged_as_an_error() {
    let (standard, by_card, by_invoice) = (
        get_self_hosted_standard_plan(),
        "charge_automatically",
        "send_invoice",
    );
    for (plan, collection, invoice, is_logged) in [
        (standard, by_card, "paid", true),
        (standard, by_card, "open", true),
        (standard, by_card, "unreadable", true),
        (standard, by_invoice, "paid", true),
        (standard, by_invoice, "open", false),
        (get_free_plan(), by_card, "paid", false),
    ] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let mut replaced = standard_subscription(org_id);
        replaced["id"] = "sub_replaced".into();
        replaced["latest_invoice"] = "in_replaced".into();
        replaced["status"] = "active".into();
        replaced["created"] = 1_700_000_000.into();
        replaced["collection_method"] = collection.into();
        replaced["metadata"]["plan"] = serde_json::to_string(&plan).unwrap().into();
        let mut newer = standard_subscription(org_id);
        newer["id"] = "sub_newer".into();
        newer["status"] = "active".into();
        newer["created"] = 1_700_000_500.into();
        let stripe = Arc::new(Mutex::new(Stripe {
            subscriptions: vec![newer, replaced.clone()],
            renewal_is_open: invoice == "open",
            invoices_are_down: invoice == "unreadable",
            ..Default::default()
        }));
        let billing = billing_with(&state, router(org_id, stripe.clone())).await;
        returning_customer(&state, org_id).await;

        let now = crate::server::shared::clock::now().timestamp();
        let replaced = serde_json::from_value(replaced).unwrap();
        let (updated, log) = logged(
            tracing::Level::ERROR,
            billing.handle_subscription_update(replaced, false, now),
        )
        .await;
        updated.unwrap();

        assert_eq!(stripe.lock().unwrap().with_status("canceled"), 1);
        let case = format!("{collection}, {invoice}: {log}");
        assert_eq!(log.contains("sub_replaced"), is_logged, "{case}");
        assert_eq!(log.contains(&org_id.to_string()), is_logged, "{case}");
        let is_read = is_logged && invoice != "unreadable";
        assert_eq!(log.contains("in_replaced"), is_read, "{case}");
        let is_paid = is_read && invoice == "paid";
        assert_eq!(log.contains("600000"), is_paid, "{case}");
    }
}

/// What `work` returns, and what it logs at `level` and above.
pub(super) async fn logged<T>(level: tracing::Level, work: impl Future<Output = T>) -> (T, String) {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_writer(Arc::new(log.reopen().unwrap()))
        .finish();
    // With only one dispatcher alive, tracing asks the thread that first reaches a log line
    // whether it is wanted. That can be another test's thread, which has none, and the answer
    // is kept. A second dispatcher makes it ask them all.
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    let logging = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();
    let output = work.await;
    drop(logging);
    (output, std::fs::read_to_string(log.path()).unwrap())
}

#[tokio::test]
async fn a_plan_change_leaves_a_subscription_made_by_hand_alone() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let mut ours = standard_subscription(org_id);
    ours["id"] = "sub_ours".into();
    ours["status"] = "active".into();
    let mut by_hand = ours.clone();
    by_hand["id"] = "sub_by_hand".into();
    by_hand["metadata"] = json!({});
    let stripe = Arc::new(Mutex::new(Stripe {
        subscriptions: vec![by_hand, ours],
        ..Default::default()
    }));
    let billing = billing_with(&state, router(org_id, stripe.clone())).await;
    returning_customer(&state, org_id).await;

    billing
        .change_plan(org_id, pro(), AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(stripe.lock().unwrap().updated, ["sub_ours"]);
}

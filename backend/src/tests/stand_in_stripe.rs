//! A stand-in Stripe for one org. It keeps customers and subscriptions, stores errors under their
//! idempotency key as Stripe does, and leaves payments open on request.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Form, Router};
use serde_json::{Value, json};
use uuid::Uuid;

use super::plan_choice::quote;
use super::stripe_webhooks::{STRIPE_OUTAGE, subscription_for};
use crate::server::billing::plans::get_self_hosted_standard_plan;

pub(super) const INVOICE: &str =
    include_str!("../server/billing/service/fixtures/invoice.dahlia.json");
const INVOICE_PAYMENT: &str =
    include_str!("../server/billing/service/fixtures/invoice_payment.dahlia.json");

const PAYMENT_METHOD_ATTACHED: &str =
    include_str!("../server/billing/service/fixtures/payment_method_attached.dahlia.json");

pub(super) const PAY_PAGE: &str = "https://invoice.stripe.test/pay";

#[derive(Default)]
pub(super) struct Stripe {
    /// Newest first, as Stripe lists them.
    pub(super) subscriptions: Vec<Value>,
    /// The keys of failed creates.
    pub(super) failed_keys: HashSet<String>,
    /// Where a new subscription's first payment stops. `None` when it goes through.
    pub(super) stops_at: Option<&'static str>,
    /// The status of each invoice's payment.
    pub(super) payments: HashMap<String, &'static str>,
    /// Creating a subscription fails, as while Stripe is down.
    pub(super) is_down: bool,
    /// How many of the next requests to list subscriptions fail.
    pub(super) failing_lists: usize,
    /// Told when Stripe starts creating a subscription.
    pub(super) creating: Arc<tokio::sync::Notify>,
    /// The subscriptions updated.
    pub(super) updated: Vec<String>,
    /// Reading an invoice fails.
    pub(super) invoices_are_down: bool,
    /// An active subscription's latest invoice is still open.
    pub(super) renewal_is_open: bool,
    /// The quotes accepted.
    pub(super) accepted: usize,
    /// The bodies of the cancellations asked for.
    pub(super) cancellations: Vec<String>,
    /// Newest first, as Stripe lists them.
    pub(super) customers: Vec<Value>,
    /// Creating a customer fails.
    pub(super) customers_are_down: bool,
    /// A search finds the customers. Without it, it finds none yet: Stripe's lags its writes by up to
    /// a minute.
    pub(super) search_is_current: bool,
    /// Reading the customer's payment methods fails.
    pub(super) cards_are_down: bool,
    /// `failing_lists` once the next subscription is created.
    pub(super) failing_lists_after_create: usize,
}

impl Stripe {
    pub(super) fn with_status(&self, status: &str) -> usize {
        let has = |s: &&Value| s["status"] == status;
        self.subscriptions.iter().filter(has).count()
    }

    fn create(&mut self, template: &Value, form: &HashMap<String, String>) -> Value {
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
        if let Some(plan) = form.get("metadata[plan]") {
            subscription["metadata"]["plan"] = plan.clone().into();
        }
        if let Some(days) = form.get("trial_period_days") {
            let now = crate::server::shared::clock::now();
            let end = now + chrono::Duration::days(days.parse().unwrap());
            subscription["status"] = "trialing".into();
            subscription["trial_start"] = now.timestamp().into();
            subscription["trial_end"] = end.timestamp().into();
        }
        self.payments
            .insert(format!("in_{n}"), self.stops_at.unwrap_or("succeeded"));
        self.subscriptions.insert(0, subscription.clone());
        self.failing_lists += std::mem::take(&mut self.failing_lists_after_create);
        subscription
    }

    fn create_customer(&mut self, form: &HashMap<String, String>) -> Value {
        let n = self.customers.len();
        let customer = json!({
            "id": format!("cus_{n}"), "object": "customer", "livemode": false,
            "created": 1_790_000_000 + n, "email": form["email"],
            "metadata": { "organization_id": form["metadata[organization_id]"] }
        });
        self.customers.insert(0, customer.clone());
        customer
    }

    /// Whether a create fails: while its endpoint is down, and afterwards under the same key, because
    /// Stripe repeats a stored error.
    fn refuses(&mut self, is_down: bool, key: &Option<String>) -> bool {
        let stored = key
            .as_ref()
            .is_some_and(|key| self.failed_keys.contains(key));
        if is_down || stored {
            self.failed_keys.extend(key.clone());
        }
        is_down || stored
    }
}

fn idempotency_key(headers: &HeaderMap) -> Option<String> {
    let key = headers.get("idempotency-key")?;
    Some(key.to_str().unwrap().to_string())
}

/// The org's subscription to Standard, as Stripe returns it.
pub(super) fn standard_subscription(org_id: Uuid) -> Value {
    let mut subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    subscription["metadata"]["plan"] = serde_json::to_string(&get_self_hosted_standard_plan())
        .unwrap()
        .into();
    subscription
}

pub(super) fn router(org_id: Uuid, stripe: Arc<Mutex<Stripe>>) -> Router {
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
    let searched = stripe.clone();
    let (created, listed, read, voided, updated, accepting, retrieved, joined, customers, cards) = (
        stripe.clone(),
        stripe.clone(),
        stripe.clone(),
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
            "/v1/customers",
            post(move |headers: HeaderMap, Form(form): Form<HashMap<String, String>>| async move {
                let key = idempotency_key(&headers);
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let mut stripe = joined.lock().unwrap();
                    let is_down = stripe.customers_are_down;
                    if stripe.refuses(is_down, &key) {
                        return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                    }
                    (StatusCode::OK, stripe.create_customer(&form).to_string())
                })
                .await
                .unwrap()
            })
            .get(move |Query(query): Query<HashMap<String, String>>| async move {
                let mut data = customers.lock().unwrap().customers.clone();
                data.retain(|c| query.get("email").is_none_or(|email| c["email"] == email.as_str()));
                json!({ "object": "list", "data": data, "has_more": false, "url": "/v1/customers" })
                    .to_string()
            }),
        )
        .route(
            "/v1/customers/search",
            get(move || async move {
                let stripe = searched.lock().unwrap();
                let data: &[Value] = if stripe.search_is_current { &stripe.customers } else { &[] };
                json!({
                    "object": "search_result", "data": data, "has_more": false, "next_page": null,
                    "url": "/v1/customers/search"
                })
                .to_string()
            }),
        )
        .route(
            "/v1/customers/{id}/payment_methods",
            get(move || async move {
                if cards.lock().unwrap().cards_are_down {
                    return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                }
                let attached: Value = serde_json::from_str(PAYMENT_METHOD_ATTACHED).unwrap();
                let list = json!({
                    "object": "list", "data": [attached["data"]["object"]], "has_more": false,
                    "url": "/v1/customers/payment_methods"
                });
                (StatusCode::OK, list.to_string())
            }),
        )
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
            post(move |headers: HeaderMap, Form(form): Form<HashMap<String, String>>| async move {
                let key = idempotency_key(&headers);
                created.lock().unwrap().creating.notify_one();
                // In its own task: Stripe finishes what it was asked when the caller is gone.
                tokio::spawn(async move {
                    // Long enough for a second request to run beside this one.
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let mut stripe = created.lock().unwrap();
                    let is_down = stripe.is_down;
                    if stripe.refuses(is_down, &key) {
                        return (StatusCode::INTERNAL_SERVER_ERROR, STRIPE_OUTAGE.to_string());
                    }
                    (StatusCode::OK, stripe.create(&template, &form).to_string())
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
            .post(move |Path(id): Path<String>, Form(form): Form<HashMap<String, String>>| async move {
                let mut stripe = updated.lock().unwrap();
                stripe.updated.push(id.clone());
                let mut all = stripe.subscriptions.iter_mut();
                let subscription = all.find(|s| s["id"] == id.as_str()).unwrap();
                if let Some(plan) = form.get("metadata[plan]") {
                    subscription["metadata"]["plan"] = plan.clone().into();
                }
                subscription.to_string()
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

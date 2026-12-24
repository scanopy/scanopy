//! Changing the plan of a subscription paid by card while the payment fails, waits, or a renewal is
//! overdue, against a stand-in Stripe that holds a change back until its invoice is paid.

mod failed_payments;
mod fresh_terms;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Method, StatusCode, Uri};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use super::TestDb;
use super::api_key_site_access::{send, serve, user_key_of};
use super::billing_period::{MONTHLY, YEARLY, pro};
use super::logged;
use super::mcp_keys::{mcp_key, owner_of};
use super::paid_subscription::save;
use super::self_hosted_licensing::{
    reload, request_entitlement, test_state_from, test_state_with_email_dir, whole_seconds_from_now,
};
use super::site;
use super::stripe_webhooks::{
    billing_events, billing_with, checked_out_org, published, subscription_for,
};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_purchasable_plans, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::{BillingInvoice, BillingPlan, PlanStatus};
use crate::server::config::{AppState, ServerConfig};
use crate::server::license::key::LicenseKey;
use crate::server::license::mint::tests::test_decoding_key;
use crate::server::license::types::{LicenseKeyType, LicensePlan, LicenseStatus};
use crate::server::shared::events::types::BillingOperation;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::ApiError;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const INVOICE: &str = include_str!("../../server/billing/service/fixtures/invoice.dahlia.json");
const INVOICE_PAYMENT: &str =
    include_str!("../../server/billing/service/fixtures/invoice_payment.dahlia.json");
const PAYMENT_METHOD: &str =
    include_str!("../../server/billing/service/fixtures/payment_method_attached.dahlia.json");
const SETUP_INTENT: &str =
    include_str!("../../server/billing/service/fixtures/setup_intent_succeeded.dahlia.json");
const PAY_PAGE: &str = "https://invoice.stripe.test/";

const RENEWAL: &str = "in_renewal";
const CHANGE: &str = "in_change";
const NEXT_CHANGE: &str = "in_next_change";
const EARLIER_CHANGE: &str = "in_earlier_change";

type Form = Vec<(String, String)>;

struct Stripe {
    subscription: Value,
    invoices: Vec<Value>,
    card_works: bool,
    /// Answers a subscription update with an error.
    refuses_updates: bool,
    /// The price of the plan the subscription is on.
    plan_cents: i64,
    /// The type of the default payment method.
    pays_with: &'static str,
    /// The form of each subscription update.
    updates: Vec<Form>,
    /// The invoices asked to be paid.
    retried: Vec<String>,
}

impl Stripe {
    fn new(org_id: Uuid) -> Self {
        let mut subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
        subscription["status"] = "active".into();
        subscription["latest_invoice"] = "in_paid".into();
        subscription["metadata"]["plan"] = serde_json::to_string(&pro(MONTHLY)).unwrap().into();
        let mut stripe = Self {
            subscription,
            invoices: vec![],
            card_works: false,
            refuses_updates: false,
            plan_cents: pro(MONTHLY).config().base_cents,
            pays_with: "card",
            updates: vec![],
            retried: vec![],
        };
        stripe.add_invoice("in_paid", "subscription_cycle", "paid");
        stripe
    }

    fn sells(&mut self, plan: BillingPlan) {
        self.subscription["metadata"]["plan"] = serde_json::to_string(&plan).unwrap().into();
        self.plan_cents = plan.config().base_cents;
    }

    fn sends_invoices(&mut self) {
        self.subscription["collection_method"] = "send_invoice".into();
    }

    fn is(&self, key: &str, value: &str) -> bool {
        self.subscription[key] == value
    }

    /// The price an update moves the subscription to.
    fn new_plan_cents(&self, form: &Form) -> Option<i64> {
        let item = self.subscription["items"]["data"][0]["id"]
            .as_str()
            .unwrap();
        let of = |key: &str| Some(form.iter().find(|(k, _)| k == key)?.1.as_str());
        if of("items[0][id]") != Some(item) {
            return None;
        }
        // A stand-in price's id is its lookup key: product, cents, period.
        of("items[0][price]")?.rsplit('_').nth(1)?.parse().ok()
    }

    /// Bills invoice `id` as Stripe does for a change to a plan at `cents`, in the first moment of
    /// the term: the whole price for a fresh term, or a credit for the old plan beside it.
    fn bill_change(&mut self, id: &str, form: &Form, cents: i64) {
        let amounts = if self.is("status", "trialing") {
            vec![0]
        } else if restarts_term(form) {
            vec![cents]
        } else {
            vec![-self.plan_cents, cents]
        };
        let invoice = self.invoice(id);
        invoice["total"] = amounts.iter().sum::<i64>().into();
        let lines = &mut invoice["lines"]["data"];
        let line = lines[0].clone();
        *lines = amounts
            .into_iter()
            .map(|amount| {
                let mut line = line.clone();
                line["amount"] = amount.into();
                line
            })
            .collect();
    }

    /// What the plan changes cost the customer: the total of their invoices that are paid or open.
    fn charged_for_changes(&self) -> i64 {
        self.invoices
            .iter()
            .filter(|invoice| [CHANGE, NEXT_CHANGE].iter().any(|id| invoice["id"] == *id))
            .filter(|invoice| invoice["status"] != "void")
            .map(|invoice| invoice["total"].as_i64().unwrap())
            .sum()
    }

    fn add_invoice(&mut self, id: &str, reason: &str, status: &str) {
        let mut payment: Value = serde_json::from_str(INVOICE_PAYMENT).unwrap();
        payment["payment"]["payment_intent"]["status"] = "requires_payment_method".into();
        let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
        invoice["id"] = id.into();
        invoice["status"] = status.into();
        invoice["billing_reason"] = reason.into();
        invoice["customer"] = self.subscription["customer"].clone();
        invoice["hosted_invoice_url"] = format!("{PAY_PAGE}{id}").into();
        invoice["parent"]["subscription_details"]["subscription"] = self.subscription["id"].clone();
        invoice["payments"] = json!({
            "object": "list", "data": [payment], "has_more": false, "url": "/v1/payments"
        });
        self.invoices.insert(0, invoice);
        self.subscription["latest_invoice"] = id.into();
    }

    fn overdue(&mut self) {
        self.add_invoice(RENEWAL, "subscription_cycle", "open");
        self.subscription["status"] = "past_due".into();
    }

    /// Makes the first line of invoice `id` a Self-Hosted Plus license.
    fn sell_plus(&mut self, id: &str) {
        let line = &mut self.invoice(id)["lines"]["data"][0];
        line["pricing"]["price_details"]["product"] =
            get_self_hosted_plus_plan().stripe_product_id().into();
    }

    /// Gives invoice `id` one Pro line for each amount in cents and period end.
    fn bill(&mut self, id: &str, lines: &[(i64, DateTime<Utc>)]) {
        let data = &mut self.invoice(id)["lines"]["data"];
        let line = data[0].clone();
        *data = lines
            .iter()
            .map(|(amount, end)| {
                let mut line = line.clone();
                line["amount"] = (*amount).into();
                line["period"]["end"] = end.timestamp().into();
                line
            })
            .collect();
    }

    fn invoice(&mut self, id: &str) -> &mut Value {
        let mut all = self.invoices.iter_mut();
        all.find(|invoice| invoice["id"] == id).unwrap()
    }

    /// An empty value removes its key.
    fn write_metadata(&mut self, changes: &Value) {
        let metadata = self.subscription["metadata"].as_object_mut().unwrap();
        for (key, value) in changes.as_object().unwrap() {
            metadata.insert(key.clone(), value.clone());
        }
        metadata.retain(|_, value| value != "");
    }

    fn update(&mut self, form: Form) {
        self.updates.push(form.clone());
        if !form.iter().any(|(key, _)| key.starts_with("items[")) {
            return self.write_metadata(&metadata_of(&form));
        }
        if !self.subscription["pending_update"].is_null() {
            let waiting = self.subscription["latest_invoice"].clone();
            self.void(waiting.as_str().unwrap());
        }
        let waits = form.contains(&("payment_behavior".into(), "pending_if_incomplete".into()));
        let has_changed = self.invoices.iter().any(|i| i["id"] == CHANGE);
        let id = if has_changed { NEXT_CHANGE } else { CHANGE };
        self.add_invoice(id, "subscription_update", "open");
        let cents = self.new_plan_cents(&form);
        if let Some(cents) = cents {
            self.bill_change(id, &form, cents);
        }
        // A change billed by invoice applies at once, and its invoice waits for the customer.
        if self.is("collection_method", "send_invoice") {
            self.plan_cents = cents.unwrap_or(self.plan_cents);
            return self.write_metadata(&metadata_of(&form));
        }
        self.subscription["pending_update"] = json!({
            "expires_at": 1_900_000_000, "metadata": metadata_of(&form), "cents": cents
        });
        if self.card_works || !waits {
            self.pay(id);
        }
    }

    fn pay(&mut self, id: &str) {
        self.invoice(id)["status"] = "paid".into();
        let pending = self.subscription["pending_update"].clone();
        if self.subscription["latest_invoice"] == id && !pending.is_null() {
            self.write_metadata(&pending["metadata"]);
            self.plan_cents = pending["cents"].as_i64().unwrap_or(self.plan_cents);
            self.subscription["pending_update"] = Value::Null;
            self.subscription["status"] = "active".into();
        }
    }

    fn void(&mut self, id: &str) {
        assert_eq!(
            self.invoice(id)["status"],
            "open",
            "Stripe refuses to void {id}"
        );
        self.invoice(id)["status"] = "void".into();
        if self.subscription["latest_invoice"] == id {
            self.subscription["pending_update"] = Value::Null;
            self.subscription["status"] = "active".into();
        }
    }

    fn status(&mut self, id: &str) -> String {
        self.invoice(id)["status"].as_str().unwrap().to_string()
    }

    fn subscription_with_payment_method(&self) -> Value {
        let mut attached: Value = serde_json::from_str(PAYMENT_METHOD).unwrap();
        let method = &mut attached["data"]["object"];
        method["type"] = self.pays_with.into();
        let mut subscription = self.subscription.clone();
        subscription["default_payment_method"] = method.clone();
        subscription
    }

    fn answer(&mut self, method: Method, uri: &Uri, form: Form) -> Value {
        let list = |data: Vec<Value>| json!({ "object": "list", "data": data, "has_more": false, "url": "/v1/list" });
        let path: Vec<&str> = uri.path().trim_start_matches("/v1/").split('/').collect();
        match (method, path.as_slice()) {
            (Method::GET, ["subscriptions"]) => list(vec![self.subscription.clone()]),
            (Method::GET, ["subscriptions", _]) => self.subscription_with_payment_method(),
            (Method::POST, ["subscriptions", _]) => {
                self.update(form);
                self.subscription.clone()
            }
            (Method::GET, ["invoices"]) => {
                let status = form.iter().find(|(key, _)| key == "status");
                let mut invoices = self.invoices.clone();
                invoices.retain(|i| status.is_none_or(|(_, status)| i["status"] == **status));
                list(invoices)
            }
            (Method::GET, ["invoices", id]) => self.invoice(id).clone(),
            (Method::POST, ["invoices", id, "void"]) => {
                self.void(id);
                self.invoice(id).clone()
            }
            (Method::POST, ["invoices", id, "pay"]) => {
                self.retried.push(id.to_string());
                self.pay(id);
                self.invoice(id).clone()
            }
            (Method::GET, ["prices", "search"]) => {
                let key = form.iter().find(|(key, _)| key == "query").unwrap();
                let mut price = self.subscription["items"]["data"][0]["price"].clone();
                price["id"] = key.1.split('"').nth(1).unwrap().into();
                json!({ "object": "search_result", "data": [price], "has_more": false, "next_page": null, "url": "/v1/prices/search" })
            }
            (Method::GET, ["quotes"]) => list(vec![]),
            (Method::GET, ["setup_intents", _]) => {
                let mut intent: Value = serde_json::from_str(SETUP_INTENT).unwrap();
                intent["customer"] = self.subscription["customer"].clone();
                intent
            }
            (Method::GET, ["customers", _, "payment_methods"]) => {
                let attached: Value = serde_json::from_str(PAYMENT_METHOD).unwrap();
                list(vec![attached["data"]["object"].clone()])
            }
            (_, ["customers", id]) => {
                json!({ "id": id, "object": "customer", "created": 1_790_000_000, "livemode": false })
            }
            (method, path) => panic!("the stand-in Stripe has no {method} {path:?}"),
        }
    }

    fn last_update(&self, key: &str) -> Option<&str> {
        let form = self.updates.last().unwrap();
        form.iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    }
}

fn restarts_term(form: &Form) -> bool {
    form.contains(&("billing_cycle_anchor".into(), "now".into()))
}

fn metadata_of(form: &Form) -> Value {
    form.iter()
        .filter_map(|(key, value)| {
            let key = key.strip_prefix("metadata[")?.strip_suffix(']')?;
            Some((key.to_string(), Value::from(value.clone())))
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

struct Setup {
    state: Arc<AppState>,
    billing: BillingService,
    stripe: Arc<Mutex<Stripe>>,
    org_id: Uuid,
    _db: TestDb,
}

/// An org on monthly Pro, with `prepare` applied to its Stripe side.
async fn org_on_pro(status: PlanStatus, prepare: impl Fn(&mut Stripe)) -> Setup {
    org_on_pro_in(test_state_with_email_dir(None).await, status, prepare).await
}

async fn org_on_pro_in(
    (state, db): (Arc<AppState>, TestDb),
    status: PlanStatus,
    prepare: impl Fn(&mut Stripe),
) -> Setup {
    let org_id = Uuid::new_v4();
    let mut org = checked_out_org(&state, org_id).await;
    org.base.plan = pro(MONTHLY);
    org.base.plan_status = Some(status);
    org.base.has_payment_method = true;
    let mut stripe = Stripe::new(org_id);
    stripe.subscription["customer"] = org.base.stripe_customer_id.clone().into();
    prepare(&mut stripe);
    save(&state, &mut org).await;

    let stripe = Arc::new(Mutex::new(stripe));
    let served = stripe.clone();
    let router = Router::new().fallback(move |method: Method, uri: Uri, body: Bytes| {
        let query = uri.query().unwrap_or_default();
        let form = [&body[..], query.as_bytes()]
            .into_iter()
            .flat_map(|encoded| url::form_urlencoded::parse(encoded).into_owned())
            .collect();
        let mut stripe = served.lock().unwrap();
        let is_update = method == Method::POST && uri.path().starts_with("/v1/subscriptions/");
        // "Trial end cannot be after billing_cycle_anchor", seen in a Stripe sandbox.
        let restarts_in_trial = stripe.is("status", "trialing") && restarts_term(&form);
        let answer = if is_update && (stripe.refuses_updates || restarts_in_trial) {
            let error =
                json!({ "error": { "type": "invalid_request_error", "message": "Refused" } });
            (StatusCode::BAD_REQUEST, error.to_string())
        } else {
            (
                StatusCode::OK,
                stripe.answer(method, &uri, form).to_string(),
            )
        };
        async move { answer }
    });
    let billing = billing_with(&state, router).await;
    Setup {
        state,
        billing,
        stripe,
        org_id,
        _db: db,
    }
}

/// An org on a Plus license whose air-gapped key runs for another 200 days.
async fn org_with_air_gapped_key(status: PlanStatus, prepare: impl Fn(&mut Stripe)) -> Setup {
    let license = get_self_hosted_plus_plan();
    let org = org_on_pro(status, |stripe| {
        stripe.sells(license);
        prepare(stripe);
    })
    .await;
    let mut row = reload(&org.state, org.org_id).await;
    row.base.plan = license;
    row.base.license_key_type = Some(LicenseKeyType::Offline);
    row.base.license_paid_through = Some(whole_seconds_from_now(200));
    save(&org.state, &mut row).await;
    org
}

impl Setup {
    async fn go_yearly(&self) -> Result<String, anyhow::Error> {
        self.change_to(pro(YEARLY)).await
    }

    async fn change_to(&self, plan: BillingPlan) -> Result<String, anyhow::Error> {
        self.billing
            .change_plan(self.org_id, plan, AuthenticatedEntity::System)
            .await
    }

    fn read(&self, id: &str) -> stripe_billing::Invoice {
        serde_json::from_value(self.stripe.lock().unwrap().invoice(id).clone()).unwrap()
    }

    /// The customer pays `id`, and Stripe reports it.
    async fn pay(&self, id: &str) {
        self.stripe.lock().unwrap().pay(id);
        self.report_paid(id).await;
    }

    async fn report_paid(&self, id: &str) {
        self.billing
            .handle_invoice_paid(self.read(id))
            .await
            .unwrap();
    }

    async fn report_subscription(&self) {
        let sub = self.stripe.lock().unwrap().subscription.clone();
        let now = crate::server::shared::clock::now().timestamp();
        self.billing
            .handle_subscription_update(serde_json::from_value(sub).unwrap(), false, now)
            .await
            .unwrap();
    }

    async fn plan(&self) -> (BillingPlan, Option<PlanStatus>) {
        let org = reload(&self.state, self.org_id).await;
        (org.base.plan, org.base.plan_status)
    }

    async fn renews_at(&self) -> Option<DateTime<Utc>> {
        reload(&self.state, self.org_id).await.base.next_renewal_at
    }

    async fn unpaid_from(&self) -> Option<DateTime<Utc>> {
        self.billing.license_unpaid_from(self.org_id).await.unwrap()
    }

    async fn add_sites(&self, count: u64) {
        for _ in 0..count {
            let sites = &self.state.services.site_service;
            sites
                .create(site(&self.org_id), AuthenticatedEntity::System)
                .await
                .unwrap();
        }
    }

    async fn send_counts(&self) {
        let org = reload(&self.state, self.org_id).await;
        self.billing.update_addon_prices(org).await.unwrap();
    }

    async fn save_a_new_card(&self) {
        let details = json!({
            "name": "Buyer",
            "address": { "line1": "1 Main St", "city": "Oakland", "postal_code": "94601", "country": "US" }
        });
        self.billing
            .finalize_payment_method(
                self.org_id,
                "seti_1".to_string(),
                serde_json::from_value(details).unwrap(),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
    }

    fn status(&self, id: &str) -> String {
        self.stripe.lock().unwrap().status(id)
    }
}

fn code(error: anyhow::Error) -> Option<ErrorCode> {
    error.downcast::<ApiError>().unwrap().error_code
}

/// The app shows the decline beside its own payment form. An agent has only the answer to go on.
#[tokio::test]
async fn an_agent_hears_that_a_declined_change_left_the_plan() {
    let cloud = test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        ..ServerConfig::default()
    })
    .await;
    let Setup {
        state,
        billing,
        org_id,
        _db,
        ..
    } = org_on_pro_in(cloud, PlanStatus::Active, |_| {}).await;
    billing.plans.set(get_purchasable_plans()).unwrap();
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    state.services.billing_service = Some(Arc::new(billing));
    let state = Arc::new(state);
    let owner = owner_of(&state, org_id).await;
    let level = UserOrgPermissions::Owner;
    let agent = mcp_key(&state, owner, org_id, level).await;
    let (_, app) = user_key_of(&state, owner, org_id, level, None).await;
    let addr = serve(&state).await;

    let setup = json!({ "key_type": "Online" });
    let preview = "/api/v1/servers/setup/preview";
    let (status, answer) = send(addr, Method::POST, preview, &agent, Some(&setup)).await;
    assert_eq!(status, 200, "{answer}");
    let change = &answer["data"];
    let agreed = json!({ "setup": setup, "change": change["name"] });
    let checkout = async |key: &str, body: Value| {
        send(
            addr,
            Method::POST,
            "/api/billing/checkout",
            key,
            Some(&body),
        )
        .await
    };

    let (status, answer) =
        checkout(&agent, json!({ "plan": change["plan"], "agreed": agreed })).await;
    assert_eq!(status, 402, "{answer}");
    let said = answer["error"].as_str().unwrap();
    assert!(said.contains("hasn't changed"), "{said}");
    // The declined change is dropped, so Billing has nothing to pay.
    assert!(said.contains("updates the payment method"), "{said}");
    assert!(!said.contains("pays"), "{said}");

    let (status, answer) = checkout(&app, json!({ "plan": change["plan"] })).await;
    assert_eq!(status, 402, "{answer}");
    let declined = ApiError::card_declined();
    assert_eq!(answer["error"], declined.message);
    assert_eq!(answer["code"], json!(declined.error_code.unwrap().code()));

    let org = reload(&state, org_id).await;
    assert_eq!(org.base.plan, pro(MONTHLY));
}

#[tokio::test]
async fn a_change_during_an_overdue_renewal_is_charged_in_full_with_the_sites_of_now() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| stripe.overdue()).await;
    let included = pro(YEARLY).config().included_sites.unwrap();
    org.add_sites(included + 1).await;

    org.go_yearly().await.unwrap_err();
    let stripe = org.stripe.lock().unwrap();
    assert_eq!(stripe.last_update("proration_behavior"), Some("none"));
    assert_eq!(stripe.last_update("billing_cycle_anchor"), Some("now"));
    let price = pro(YEARLY).stripe_site_addon_price_lookup_key();
    assert_eq!(stripe.last_update("items[1][price]"), price.as_deref());
    assert_eq!(stripe.last_update("items[1][quantity]"), Some("1"));
}

#[tokio::test]
async fn paying_the_change_voids_the_renewal_it_replaces() {
    for card_works in [true, false] {
        let org = org_on_pro(PlanStatus::PastDue, |stripe| {
            stripe.overdue();
            stripe.card_works = card_works;
        })
        .await;
        assert_eq!(org.go_yearly().await.is_ok(), card_works);
        assert_eq!(org.status(RENEWAL), "open");

        if card_works {
            org.report_paid(CHANGE).await;
        } else {
            org.pay(CHANGE).await;
        }
        assert_eq!(org.status(RENEWAL), "void");
        org.report_subscription().await;
        assert_eq!(org.plan().await, (pro(YEARLY), Some(PlanStatus::Active)));

        // A second delivery finds nothing left to void.
        org.report_paid(CHANGE).await;
        let stripe = org.stripe.lock().unwrap();
        let left = &stripe.subscription["metadata"]["scanopy_replaced_invoices"];
        assert!(left.is_null(), "{left}");
    }
}

/// Until `invoice.paid` is handled, the replaced renewal is still open in Stripe.
#[tokio::test]
async fn a_second_change_is_prorated_once_the_first_replaced_the_renewal() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| {
        stripe.overdue();
        stripe.card_works = true;
    })
    .await;
    let (first, second) = tokio::join!(org.go_yearly(), org.go_yearly());
    first.unwrap();
    second.unwrap();

    {
        let stripe = org.stripe.lock().unwrap();
        let sent = |update: &Form, key: &str| {
            let value = update.iter().find(|(k, _)| k == key);
            value.map(|(_, value)| value.clone())
        };
        let terms: Vec<_> = stripe
            .updates
            .iter()
            .map(|update| {
                (
                    sent(update, "proration_behavior").unwrap(),
                    sent(update, "billing_cycle_anchor"),
                )
            })
            .collect();
        assert_eq!(
            terms,
            [
                ("none".to_string(), Some("now".to_string())),
                ("always_invoice".to_string(), None)
            ]
        );
    }
    org.report_paid(CHANGE).await;
    assert_eq!(org.status(RENEWAL), "void");
}

#[tokio::test]
async fn a_replaced_renewal_is_voided_while_the_next_change_waits() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| {
        stripe.overdue();
        stripe.card_works = true;
    })
    .await;
    org.go_yearly().await.unwrap();
    org.stripe.lock().unwrap().card_works = false;
    org.go_yearly().await.unwrap_err();

    org.report_paid(CHANGE).await;
    assert_eq!(org.status(RENEWAL), "void");
    assert_eq!(org.status(NEXT_CHANGE), "open");
    org.pay(NEXT_CHANGE).await;
    let stripe = org.stripe.lock().unwrap();
    let left = &stripe.subscription["metadata"]["scanopy_replaced_invoices"];
    assert!(left.is_null(), "{left}");
}

#[tokio::test]
async fn a_change_paid_after_the_subscription_ended_is_logged() {
    let org = org_on_pro(PlanStatus::Active, |_| {}).await;
    org.go_yearly().await.unwrap_err();
    org.stripe.lock().unwrap().subscription["status"] = "canceled".into();

    let ((), log) = logged(tracing::Level::ERROR, org.report_paid(CHANGE)).await;
    for named in [CHANGE, &org.org_id.to_string()] {
        assert!(log.contains(named), "{named}: {log}");
    }
}

/// A failed card retry or a new card can reach the renewal before `invoice.paid` is handled.
#[tokio::test]
async fn a_replaced_renewal_is_not_owed_while_it_is_still_open() {
    let org = org_on_pro(PlanStatus::Active, |stripe| {
        stripe.overdue();
        stripe.sell_plus(RENEWAL);
        stripe.card_works = true;
    })
    .await;
    assert!(org.unpaid_from().await.is_some());
    org.go_yearly().await.unwrap();
    org.report_subscription().await;
    assert_eq!(org.status(RENEWAL), "open");

    org.billing
        .handle_invoice_payment_failed(org.read(RENEWAL))
        .await
        .unwrap();
    assert_eq!(org.plan().await, (pro(YEARLY), Some(PlanStatus::Active)));
    assert!(org.unpaid_from().await.is_none());
    org.stripe.lock().unwrap().subscription["status"] = "past_due".into();
    org.save_a_new_card().await;
    assert!(org.stripe.lock().unwrap().retried.is_empty());
}

/// `report_paid` fails when the event would be sent again.
#[tokio::test]
async fn a_payment_is_recorded_when_stripe_refuses_the_new_counts() {
    let org = org_on_pro(PlanStatus::PastDue, |_| {}).await;
    let included = pro(YEARLY).config().included_sites.unwrap();
    org.go_yearly().await.unwrap_err();
    org.add_sites(included + 1).await;
    {
        let mut stripe = org.stripe.lock().unwrap();
        stripe.sell_plus(CHANGE);
        stripe.refuses_updates = true;
    }

    let ((), log) = logged(tracing::Level::ERROR, org.pay(CHANGE)).await;
    for named in [org.org_id.to_string(), format!("Some({})", included + 1)] {
        assert!(log.contains(&named), "{named}: {log}");
    }
    let paid_through = BillingInvoice::from(&org.read(CHANGE)).license_paid_through();
    assert!(paid_through.is_some());
    let row = reload(&org.state, org.org_id).await;
    assert_eq!(row.base.license_paid_through, paid_through);
    assert_eq!(row.base.plan_status, Some(PlanStatus::Active));
}

#[tokio::test]
async fn paying_the_renewal_drops_the_change_that_would_replace_it() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| stripe.overdue()).await;
    org.go_yearly().await.unwrap_err();

    org.pay(RENEWAL).await;
    assert_eq!(org.status(CHANGE), "void");
    org.report_subscription().await;
    assert_eq!(org.plan().await, (pro(MONTHLY), Some(PlanStatus::Active)));
}

#[tokio::test]
async fn a_renewal_paid_together_with_the_change_is_kept_and_logged() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| stripe.overdue()).await;
    org.go_yearly().await.unwrap_err();

    org.stripe.lock().unwrap().pay(RENEWAL);
    let ((), log) = logged(tracing::Level::ERROR, org.pay(CHANGE)).await;
    for named in [RENEWAL, CHANGE, &org.org_id.to_string()] {
        assert!(log.contains(named), "{named}: {log}");
    }
    org.report_paid(RENEWAL).await;
    assert_eq!(org.status(RENEWAL), "paid");
    assert_eq!(org.status(CHANGE), "paid");
}

#[tokio::test]
async fn an_unpaid_earlier_change_is_paid_before_the_next_one() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| {
        stripe.add_invoice(EARLIER_CHANGE, "subscription_update", "open");
        stripe.overdue();
    })
    .await;

    let Some(ErrorCode::BillingPaymentUnfinished { url }) =
        code(org.go_yearly().await.unwrap_err())
    else {
        panic!("the change was not refused with a payment page");
    };
    assert_eq!(url, format!("{PAY_PAGE}{EARLIER_CHANGE}"));
    assert!(org.stripe.lock().unwrap().updates.is_empty());
}

#[tokio::test]
async fn a_new_site_reaches_stripe_once_the_waiting_change_is_over() {
    for is_paid in [true, false] {
        let org = org_on_pro(PlanStatus::Active, |_| {}).await;
        let included = pro(YEARLY).config().included_sites.unwrap();
        org.go_yearly().await.unwrap_err();
        org.add_sites(included + 1).await;

        org.send_counts().await;
        assert_eq!(org.status(CHANGE), "open");
        assert_eq!(org.stripe.lock().unwrap().updates.len(), 1);

        if is_paid {
            org.pay(CHANGE).await;
        } else {
            org.stripe.lock().unwrap().void(CHANGE);
            org.billing
                .handle_invoice_voided(org.read(CHANGE))
                .await
                .unwrap();
        }
        let plan = pro(if is_paid { YEARLY } else { MONTHLY });
        let stripe = org.stripe.lock().unwrap();
        let price = plan.stripe_site_addon_price_lookup_key();
        assert_eq!(stripe.last_update("items[0][price]"), price.as_deref());
        assert_eq!(stripe.last_update("items[0][quantity]"), Some("1"));
        assert_eq!(stripe.last_update("payment_behavior"), None);
    }
}

/// Stripe holds no change back for a bank debit.
#[tokio::test]
async fn a_change_by_bank_debit_applies_at_once_unless_a_renewal_is_overdue() {
    let by_debit = |stripe: &mut Stripe| stripe.pays_with = "us_bank_account";
    let org = org_on_pro(PlanStatus::Active, by_debit).await;
    org.go_yearly().await.unwrap();
    let update = org.stripe.lock().unwrap().updates[0].clone();
    assert!(!update.iter().any(|(key, _)| key == "payment_behavior"));

    let org = org_on_pro(PlanStatus::PastDue, |stripe| {
        by_debit(stripe);
        stripe.overdue();
    })
    .await;
    let error = code(org.go_yearly().await.unwrap_err());
    let renewal = format!("{PAY_PAGE}{RENEWAL}");
    assert!(
        matches!(&error, Some(ErrorCode::BillingPaymentUnfinished { url }) if *url == renewal),
        "{error:?}"
    );
    assert!(org.stripe.lock().unwrap().updates.is_empty());
}

#[tokio::test]
async fn a_renewal_whose_debit_is_processing_is_not_overdue() {
    for pays_with in ["us_bank_account", "card"] {
        let org = org_on_pro(PlanStatus::Active, |stripe| {
            stripe.pays_with = pays_with;
            stripe.card_works = true;
            stripe.add_invoice(RENEWAL, "subscription_cycle", "open");
            let payment = &mut stripe.invoice(RENEWAL)["payments"]["data"][0]["payment"];
            payment["payment_intent"]["status"] = "processing".into();
        })
        .await;

        org.go_yearly().await.unwrap();
        let stripe = org.stripe.lock().unwrap();
        let proration = stripe.last_update("proration_behavior");
        assert_eq!(proration, Some("always_invoice"), "{pays_with}");
        assert_eq!(
            stripe.last_update("metadata[scanopy_replaced_invoices]"),
            Some("")
        );
    }
}

#[tokio::test]
async fn a_new_card_is_charged_for_the_overdue_renewal_only() {
    let org = org_on_pro(PlanStatus::PastDue, |stripe| stripe.overdue()).await;
    org.go_yearly().await.unwrap_err();
    org.stripe.lock().unwrap().subscription["status"] = "past_due".into();

    org.save_a_new_card().await;
    assert_eq!(org.stripe.lock().unwrap().retried, [RENEWAL]);
}

#[tokio::test]
async fn a_waiting_license_change_leaves_the_paid_license_as_it_is() {
    for reason in ["subscription_update", "subscription_cycle"] {
        let is_change = reason == "subscription_update";
        let org = org_on_pro(PlanStatus::Active, |stripe| {
            let id = if is_change { CHANGE } else { RENEWAL };
            stripe.add_invoice(id, reason, "open");
            stripe.sell_plus(id);
            if is_change {
                stripe.subscription["pending_update"] = json!({ "expires_at": 1_900_000_000 });
            }
        })
        .await;

        let unpaid_from = org.unpaid_from().await;
        assert_eq!(unpaid_from.is_none(), is_change, "{reason}");

        // The Billing tab offers to pay only what the org owes.
        let mut row = reload(&org.state, org.org_id).await;
        row.base.plan = get_self_hosted_standard_plan();
        save(&org.state, &mut row).await;
        let billing = org.billing.invoice_billing_status(org.org_id).await;
        let open_invoice = billing.unwrap().open_invoice;
        assert_eq!(open_invoice.is_none(), is_change, "{reason}");
        if !is_change {
            continue;
        }

        // The server's next check-in still says Standard. A buyer on Plus, who changes the billing
        // period, still gets an air-gapped key.
        let paid_through = whole_seconds_from_now(30);
        row.base.license_paid_through = Some(paid_through);
        save(&org.state, &mut row).await;
        let issuer = org.state.license_issuer.clone().unwrap();
        let now = crate::server::shared::clock::now();
        let online = issuer.mint_online_key(&row, now).unwrap();
        let entitlement = request_entitlement(&org.state, online).await.unwrap();
        row.base.plan = get_self_hosted_plus_plan();
        let air_gapped = issuer.mint_offline_key(&row, now, unpaid_from).unwrap();
        for (key, plan) in [
            (entitlement, LicensePlan::Standard),
            (air_gapped, LicensePlan::Plus),
        ] {
            let LicenseStatus::Valid(claims) =
                LicenseKey::new(key).validate_with(&test_decoding_key())
            else {
                panic!("the key is not valid");
            };
            assert_eq!(claims.plan, Some(plan));
            assert_eq!(claims.paid_through, Some(paid_through.timestamp()));
        }
    }
}

/// Stripe refuses to hold a change back for a sent invoice, and a trial charges nothing.
#[tokio::test]
async fn a_change_with_nothing_to_charge_now_is_not_held_back() {
    for (key, value, status) in [
        ("status", "trialing", PlanStatus::Trialing),
        ("collection_method", "send_invoice", PlanStatus::Active),
    ] {
        let org = org_on_pro(status, |stripe| stripe.subscription[key] = value.into()).await;
        org.go_yearly().await.unwrap();
        let stripe = org.stripe.lock().unwrap();
        assert_eq!(stripe.last_update("payment_behavior"), None, "{value}");
    }
}

/// The change credits the rest of the year, which ends after the month it charges for. Stripe sends
/// the payment and the subscription update in either order.
#[tokio::test]
async fn a_change_from_yearly_to_monthly_renews_in_a_month() {
    let [month_end, next_month_end, year_end] = [30, 60, 364].map(whole_seconds_from_now);
    for is_payment_first in [true, false] {
        let org = org_on_pro(PlanStatus::Active, |stripe| {
            stripe.subscription["items"]["data"][0]["current_period_end"] =
                month_end.timestamp().into();
            stripe.add_invoice(CHANGE, "subscription_update", "paid");
            stripe.bill(CHANGE, &[(-95_737, year_end), (9_677, month_end)]);
            stripe.add_invoice(RENEWAL, "subscription_cycle", "paid");
            stripe.bill(RENEWAL, &[(9_999, next_month_end)]);
        })
        .await;
        let mut row = reload(&org.state, org.org_id).await;
        row.base.plan = pro(YEARLY);
        row.base.next_renewal_at = Some(year_end);
        save(&org.state, &mut row).await;

        if is_payment_first {
            org.report_paid(CHANGE).await;
            org.report_subscription().await;
        } else {
            org.report_subscription().await;
            org.report_paid(CHANGE).await;
        }
        assert_eq!(org.plan().await.0, pro(MONTHLY));
        assert_eq!(
            org.renews_at().await,
            Some(month_end),
            "payment first: {is_payment_first}"
        );

        org.report_paid(RENEWAL).await;
        assert_eq!(org.renews_at().await, Some(next_month_end));
    }
}

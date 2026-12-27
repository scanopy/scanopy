//! The plan picker's one routing rule (`BillingService::choose_plan`) and the customer every
//! route creates, against a stand-in Stripe that records what it receives. Cloud and license
//! buyers follow the same rule; the only difference kept is that a cloud trial needs a card.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Method, StatusCode, Uri};
use email_address::EmailAddress;
use serde_json::{Value, json};
use uuid::Uuid;

use super::self_hosted_licensing::{reload, test_state_with_email_dir};
use super::stripe_webhooks::{STRIPE_OUTAGE, billing_with, subscription_for};
use super::{organization, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_free_plan, get_purchasable_plans, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::api::InvoiceBillingMode;
use crate::server::billing::types::base::{BillingPlan, PlanStatus};
use crate::server::config::AppState;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::metadata::HasId;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const CUSTOMER_ID: &str = "cus_PlanChoice";
const PAYMENT_METHOD: &str =
    include_str!("../server/billing/service/fixtures/payment_method_attached.dahlia.json");
const SETUP_INTENT: &str =
    include_str!("../server/billing/service/fixtures/setup_intent_succeeded.dahlia.json");
const INVOICE: &str = include_str!("../server/billing/service/fixtures/invoice.dahlia.json");

/// One request the stand-in received: method, path, and the form fields of its body.
#[derive(Debug, Clone)]
struct Received {
    method: Method,
    path: String,
    form: Vec<(String, String)>,
}

impl Received {
    fn field(&self, key: &str) -> Option<&str> {
        self.form
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// What the stand-in Stripe holds for one org.
#[derive(Clone)]
struct Account {
    org_id: Uuid,
    /// A card is on the customer.
    has_card: bool,
    /// The org's live subscription, listed for the customer: its plan and Stripe status.
    live: Option<(BillingPlan, &'static str)>,
    /// The plan of the customer's open quote, if one is out.
    quote: Option<BillingPlan>,
    /// Fields to set, by path: on `/subscription`, on `/customer`, and on `/moved`, the
    /// subscription once its plan has changed. From then on, `/outage` is an invoice Stripe does not
    /// return.
    with: Vec<(&'static str, Value)>,
}

impl Account {
    /// `object` with the fields set for it under `root`.
    fn set(&self, root: &str, mut object: Value) -> Value {
        for (path, value) in &self.with {
            if let Some((parent, field)) = path
                .strip_prefix(root)
                .and_then(|path| path.rsplit_once('/'))
            {
                object.pointer_mut(parent).unwrap()[field] = value.clone();
            }
        }
        object
    }
}

type Log = Arc<Mutex<Vec<Received>>>;

fn list(data: Vec<Value>) -> String {
    json!({"object": "list", "data": data, "has_more": false, "url": "/v1/list"}).to_string()
}

/// The recorded subscription for the account's org, as `status` on `plan`.
fn subscription(org_id: Uuid, plan: BillingPlan, status: &str) -> Value {
    let mut sub: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    let now = crate::server::shared::clock::now();
    sub["customer"] = CUSTOMER_ID.into();
    sub["metadata"]["plan"] = serde_json::to_string(&plan).unwrap().into();
    sub["status"] = status.into();
    sub["trial_start"] = now.timestamp().into();
    let trial_days = i64::from(plan.current_trial_days());
    sub["trial_end"] = (now + chrono::Duration::days(trial_days))
        .timestamp()
        .into();
    sub
}

/// The renewal invoice of the org's subscription, as `status`.
fn open_invoice(org_id: Uuid, status: &str) -> Value {
    let sub: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
    invoice["customer"] = CUSTOMER_ID.into();
    invoice["status"] = status.into();
    invoice["parent"]["subscription_details"]["subscription"] = sub["id"].clone();
    invoice
}

/// A send-invoice quote for `plan`, as `status`.
pub(super) fn quote(id: &str, plan: BillingPlan, status: &str) -> Value {
    let now = crate::server::shared::clock::now().timestamp();
    json!({
        "id": id, "object": "quote", "status": status, "livemode": false,
        "amount_subtotal": 600_000, "amount_total": 600_000, "currency": "usd",
        "customer": CUSTOMER_ID, "created": now, "expires_at": now + 30 * 86_400,
        "number": format!("QT-{id}"), "collection_method": "send_invoice",
        "automatic_tax": {"enabled": false},
        "computed": {"upfront": {
            "amount_subtotal": 600_000, "amount_total": 600_000,
            "total_details": {"amount_discount": 0, "amount_tax": 0}
        }},
        "discounts": [], "metadata": {},
        "invoice_settings": {"days_until_due": 30, "issuer": {"type": "self"}},
        "status_transitions": {},
        "subscription_data": {"billing_mode": {"type": "classic"}, "metadata": {"plan": serde_json::to_string(&plan).unwrap()}},
        "total_details": {"amount_discount": 0, "amount_tax": 0}
    })
}

fn plan_of(form: &[(String, String)]) -> Option<BillingPlan> {
    form.iter()
        .find(|(k, _)| k == "metadata[plan]")
        .and_then(|(_, v)| serde_json::from_str(v).ok())
}

/// A stand-in Stripe serving `account`, recording every request into `log`.
fn stand_in(account: Account, log: Log) -> Router {
    Router::new().fallback(move |method: Method, uri: Uri, body: Bytes| {
        let account = account.clone();
        let log = log.clone();
        async move {
            // Body fields, and the query string's for a GET.
            let form: Vec<(String, String)> = url::form_urlencoded::parse(&body)
                .chain(url::form_urlencoded::parse(
                    uri.query().unwrap_or_default().as_bytes(),
                ))
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let path = uri.path().to_string();
            log.lock().unwrap().push(Received {
                method: method.clone(),
                path: path.clone(),
                form: form.clone(),
            });
            let fallback_plan = account
                .live
                .map(|(plan, _)| plan)
                .unwrap_or_else(get_self_hosted_standard_plan);
            let sub = |plan: BillingPlan, status: &str| {
                subscription(account.org_id, plan, status).to_string()
            };
            let customer = json!({
                "id": CUSTOMER_ID, "object": "customer", "created": 1_790_000_000, "livemode": false
            });
            let customer = account.set("/customer", customer).to_string();
            let has_moved = log
                .lock()
                .unwrap()
                .iter()
                .any(|r| r.method == Method::POST && r.path.starts_with("/v1/subscriptions/"));
            let live = account.live.map(|(plan, status)| {
                let sub = subscription(account.org_id, plan, status);
                let sub = account.set("/subscription", sub);
                if has_moved {
                    account.set("/moved", sub)
                } else {
                    sub
                }
            });
            let body = match (method.as_str(), path.as_str()) {
                ("GET", "/v1/customers/search") => json!({
                    "object": "search_result", "data": [], "has_more": false,
                    "next_page": null, "url": "/v1/customers/search"
                })
                .to_string(),
                ("GET", "/v1/customers") => list(vec![]),
                ("POST", "/v1/customers") => customer,
                ("POST", p) if p.starts_with("/v1/customers/") => customer,
                ("GET", p)
                    if p.starts_with("/v1/customers/")
                        && !p.ends_with("/payment_methods")
                        && !p.ends_with("/tax_ids") =>
                {
                    customer
                }
                ("GET", p) if p.ends_with("/payment_methods") => {
                    let cards = if account.has_card {
                        let event: Value = serde_json::from_str(PAYMENT_METHOD).unwrap();
                        vec![event["data"]["object"].clone()]
                    } else {
                        vec![]
                    };
                    list(cards)
                }
                ("GET", p) if p.ends_with("/tax_ids") => list(vec![]),
                ("GET", "/v1/prices/search") => {
                    let price = subscription(account.org_id, fallback_plan, "active")["items"]
                        ["data"][0]["price"]
                        .clone();
                    json!({
                        "object": "search_result", "data": [price], "has_more": false,
                        "next_page": null, "url": "/v1/prices/search"
                    })
                    .to_string()
                }
                ("GET", "/v1/subscriptions") => list(live.into_iter().collect()),
                ("GET", p) if p.starts_with("/v1/setup_intents/") => {
                    let mut intent: Value = serde_json::from_str(SETUP_INTENT).unwrap();
                    intent["customer"] = CUSTOMER_ID.into();
                    intent.to_string()
                }
                // The live subscription's one open invoice: the renewal that failed. No invoice in
                // any other status.
                ("GET", "/v1/invoices") => {
                    let status = form
                        .iter()
                        .find(|(k, _)| k == "status")
                        .map(|(_, v)| v.as_str());
                    if status.is_none_or(|status| status == "open") {
                        list(vec![open_invoice(account.org_id, "open")])
                    } else {
                        list(vec![])
                    }
                }
                ("GET", p)
                    if p.starts_with("/v1/invoices/")
                        && !(has_moved
                            && account.with.iter().any(|(path, _)| *path == "/outage")) =>
                {
                    open_invoice(account.org_id, "open").to_string()
                }
                ("POST", p) if p.starts_with("/v1/invoices/") && p.ends_with("/pay") => {
                    open_invoice(account.org_id, "paid").to_string()
                }
                ("POST", "/v1/subscriptions") => {
                    let status = if form.iter().any(|(k, _)| k == "trial_period_days") {
                        "trialing"
                    } else {
                        "active"
                    };
                    sub(plan_of(&form).unwrap_or(fallback_plan), status)
                }
                ("GET", "/v1/quotes") => list(
                    account
                        .quote
                        .map(|plan| vec![quote("qt_open", plan, "open")])
                        .unwrap_or_default(),
                ),
                ("POST", "/v1/quotes") => {
                    let plan = form
                        .iter()
                        .find(|(k, _)| k == "subscription_data[metadata][plan]")
                        .and_then(|(_, v)| serde_json::from_str(v).ok())
                        .unwrap_or(fallback_plan);
                    quote("qt_new", plan, "draft").to_string()
                }
                ("POST", p) if p.starts_with("/v1/quotes/") && p.ends_with("/finalize") => {
                    quote("qt_new", fallback_plan, "open").to_string()
                }
                ("POST", p) if p.starts_with("/v1/quotes/") && p.ends_with("/cancel") => {
                    quote("qt_open", fallback_plan, "canceled").to_string()
                }
                (_, p) if p.starts_with("/v1/subscriptions/") => {
                    sub(plan_of(&form).unwrap_or(fallback_plan), "trialing")
                }
                _ => return (StatusCode::NOT_FOUND, STRIPE_OUTAGE.to_string()),
            };
            (StatusCode::OK, body)
        }
    })
}

/// An org with an owner, shaped by `shape`, and billing against a stand-in serving `account`.
async fn org_on_stand_in(
    state: &AppState,
    account: Account,
    shape: impl Fn(&mut Organization),
) -> (BillingService, Organization, Log) {
    let log = Log::default();
    let billing = billing_with(state, stand_in(account.clone(), log.clone())).await;

    let mut org = organization();
    org.id = account.org_id;
    org.base.name = "Lone Oak Networks".to_string();
    shape(&mut org);
    let org = state
        .services
        .organization_service
        .create(org, AuthenticatedEntity::System)
        .await
        .unwrap();
    let mut owner = user(&org.id);
    owner.base.email = EmailAddress::new_unchecked(owner_email(org.id));
    owner.base.permissions = UserOrgPermissions::Owner;
    owner.base.email_verified = true;
    state
        .services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    // `create` leaves billing fields to their own writers; set them as the test needs.
    let mut stored = reload(state, org.id).await;
    shape(&mut stored);
    let org = state
        .services
        .organization_service
        .update(
            &mut stored,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    (billing, org, log)
}

/// The owner's address for the org; unique, since an address belongs to one user.
fn owner_email(org_id: Uuid) -> String {
    format!("owner-{org_id}@example.test")
}

pub(crate) fn pro() -> BillingPlan {
    get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)))
        .unwrap()
}

fn requests(log: &Log, method: Method, path: &str) -> Vec<Received> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == method && r.path == path)
        .cloned()
        .collect()
}

fn created_subscriptions(log: &Log) -> Vec<Received> {
    requests(log, Method::POST, "/v1/subscriptions")
}

fn no_hosted_page_requested(log: &Log) -> bool {
    !log.lock()
        .unwrap()
        .iter()
        .any(|r| r.path.starts_with("/v1/checkout") || r.path.starts_with("/v1/billing_portal"))
}

/// The license route (first key) and the cloud route (card dialog) both create the customer
/// with the org's name, the owner's email and the org id, and record it on the org row.
#[tokio::test]
async fn every_route_creates_the_customer_with_the_org_name_email_and_id() {
    let (state, _db) = test_state_with_email_dir(None).await;

    let license = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: None,
        quote: None,
        with: vec![],
    };
    let (billing, org, log) = org_on_stand_in(&state, license.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
    })
    .await;
    billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap();
    let license_create = requests(&log, Method::POST, "/v1/customers");

    let cloud = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: None,
        quote: None,
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, cloud.clone(), |org| {
        org.base.plan = get_free_plan();
    })
    .await;
    let details = serde_json::from_value(json!({
        "name": "Lone Oak Networks LLC",
        "address": {"line1": "1 Main St", "city": "Austin", "postal_code": "78701", "country": "US"}
    }))
    .unwrap();
    billing
        .save_card_billing_details(cloud.org_id, details, AuthenticatedEntity::System)
        .await
        .unwrap();
    let cloud_create = requests(&log, Method::POST, "/v1/customers");

    for (create, org_id) in [
        (license_create, license.org_id),
        (cloud_create, cloud.org_id),
    ] {
        assert_eq!(create.len(), 1, "{create:?}");
        let create = &create[0];
        assert_eq!(create.field("name"), Some("Lone Oak Networks"));
        assert_eq!(create.field("email"), Some(owner_email(org_id).as_str()));
        assert_eq!(
            create.field("metadata[organization_id]"),
            Some(org_id.to_string().as_str())
        );
        assert_eq!(
            reload(&state, org_id)
                .await
                .base
                .stripe_customer_id
                .as_deref(),
            Some(CUSTOMER_ID)
        );
    }
}

/// A trial with a cancellation scheduled is still a trial: picking another plan changes the
/// subscription in place, keeps the trial and clears the cancellation. It used to open a
/// second subscription through Checkout.
#[tokio::test]
async fn a_trial_with_a_scheduled_cancellation_changes_plan_in_place() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let account = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: Some((get_self_hosted_standard_plan(), "trialing")),
        quote: None,
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, account.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
        org.base.plan_status = Some(PlanStatus::PendingCancellation);
        org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        org.base.trial_end_date =
            Some(crate::server::shared::clock::now() + chrono::Duration::days(10));
    })
    .await;

    billing
        .choose_plan(
            account.org_id,
            get_self_hosted_plus_plan(),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    assert!(created_subscriptions(&log).is_empty());
    let updates: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == Method::POST && r.path.starts_with("/v1/subscriptions/"))
        .cloned()
        .collect();
    assert_eq!(updates.len(), 1, "{updates:?}");
    assert_eq!(updates[0].field("cancel_at_period_end"), Some("false"));
    assert_eq!(plan_of(&updates[0].form), Some(get_self_hosted_plus_plan()));
    assert!(no_hosted_page_requested(&log));
}

/// A plan, and how an org on it lapsed.
type LapsedOrg = (BillingPlan, fn(&mut Organization));

/// With no trial available and no way to pay, the picker is refused and Stripe is asked to
/// create nothing, for a license org that lapsed and for a cloud org that lapsed to Free.
#[tokio::test]
async fn an_org_with_no_way_to_pay_is_refused_and_nothing_is_created() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let lapsed: [LapsedOrg; 2] = [
        (get_self_hosted_standard_plan(), |org| {
            org.base.plan = get_self_hosted_standard_plan();
            org.base.plan_status = Some(PlanStatus::Cancelled);
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        }),
        (pro(), |org| {
            org.base.plan = get_free_plan();
            org.base.last_downgrade_from_plan = Some(get_self_hosted_standard_plan());
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        }),
    ];

    for (target, shape) in lapsed {
        let account = Account {
            org_id: Uuid::new_v4(),
            has_card: false,
            live: None,
            quote: None,
            with: vec![],
        };
        let (billing, _, log) = org_on_stand_in(&state, account.clone(), shape).await;

        let error = billing
            .choose_plan(account.org_id, target, AuthenticatedEntity::System)
            .await
            .unwrap_err();

        assert!(error.to_string().contains("payment method"), "{error}");
        assert!(created_subscriptions(&log).is_empty());
        assert!(no_hosted_page_requested(&log));
    }
}

/// An org that held a paid plan gets no second trial on either ladder: with a card, it gets
/// a paid subscription straight away.
#[tokio::test]
async fn an_org_that_paid_before_gets_a_paid_subscription_and_no_trial() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let lapsed: [LapsedOrg; 2] = [
        (get_self_hosted_standard_plan(), |org| {
            org.base.plan = get_self_hosted_standard_plan();
            org.base.plan_status = Some(PlanStatus::Cancelled);
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        }),
        (pro(), |org| {
            org.base.plan = get_free_plan();
            org.base.last_downgrade_from_plan = Some(get_self_hosted_standard_plan());
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        }),
    ];

    for (target, shape) in lapsed {
        let account = Account {
            org_id: Uuid::new_v4(),
            has_card: true,
            live: None,
            quote: None,
            with: vec![],
        };
        let (billing, _, log) = org_on_stand_in(&state, account.clone(), shape).await;

        billing
            .choose_plan(account.org_id, target, AuthenticatedEntity::System)
            .await
            .unwrap();

        let created = created_subscriptions(&log);
        assert_eq!(created.len(), 1, "{created:?}");
        assert_eq!(created[0].field("trial_period_days"), None);
        assert_eq!(plan_of(&created[0].form), Some(target));
        assert!(no_hosted_page_requested(&log));
    }
}

/// A license signup trials from the picker with no card, and the trial lands on the org row.
/// A new cloud org is refused until a card is on file, since its trial converts on it.
#[tokio::test]
async fn a_license_trial_needs_no_card_and_a_cloud_trial_does() {
    let (state, _db) = test_state_with_email_dir(None).await;

    let license = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: None,
        quote: None,
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, license.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
    })
    .await;
    billing
        .choose_plan(
            license.org_id,
            get_self_hosted_standard_plan(),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    let created = created_subscriptions(&log);
    assert_eq!(created.len(), 1, "{created:?}");
    assert!(created[0].field("trial_period_days").is_some());
    let org = reload(&state, license.org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Trialing));
    assert!(org.base.trial_end_date.is_some());

    let cloud = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: None,
        quote: None,
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, cloud.clone(), |org| {
        org.base.plan = get_free_plan();
    })
    .await;
    let error = billing
        .choose_plan(cloud.org_id, pro(), AuthenticatedEntity::System)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("payment method"), "{error}");
    assert!(created_subscriptions(&log).is_empty());
    assert_eq!(reload(&state, cloud.org_id).await.base.plan_status, None);
}

/// Saving a card on a past-due subscription asks Stripe to retry its open invoice now, on the
/// default payment method, rather than charging the new card directly or waiting for Stripe's
/// next scheduled retry. A subscription in good standing has nothing to retry.
#[tokio::test]
async fn saving_a_card_retries_a_past_due_invoice_now() {
    let (state, _db) = test_state_with_email_dir(None).await;

    for (status, retried) in [("past_due", true), ("active", false)] {
        let account = Account {
            org_id: Uuid::new_v4(),
            has_card: true,
            live: Some((pro(), status)),
            quote: None,
            with: vec![],
        };
        let (billing, _, log) = org_on_stand_in(&state, account.clone(), |org| {
            org.base.plan = pro();
            org.base.plan_status = Some(PlanStatus::Active);
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        })
        .await;
        let details = serde_json::from_value(json!({
            "name": "Lone Oak Networks LLC",
            "address": {"line1": "1 Main St", "city": "Austin", "postal_code": "78701", "country": "US"}
        }))
        .unwrap();

        billing
            .finalize_payment_method(
                account.org_id,
                "seti_PlanChoice".to_string(),
                details,
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();

        let paid: Vec<_> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::POST && r.path.ends_with("/pay"))
            .cloned()
            .collect();
        if retried {
            let invoices = requests(&log, Method::GET, "/v1/invoices");
            assert_eq!(invoices.len(), 1, "{invoices:?}");
            assert_eq!(invoices[0].field("status"), Some("open"));
            let sub: Value = serde_json::from_str(&subscription_for(account.org_id)).unwrap();
            assert_eq!(invoices[0].field("subscription"), sub["id"].as_str());
            assert_eq!(paid.len(), 1, "{paid:?}");
            assert_eq!(
                paid[0].field("payment_method"),
                None,
                "a retry, not a direct charge"
            );
        } else {
            assert!(paid.is_empty(), "{paid:?}");
        }
    }
}

/// An org that never subscribed and asks to be invoiced is Active as soon as the invoice is
/// sent, not when the webhook lands. Until then it had no status, so a license key requested in
/// between started a trial, and the trial's own update cancelled the invoiced subscription as a
/// duplicate.
#[tokio::test]
async fn invoice_billing_sets_the_status_before_a_key_can_start_a_trial() {
    let (state, _db) = test_state_with_email_dir(None).await;

    let account = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: None,
        quote: None,
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, account.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
    })
    .await;
    let details = serde_json::from_value(json!({
        "entity_name": "Lone Oak Networks LLC",
        "billing_email": "ap@example.com",
        "address": {"line1": "1 Main St", "city": "Austin", "postal_code": "78701", "country": "US"}
    }))
    .unwrap();
    billing
        .set_up_invoice_billing(
            account.org_id,
            details,
            InvoiceBillingMode::SendInvoice,
            None,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let org = reload(&state, account.org_id).await;
    assert_eq!(org.base.plan_status, Some(PlanStatus::Active));
    billing
        .ensure_license_trial(&org, AuthenticatedEntity::System)
        .await
        .unwrap();
    let created = created_subscriptions(&log);
    assert_eq!(created.len(), 1, "{created:?}");
    assert_eq!(created[0].field("collection_method"), Some("send_invoice"));
    assert!(created[0].field("trial_period_days").is_none());
}

/// A plan change with a quote out reissues the quote for the new plan. The old quote named the
/// old plan, and accepting it was refused, which left the org with no quote it could accept.
#[tokio::test]
async fn a_plan_change_reissues_the_open_quote_for_the_new_plan() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let account = Account {
        org_id: Uuid::new_v4(),
        has_card: false,
        live: Some((get_self_hosted_standard_plan(), "trialing")),
        quote: Some(get_self_hosted_standard_plan()),
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, account.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
        org.base.plan_status = Some(PlanStatus::Trialing);
        org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        org.base.trial_end_date =
            Some(crate::server::shared::clock::now() + chrono::Duration::days(10));
    })
    .await;

    let message = billing
        .choose_plan(
            account.org_id,
            get_self_hosted_plus_plan(),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    assert!(message.contains("Your quote is reissued for"), "{message}");
    let cancelled = requests(&log, Method::POST, "/v1/quotes/qt_open/cancel");
    assert_eq!(cancelled.len(), 1, "the old quote is cancelled");
    let created = requests(&log, Method::POST, "/v1/quotes");
    assert_eq!(created.len(), 1, "{created:?}");
    let plan: Option<BillingPlan> = created[0]
        .field("subscription_data[metadata][plan]")
        .and_then(|v| serde_json::from_str(v).ok());
    assert_eq!(plan, Some(get_self_hosted_plus_plan()));
}

/// A move to a cloud plan withdraws the open quote: cloud plans are not invoiced.
#[tokio::test]
async fn a_move_to_a_cloud_plan_withdraws_the_open_quote() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let account = Account {
        org_id: Uuid::new_v4(),
        has_card: true,
        live: Some((get_self_hosted_standard_plan(), "trialing")),
        quote: Some(get_self_hosted_standard_plan()),
        with: vec![],
    };
    let (billing, _, log) = org_on_stand_in(&state, account.clone(), |org| {
        org.base.plan = get_self_hosted_standard_plan();
        org.base.plan_status = Some(PlanStatus::Trialing);
        org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        org.base.trial_end_date =
            Some(crate::server::shared::clock::now() + chrono::Duration::days(10));
    })
    .await;

    let message = billing
        .choose_plan(account.org_id, pro(), AuthenticatedEntity::System)
        .await
        .unwrap();

    assert!(message.contains("Your quote is withdrawn."), "{message}");
    assert_eq!(
        requests(&log, Method::POST, "/v1/quotes/qt_open/cancel").len(),
        1
    );
    assert!(requests(&log, Method::POST, "/v1/quotes").is_empty());
}

/// What server setup tells the user to agree to is what choosing the plan then does, and it
/// refuses the subscriptions it can't state the effects for.
#[tokio::test]
async fn server_setup_states_what_the_plan_change_does() {
    use crate::server::license::online::InstanceUsage;
    use crate::server::license::types::LicenseKeyType;
    use crate::server::servers::r#impl::setup_change::{ServerSetupPreviewRequest, setup_change};

    let (state, _db) = test_state_with_email_dir(None).await;
    let target = get_self_hosted_standard_plan();
    let quote = Some(get_self_hosted_standard_plan());
    for (live, quote, stated) in [
        (None, None, Some("start-trial")),
        (Some((pro(), "trialing")), None, Some("trial-until")),
        (Some((pro(), "active")), None, Some("pay-now")),
        (Some((pro(), "past_due")), None, None),
        (Some((pro(), "active")), quote, None),
    ] {
        let account = Account {
            org_id: Uuid::new_v4(),
            has_card: true,
            live,
            quote,
            with: vec![],
        };
        let now = crate::server::shared::clock::now();
        let (billing, org, log) = org_on_stand_in(&state, account.clone(), |org| {
            org.base.plan = live.map_or_else(get_free_plan, |(plan, _)| plan);
            org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
            org.base.has_payment_method = true;
            org.base.plan_status = live.map(|(_, status)| status.parse().unwrap());
            let trial = live.filter(|(_, status)| *status == "trialing");
            org.base.trial_end_date = trial.map(|_| now + chrono::Duration::days(14));
        })
        .await;

        let moved = billing.setup_move(&org, target).await;
        let Some(stated) = stated else {
            assert!(moved.is_err(), "{live:?}");
            continue;
        };
        let request = ServerSetupPreviewRequest {
            key_type: LicenseKeyType::Online,
            non_production: false,
            plan: None,
        };
        let usage = InstanceUsage {
            active: 0,
            limit: Some(1),
            non_production_active: 0,
            non_production_limit: Some(1),
        };
        let trial_end = moved.unwrap();
        let change = setup_change(
            &org,
            target,
            trial_end,
            None,
            &usage,
            &request,
            "https://app.scanopy.test",
        )
        .unwrap()
        .unwrap();
        assert!(change.name.contains(stated), "{}", change.name);

        billing
            .choose_plan(account.org_id, target, AuthenticatedEntity::System)
            .await
            .unwrap();
        let sent: Vec<_> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::POST && r.path.starts_with("/v1/subscriptions"))
            .cloned()
            .collect();
        assert_eq!(sent.len(), 1, "{sent:?}");
        let date = |end: chrono::DateTime<chrono::Utc>| end.format("%Y-%m-%d").to_string();
        let ends = match sent[0].field("trial_period_days") {
            Some(days) => Some(now + chrono::Duration::days(days.parse().unwrap())),
            None => sent[0]
                .field("trial_end")
                .and_then(|end| chrono::DateTime::from_timestamp(end.parse().unwrap(), 0)),
        };
        match ends {
            Some(end) => assert!(change.name.contains(&date(end)), "{}", change.name),
            None => assert_eq!(
                sent[0].field("proration_behavior"),
                Some("always_invoice"),
                "{sent:?}"
            ),
        }
    }
}

/// An org on `account`'s live plan, served over HTTP with an Owner's MCP key.
async fn mcp_org_on_stand_in(
    account: Account,
) -> (
    impl AsyncFn(&str, Value) -> (u16, Value),
    Arc<AppState>,
    Log,
    crate::tests::TestDb,
) {
    use super::api_key_site_access::{send, serve};
    use super::mcp_keys::{mcp_key, owner_of};
    use super::self_hosted_licensing::cloud_test_state;

    let (state, db) = cloud_test_state().await;
    let (plan, status) = account.live.unwrap();
    let (billing, org, log) = org_on_stand_in(&state, account, |org| {
        org.base.plan = plan;
        org.base.stripe_customer_id = Some(CUSTOMER_ID.to_string());
        org.base.has_payment_method = true;
        org.base.plan_status = Some(status.parse().unwrap());
    })
    .await;
    billing.plans.set(get_purchasable_plans()).unwrap();
    let mut state = Arc::try_unwrap(state)
        .ok()
        .expect("state is not shared yet");
    state.services.billing_service = Some(Arc::new(billing));
    let state = Arc::new(state);
    let owner = owner_of(&state, org.id).await;
    let key = mcp_key(&state, owner, org.id, UserOrgPermissions::Owner).await;
    let addr = serve(&state).await;
    let post = async move |path: &str, body: Value| {
        send(addr, reqwest::Method::POST, path, &key, Some(&body)).await
    };
    (post, state, log, db)
}

const CHECKOUT: &str = "/api/billing/checkout";
const LICENSE_KEY: &str = "/api/v1/licenses/keys";
const SAVE_SETUP: &str = "/api/v1/servers/setup";
const PREVIEW: &str = "/api/v1/servers/setup/preview";

/// `body` for each route of a server setup, with `agreed` in it.
fn steps(agreed: Option<&Value>) -> [(&'static str, Value); 3] {
    [
        (CHECKOUT, json!({ "plan": get_self_hosted_standard_plan() })),
        (LICENSE_KEY, json!({ "key_type": "Online" })),
        (SAVE_SETUP, json!({})),
    ]
    .map(|(path, mut body)| {
        if let Some(agreed) = agreed {
            body["agreed"] = agreed.clone();
        }
        (path, body)
    })
}

/// An MCP key buys the plan in the change its user agreed to, once. Without that agreement no step
/// goes through, and with it the license key and the saved setup wait for the plan.
#[tokio::test]
async fn an_mcp_key_buys_only_the_plan_its_user_agreed_to() {
    let org_id = Uuid::new_v4();
    let (post, state, log, _db) = mcp_org_on_stand_in(Account {
        org_id,
        has_card: true,
        live: Some((pro(), "active")),
        quote: None,
        with: vec![],
    })
    .await;
    let changes = || {
        let log = log.lock().unwrap();
        log.iter()
            .filter(|r| r.method == Method::POST && r.path.starts_with("/v1/subscriptions"))
            .count()
    };

    for (path, body) in steps(None) {
        let (status, answer) = post(path, body).await;
        assert_eq!(status, 400, "{path}: {answer}");
        assert!(answer.to_string().contains("agreed to"), "{path}: {answer}");
    }
    let setup = json!({ "key_type": "Online" });
    let wrong = json!({ "setup": setup, "change": "start-trial-until-2020-01-01" });
    for (path, body) in steps(Some(&wrong)) {
        let (status, answer) = post(path, body).await;
        assert_eq!(status, 409, "{path}: {answer}");
    }

    let (_, answer) = post(PREVIEW, setup.clone()).await;
    let agreed = json!({ "setup": setup, "change": answer["data"]["name"] });
    let [(_, mut checkout), key, saved] = steps(Some(&agreed));
    for (path, body) in [key, saved] {
        let (status, answer) = post(path, body).await;
        assert_eq!(status, 409, "{path} before the plan has moved: {answer}");
    }
    let bought = checkout.clone();
    checkout["plan"] = json!(get_self_hosted_plus_plan());
    let (status, answer) = post(CHECKOUT, checkout).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(changes(), 0);

    let (status, answer) = post(CHECKOUT, bought).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(changes(), 1);

    // The answer got lost, and the agent repeats the setup once the plan has moved. Nothing is left
    // to agree to, and the same agreement carries the setup to its end.
    let mut org = reload(&state, org_id).await;
    org.base.plan = get_self_hosted_standard_plan();
    org.base.license_paid_through =
        Some(crate::server::shared::clock::now() + chrono::Duration::days(365));
    let organizations = &state.services.organization_service;
    organizations
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    let (status, answer) = post(PREVIEW, setup).await;
    assert_eq!((status, &answer["data"]), (200, &Value::Null), "{answer}");
    let [_, key, saved] = steps(Some(&agreed));
    for (path, body) in [key, saved] {
        let (status, answer) = post(path, body).await;
        assert_eq!(status, 200, "{path}: {answer}");
    }
    assert_eq!(changes(), 1);
}

/// The plan moves although its payment fails. The answer says both, and where to pay.
#[tokio::test]
async fn an_unpaid_plan_change_says_that_the_plan_changed() {
    let past_due = ("/moved/status", json!("past_due"));
    for (with, code, says) in [
        (vec![past_due.clone()], 402, "its payment is open"),
        (
            vec![past_due, ("/outage", Value::Null)],
            500,
            "could not read whether it is paid",
        ),
    ] {
        let (post, _state, _log, _db) = mcp_org_on_stand_in(Account {
            org_id: Uuid::new_v4(),
            has_card: true,
            live: Some((pro(), "active")),
            quote: None,
            with,
        })
        .await;
        let setup = json!({ "key_type": "Online" });
        let (_, answer) = post(PREVIEW, setup.clone()).await;
        let agreed = json!({ "setup": setup, "change": answer["data"]["name"] });
        let [(path, body), ..] = steps(Some(&agreed));
        let (status, answer) = post(path, body).await;
        assert_eq!(status, code, "{answer}");
        let error = answer["error"].as_str().unwrap();
        assert!(error.contains("The plan changed to"), "{error}");
        assert!(error.contains(says), "{error}");
    }
}

/// Server setup changes only a plain subscription. It leaves every other one to the user, in the
/// preview and at checkout, and Stripe receives nothing to change.
#[tokio::test]
async fn server_setup_leaves_special_subscriptions_to_the_user() {
    let coupon = json!({
        "id": "di_test", "object": "discount", "start": 1_790_000_000,
        "source": {"type": "coupon", "coupon": "co_test"},
    });
    let plus = get_self_hosted_plus_plan();
    let quote = Some(get_self_hosted_standard_plan());
    for (live, quote, with) in [
        ((pro(), "past_due"), None, vec![]),
        ((pro(), "active"), quote, vec![]),
        ((plus, "active"), None, vec![]),
        (
            (pro(), "active"),
            None,
            vec![("/subscription/collection_method", json!("send_invoice"))],
        ),
        (
            (pro(), "active"),
            None,
            vec![("/subscription/cancel_at", json!(1_990_000_000))],
        ),
        (
            (pro(), "active"),
            None,
            vec![(
                "/subscription/pause_collection",
                json!({"behavior": "void"}),
            )],
        ),
        (
            (pro(), "active"),
            None,
            vec![("/customer/discount", coupon)],
        ),
        (
            (pro(), "active"),
            None,
            vec![("/subscription/items/data/0/price/lookup_key", Value::Null)],
        ),
    ] {
        let state = format!("{} {} {with:?}", live.0.id(), live.1);
        let (post, _state, log, _db) = mcp_org_on_stand_in(Account {
            org_id: Uuid::new_v4(),
            has_card: true,
            live: Some(live),
            quote,
            with,
        })
        .await;
        let setup = json!({ "key_type": "Online", "plan": get_self_hosted_standard_plan().id() });
        let agreed = json!({ "setup": setup, "change": null });
        let [checkout, ..] = steps(Some(&agreed));
        for (path, body) in [(PREVIEW, setup), checkout] {
            let (status, answer) = post(path, body).await;
            assert_eq!(status, 400, "{state} {path}: {answer}");
            let error = answer["error"].as_str().unwrap();
            assert!(error.contains("can't change this"), "{state}: {error}");
        }
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|r| r.method == Method::POST && r.path.starts_with("/v1/subscriptions")),
            "{state}"
        );
    }
}

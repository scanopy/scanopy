//! A plan that moves between monthly and yearly billing: the org's row, its extra sites in Stripe
//! and the plan email.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::Query;
use axum::routing::{get, post};
use serde_json::{Value, json};
use uuid::Uuid;

use super::self_hosted_license_emails::{campaign, create_owner, handle_billing, sent};
use super::self_hosted_licensing::{create_org, reload, test_state_with_email_dir};
use super::site;
use super::stripe_webhooks::{billing_with, checked_out_org, subscription_for};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::get_purchasable_plans;
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::{BillingPlan, BillingRate, PlanConfig, PlanStatus};
use crate::server::config::AppState;
use crate::server::shared::events::types::{BillingOperation, UpdateReason};
use crate::server::shared::services::traits::CrudService;

pub(super) const MONTHLY: BillingRate = BillingRate::Month;
pub(super) const YEARLY: BillingRate = BillingRate::Year;

pub(super) fn pro(rate: BillingRate) -> BillingPlan {
    get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)) && plan.config().rate == rate)
        .unwrap()
}

fn site_price(rate: BillingRate) -> String {
    pro(rate).stripe_site_addon_price_lookup_key().unwrap()
}

/// The org's Pro subscription, with an item for extra sites at each of `site_rates`.
fn subscription(org_id: Uuid, plan: BillingPlan, site_rates: &[BillingRate]) -> Value {
    let mut subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    subscription["status"] = "active".into();
    subscription["metadata"]["plan"] = serde_json::to_string(&plan).unwrap().into();
    let base = subscription["items"]["data"][0].clone();
    let items = subscription["items"]["data"].as_array_mut().unwrap();
    for (n, rate) in site_rates.iter().enumerate() {
        let mut item = base.clone();
        item["id"] = format!("si_sites_{n}").into();
        item["price"]["id"] = site_price(*rate).into();
        item["price"]["lookup_key"] = site_price(*rate).into();
        item["price"]["product"] = "extra_sites".into();
        items.push(item);
    }
    subscription
}

/// A price Stripe does not have.
const NOT_IN_STRIPE: &str = "_123_";

/// The item changes of each subscription update, as Stripe received them.
type Updates = Arc<Mutex<Vec<Vec<(String, String)>>>>;

/// Serves `subscription`, and every price under its lookup key as id.
fn stripe(subscription: Value, updates: Updates) -> Router {
    let price = subscription["items"]["data"][0]["price"].clone();
    let list = json!({
        "object": "list", "data": [subscription], "has_more": false, "url": "/v1/subscriptions"
    })
    .to_string();
    let updated = subscription.to_string();
    let retrieved = updated.clone();
    Router::new()
        .route("/v1/subscriptions", get(move || async move { list }))
        .route(
            "/v1/subscriptions/{id}",
            post(move |body: String| async move {
                let form = url::form_urlencoded::parse(body.as_bytes())
                    .into_owned()
                    .filter(|(key, _)| key.starts_with("items["))
                    .collect();
                updates.lock().unwrap().push(form);
                updated
            })
            .get(move || async move { retrieved }),
        )
        .route(
            "/v1/invoices",
            get(|| async {
                json!({ "object": "list", "data": [], "has_more": false, "url": "/v1/invoices" })
                    .to_string()
            }),
        )
        .route(
            "/v1/prices/search",
            get(
                move |Query(query): Query<std::collections::HashMap<String, String>>| async move {
                    let mut price = price;
                    let key = query["query"].split('"').nth(1).unwrap();
                    price["id"] = key.into();
                    let prices = if key.contains(NOT_IN_STRIPE) {
                        vec![]
                    } else {
                        vec![price]
                    };
                    json!({
                        "object": "search_result", "data": prices, "has_more": false,
                        "next_page": null, "url": "/v1/prices/search"
                    })
                    .to_string()
                },
            ),
        )
        .route(
            "/v1/quotes",
            get(|| async {
                json!({ "object": "list", "data": [], "has_more": false, "url": "/v1/quotes" })
                    .to_string()
            }),
        )
}

/// An active org on `plan` as its row says, with two sites beyond the three Pro includes.
async fn org_on(state: &AppState, org_id: Uuid, plan: BillingPlan) {
    let mut org = checked_out_org(state, org_id).await;
    org.base.plan = plan;
    org.base.plan_status = Some(PlanStatus::Active);
    let organizations = &state.services.organization_service;
    organizations
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    for _ in 0..plan.config().included_sites.unwrap() + 2 {
        let sites = &state.services.site_service;
        sites
            .create(site(&org_id), AuthenticatedEntity::System)
            .await
            .unwrap();
    }
}

/// What Stripe was asked to do with the extra-site items: item id, price, quantity, deleted.
fn site_changes(updates: &Updates) -> Vec<[Option<String>; 4]> {
    let updates = updates.lock().unwrap();
    let form = updates.last().unwrap();
    let field = |n: usize, name: &str| {
        let key = format!("items[{n}][{name}]");
        form.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    };
    (0..form.len())
        .map(|n| ["id", "price", "quantity", "deleted"].map(|name| field(n, name)))
        .filter(|[id, price, ..]| {
            id.as_ref().is_some_and(|id| id.starts_with("si_sites"))
                || price
                    .as_ref()
                    .is_some_and(|price| price.contains("_sites_"))
        })
        .collect()
}

fn text(value: &str) -> Option<String> {
    Some(value.to_string())
}

/// Also how a row that missed an earlier change is corrected.
#[tokio::test]
async fn an_update_from_stripe_records_the_billing_period() {
    for (from, to) in [(MONTHLY, YEARLY), (YEARLY, MONTHLY)] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let subscription = subscription(org_id, pro(to), &[]);
        let billing = billing_with(&state, stripe(subscription.clone(), Updates::default())).await;
        org_on(&state, org_id, pro(from)).await;

        report(&billing, subscription).await;
        assert_eq!(reload(&state, org_id).await.base.plan, pro(to));
    }
}

#[tokio::test]
async fn a_new_price_for_the_same_plan_and_period_is_not_a_plan_change() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let repriced = BillingPlan::Pro(PlanConfig {
        base_cents: pro(MONTHLY).config().base_cents + 100,
        ..pro(MONTHLY).config()
    });
    let subscription = subscription(org_id, repriced, &[]);
    let billing = billing_with(&state, stripe(subscription.clone(), Updates::default())).await;
    org_on(&state, org_id, pro(MONTHLY)).await;

    report(&billing, subscription).await;
    assert_eq!(reload(&state, org_id).await.base.plan, pro(MONTHLY));
}

async fn report(billing: &BillingService, subscription: Value) {
    let now = crate::server::shared::clock::now().timestamp();
    billing
        .handle_subscription_update(serde_json::from_value(subscription).unwrap(), false, now)
        .await
        .unwrap();
}

#[tokio::test]
async fn changing_the_billing_period_moves_the_extra_sites_with_it() {
    for (from, to) in [(MONTHLY, YEARLY), (YEARLY, MONTHLY)] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let updates = Updates::default();
        let subscription = subscription(org_id, pro(from), &[from]);
        let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
        org_on(&state, org_id, pro(from)).await;

        billing
            .change_plan(org_id, pro(to), AuthenticatedEntity::System)
            .await
            .unwrap();
        assert_eq!(
            site_changes(&updates),
            [[text("si_sites_0"), Some(site_price(to)), text("2"), None]]
        );
    }
}

/// Whatever items an earlier change left behind, one remains, at the plan's own price.
#[tokio::test]
async fn extra_sites_are_charged_once_at_the_plans_price() {
    let kept = |n: &str| [text(n), Some(site_price(YEARLY)), text("2"), None];
    let removed = |n: &str| [text(n), None, None, text("true")];
    for (held, expected) in [
        (
            vec![],
            vec![[None, Some(site_price(YEARLY)), text("2"), None]],
        ),
        (vec![MONTHLY], vec![kept("si_sites_0")]),
        (
            vec![MONTHLY, YEARLY],
            vec![removed("si_sites_0"), kept("si_sites_1")],
        ),
    ] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let updates = Updates::default();
        let subscription = subscription(org_id, pro(YEARLY), &held);
        let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
        org_on(&state, org_id, pro(YEARLY)).await;

        update_addons(&state, &billing, org_id).await;
        assert_eq!(site_changes(&updates), expected);
    }
}

/// Older subscriptions pay for extra sites with an item of the product from when sites were called
/// networks. Stripe can list it before the plan's own item.
#[tokio::test]
async fn an_extra_networks_item_is_the_same_add_on_as_extra_sites() {
    let kept = |n: &str| [text(n), Some(site_price(YEARLY)), text("2"), None];
    let removed = |n: &str| [text(n), None, None, text("true")];
    for (held, is_listed_first, expected) in [
        (vec![MONTHLY], false, vec![kept("si_sites_0")]),
        (vec![MONTHLY], true, vec![kept("si_sites_0")]),
        (
            vec![MONTHLY, YEARLY],
            false,
            vec![removed("si_sites_0"), kept("si_sites_1")],
        ),
    ] {
        let (state, _db) = test_state_with_email_dir(None).await;
        let org_id = Uuid::new_v4();
        let updates = Updates::default();
        let mut subscription = subscription(org_id, pro(MONTHLY), &held);
        let items = subscription["items"]["data"].as_array_mut().unwrap();
        let base = items[0]["id"].clone();
        items[1]["price"]["product"] = "extra_networks".into();
        items[1]["price"]["id"] = "price_networks".into();
        items[1]["price"]["lookup_key"] = "pro_networks_2500_Month".into();
        if is_listed_first {
            items.swap(0, 1);
        }
        let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
        org_on(&state, org_id, pro(MONTHLY)).await;

        billing
            .change_plan(org_id, pro(YEARLY), AuthenticatedEntity::System)
            .await
            .unwrap();
        assert_eq!(site_changes(&updates), expected);
        let plan_item = (
            "items[0][id]".to_string(),
            base.as_str().unwrap().to_string(),
        );
        assert!(updates.lock().unwrap()[0].contains(&plan_item));
    }
}

/// The plan of the subscription counts, also while the org row still has the one before it.
#[tokio::test]
async fn extra_sites_follow_the_subscriptions_plan() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let updates = Updates::default();
    let subscription = subscription(org_id, pro(YEARLY), &[YEARLY]);
    let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
    org_on(&state, org_id, pro(MONTHLY)).await;

    update_addons(&state, &billing, org_id).await;
    let kept = [
        text("si_sites_0"),
        Some(site_price(YEARLY)),
        text("2"),
        None,
    ];
    assert_eq!(site_changes(&updates), [kept]);
}

#[tokio::test]
async fn an_add_on_at_a_negotiated_price_is_left_alone() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let updates = Updates::default();
    let mut subscription = subscription(org_id, pro(MONTHLY), &[MONTHLY]);
    subscription["items"]["data"][1]["price"]["id"] = "price_negotiated".into();
    subscription["items"]["data"][1]["price"]["lookup_key"] = Value::Null;
    let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
    org_on(&state, org_id, pro(MONTHLY)).await;

    update_addons(&state, &billing, org_id).await;
    assert!(updates.lock().unwrap().is_empty());
    billing
        .change_plan(org_id, pro(YEARLY), AuthenticatedEntity::System)
        .await
        .unwrap();
    assert!(site_changes(&updates).is_empty());
}

#[tokio::test]
async fn an_add_on_whose_price_is_missing_does_not_stop_the_other() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let org_id = Uuid::new_v4();
    let updates = Updates::default();
    // A plan with a site price Stripe does not have, and a seat paid for that nobody uses.
    let plan = BillingPlan::Pro(PlanConfig {
        site_cents: Some(123),
        seat_cents: Some(1000),
        ..pro(MONTHLY).config()
    });
    let mut subscription = subscription(org_id, plan, &[MONTHLY, MONTHLY]);
    let seat = &mut subscription["items"]["data"][2];
    seat["id"] = "si_seats".into();
    seat["price"]["product"] = "extra_seats".into();
    seat["price"]["lookup_key"] = "pro_seats_1000_Month".into();
    let billing = billing_with(&state, stripe(subscription, updates.clone())).await;
    org_on(&state, org_id, plan).await;

    update_addons(&state, &billing, org_id).await;
    assert!(site_changes(&updates).is_empty());
    let updates = updates.lock().unwrap();
    let sent = |key: &str, value: &str| (key.to_string(), value.to_string());
    assert!(updates[0].contains(&sent("items[0][id]", "si_seats")));
    assert!(updates[0].contains(&sent("items[0][deleted]", "true")));
}

async fn update_addons(state: &AppState, billing: &BillingService, org_id: Uuid) {
    let org = reload(state, org_id).await;
    let (sites, seats) = billing.site_and_seat_counts(org_id).await.unwrap();
    billing
        .update_addon_prices(org, sites, seats)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_change_of_billing_period_alone_sends_no_plan_email() {
    let business = get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Business(_)))
        .unwrap();
    for (to, is_sent) in [(pro(YEARLY), false), (business, true)] {
        let dir = tempfile::tempdir().unwrap();
        let (state, _db) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
        let org = create_org(&state, pro(MONTHLY), None).await;
        create_owner(&state, org.id).await;
        let changed = BillingOperation::PlanChanged {
            from: pro(MONTHLY),
            to,
            is_downgrade: false,
            next_renewal_at: None,
            license_key_type: None,
        };
        handle_billing(&state, org.id, changed).await;
        assert_eq!(
            sent(dir.path()).contains(&campaign("plan_changed")),
            is_sent
        );
    }
}

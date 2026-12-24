//! Which billing emails a customer paying nothing still receives.
//!
//! Receipts and "your plan is active" emails say nothing at $0 and are
//! skipped. Receipts read the invoice's own amounts, so a 100%-off coupon on a
//! paid plan counts as $0 there. The plan-active emails read the plan's price,
//! so a paid plan on a coupon still gets its welcome. Emails that change what
//! the customer can do (a lapse, a cancellation, a new card, a new air-gapped
//! key) go out at any amount.

use crate::server::shared::events::types::UpdateReason;
use axum::Router;
use axum::http::Uri;
use axum::routing::get;
use chrono::{DateTime, Utc};
use email_address::EmailAddress;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use super::paid_subscription::save;
use super::self_hosted_license_emails::{
    campaign, create_owner, email_service_with, handle_billing, sent,
};
use super::self_hosted_licensing::{create_org, reload, test_state_with_email_dir};
use super::stripe_webhooks::{
    EMPTY_LIST, FIXTURE_ORG_ID, SUBSCRIPTION_DAHLIA, billing_events, billing_with, checked_out_org,
    try_deliver,
};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_enterprise_plan, get_free_plan, get_purchasable_plans, get_self_hosted_plus_plan,
};
use crate::server::billing::types::base::{
    BillingInvoice, BillingInvoiceLineItem, BillingPlan, BillingReason, InvoiceCollection,
    PlanStatus,
};
use crate::server::config::DeploymentType;
use crate::server::email::messages::Email;
use crate::server::email::transport::EmailTransport;
use crate::server::license::types::LicenseKeyType;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::events::traits::{Event, NonRetryable, OrgScope, Subscriber};
use crate::server::shared::events::types::BillingOperation;
use crate::server::shared::services::traits::CrudService;

const INVOICE: &str = include_str!("../server/billing/service/fixtures/invoice.dahlia.json");
const INVOICE_PAYMENT: &str =
    include_str!("../server/billing/service/fixtures/invoice_payment.dahlia.json");

fn pro() -> BillingPlan {
    get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)))
        .unwrap()
}

/// A renewal invoice for `plan`. `total_cents` is what the invoice came to
/// after discounts; `amount_paid_cents` is what was taken from the customer
/// after account credit.
fn renewal(plan: BillingPlan, total_cents: i64, amount_paid_cents: i64) -> BillingInvoice {
    let now: DateTime<Utc> = crate::server::shared::clock::now();
    let period_end = now + chrono::Duration::days(30);
    BillingInvoice {
        paid_at: None,
        paid_outside_stripe: false,
        stripe_invoice_id: "in_renewal".to_string().into(),
        amount_paid_cents,
        currency: "usd".to_string().into(),
        created_at: now,
        period_start: now,
        period_end,
        billing_reason: BillingReason::SubscriptionCycle,
        line_items: vec![BillingInvoiceLineItem {
            description: None.into(),
            amount_cents: total_cents,
            period_start: now,
            period_end,
            product: Some(plan.stripe_product_id()).into(),
        }],
        invoice_pdf: None.into(),
        hosted_invoice_url: None.into(),
        collection: InvoiceCollection::ChargeAutomatically,
        po_number: None.into(),
        amount_due_cents: amount_paid_cents,
        total_cents,
        due_date: None,
    }
}

fn paid(invoice: BillingInvoice) -> BillingOperation {
    BillingOperation::PaymentSucceeded {
        invoice,
        previous_license_paid_through: None,
    }
}

fn checkout(plan: BillingPlan) -> BillingOperation {
    BillingOperation::CheckoutCompleted {
        plan,
        included_sites: plan.config().included_sites,
        included_seats: plan.config().included_seats,
        mrr_amount_cents: plan.config().base_cents,
        is_trialing: false,
        next_renewal_at: None,
    }
}

/// Sends `operation` to the email subscriber for an org with an owner on
/// `plan`, and returns everything sent.
async fn emails_for(plan: BillingPlan, operation: BillingOperation) -> String {
    emails_for_org(plan, |_| {}, operation).await
}

/// [`emails_for`] an org shaped by `shape`.
async fn emails_for_org(
    plan: BillingPlan,
    shape: impl Fn(&mut Organization),
    operation: BillingOperation,
) -> String {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let mut org = create_org(&state, plan, None).await;
    create_owner(&state, org.id).await;
    shape(&mut org);
    save(&state, &mut org).await;
    handle_billing(&state, org.id, operation).await;
    sent(dir.path())
}

#[tokio::test]
async fn a_renewal_receipt_goes_out_only_when_the_invoice_came_to_something() {
    let cases = [
        // Legacy Free: a $0 price.
        (get_free_plan(), renewal(get_free_plan(), 0, 0), false),
        // A paid plan on a 100%-off coupon.
        (pro(), renewal(pro(), 0, 0), false),
        // A paid plan, charged.
        (pro(), renewal(pro(), 9999, 9999), true),
        // A real total the customer's account credit covered in full.
        (pro(), renewal(pro(), 9999, 0), true),
    ];
    for (plan, invoice, expected) in cases {
        let (total, paid_cents) = (invoice.total_cents, invoice.amount_paid_cents);
        let sent = emails_for(plan, paid(invoice)).await;
        assert_eq!(
            sent.contains(&campaign("usage_summary")),
            expected,
            "total {total}, paid {paid_cents}: {sent}"
        );
    }
}

/// Every card charge gets a receipt: a first purchase, a plan change and a license renewal. An
/// invoice the customer was sent, or one that charged nothing, gets none.
#[tokio::test]
async fn every_card_charge_gets_a_receipt() {
    let invoice = |plan, reason, paid_cents, collection| BillingInvoice {
        billing_reason: reason,
        collection,
        ..renewal(plan, paid_cents, paid_cents)
    };
    let plus = get_self_hosted_plus_plan();
    use BillingReason::*;
    use InvoiceCollection::*;
    for (plan, reason, cents, collection, expected) in [
        (pro(), SubscriptionCreate, 10_000, ChargeAutomatically, true),
        (pro(), SubscriptionUpdate, 5_000, ChargeAutomatically, true),
        (plus, SubscriptionCycle, 600_000, ChargeAutomatically, true),
        (pro(), SubscriptionCreate, 0, ChargeAutomatically, false),
        (plus, SubscriptionCycle, 600_000, SendInvoice, false),
        (plus, SubscriptionCreate, 600_000, SendInvoice, false),
    ] {
        let sent = emails_for(plan, paid(invoice(plan, reason, cents, collection))).await;
        assert_eq!(
            sent.contains(&campaign("usage_summary")),
            expected,
            "{reason:?} {cents} {collection:?}"
        );
    }
}

#[tokio::test]
async fn the_welcome_email_goes_out_only_for_a_priced_plan() {
    let free = emails_for(get_free_plan(), checkout(get_free_plan())).await;
    assert!(!free.contains(&campaign("checkout_completed")), "{free}");

    let paid = emails_for(pro(), checkout(pro())).await;
    assert!(paid.contains(&campaign("checkout_completed")), "{paid}");

    // Enterprise has no list price, but it is not free.
    let enterprise = emails_for(get_enterprise_plan(), checkout(get_enterprise_plan())).await;
    assert!(
        enterprise.contains(&campaign("checkout_completed")),
        "{enterprise}"
    );
}

#[tokio::test]
async fn the_trial_converted_email_goes_out_only_for_a_priced_plan() {
    for (plan, expected) in [
        (get_free_plan(), false),
        (pro(), true),
        (get_enterprise_plan(), true),
    ] {
        let sent = emails_for(
            plan,
            BillingOperation::TrialEnded {
                plan,
                next_renewal_at: None,
            },
        )
        .await;
        assert_eq!(
            sent.contains(&campaign("trial_converted")),
            expected,
            "{sent}"
        );
    }
}

/// A free customer still hears about what changes their access or their
/// account's security.
#[tokio::test]
async fn a_free_customer_still_gets_the_emails_that_change_something() {
    let free = get_free_plan();
    let period_end = crate::server::shared::clock::now() + chrono::Duration::days(10);
    let cases = [
        (
            BillingOperation::SubscriptionCancelled {
                plan: free,
                reason_code: None,
                stripe_feedback: None,
                stripe_reason: None,
                internal_reason: None.into(),
                comment: None.into(),
                period_end,
                was_trialing: false,
                mrr_amount_cents: 0,
                tenure_days: 200,
                license_key_type: None,
                defaulted: false,
            },
            "subscription_cancelled",
        ),
        (
            BillingOperation::CancellationInitiated {
                plan: Some(free),
                reason_code: None,
                stripe_feedback: None,
                stripe_reason: None,
                comment: None.into(),
                save_offer_shown: vec![],
                save_offer_redeemed: None,
                planned_period_end: period_end,
                subscription_id: String::new(),
            },
            "cancellation_initiated",
        ),
        (BillingOperation::PaymentMethodAdded, "payment_method_added"),
    ];
    for (operation, slug) in cases {
        let sent = emails_for(free, operation).await;
        assert!(sent.contains(&campaign(slug)), "{slug}: {sent}");
    }
}

/// An air-gapped key carries its expiry inside it, so a renewal has to be
/// copied by hand whatever it cost.
#[tokio::test]
async fn a_zero_dollar_air_gapped_renewal_still_says_to_copy_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let plus = get_self_hosted_plus_plan();
    let org = create_org(&state, plus, Some(crate::server::shared::clock::now())).await;
    let mut air_gapped = reload(&state, org.id).await;
    air_gapped.base.license_key_type = Some(LicenseKeyType::Offline);
    state
        .services
        .organization_service
        .update(
            &mut air_gapped,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    create_owner(&state, org.id).await;

    handle_billing(&state, org.id, paid(renewal(plus, 0, 0))).await;

    let sent = sent(dir.path());
    assert!(sent.contains(&campaign("airgap_renewal")), "{sent}");
}

/// PostHog drops exactly the events whose email is skipped, so a receipt or
/// welcome nobody was sent leaves no analytics trace.
/// Self-hosted renewals stay: a $0 one still carries a new license period.
#[test]
fn analytics_drop_only_the_zero_dollar_notices() {
    let plus = get_self_hosted_plus_plan();
    let trial_ended = |plan| BillingOperation::TrialEnded {
        plan,
        next_renewal_at: None,
    };
    let cases = [
        (paid(renewal(get_free_plan(), 0, 0)), true),
        (paid(renewal(pro(), 0, 0)), true),
        (checkout(get_free_plan()), true),
        (trial_ended(get_free_plan()), true),
        (paid(renewal(pro(), 9999, 9999)), false),
        (paid(renewal(pro(), 9999, 0)), false),
        (paid(renewal(plus, 0, 0)), false),
        (checkout(pro()), false),
        (checkout(plus), false),
        (checkout(get_enterprise_plan()), false),
        (trial_ended(pro()), false),
        (trial_ended(get_enterprise_plan()), false),
    ];
    for (operation, expected) in cases {
        assert_eq!(operation.is_zero_dollar_notice(), expected, "{operation:?}");
    }
}

/// A receipt names the day the money was taken, not the day Stripe made the invoice.
#[tokio::test]
async fn a_receipt_names_the_day_a_retried_payment_went_through() {
    let created_at = DateTime::from_timestamp(1_798_761_600, 0).unwrap(); // January 1, 2027
    let invoice = BillingInvoice {
        created_at,
        paid_at: Some(created_at + chrono::Duration::days(7)),
        ..renewal(pro(), 9_999, 9_999)
    };
    let sent = emails_for(pro(), paid(invoice)).await;
    assert!(sent.contains("on January 8, 2027"), "{sent}");
    assert!(!sent.contains("on January 1, 2027"), "{sent}");
}

/// A receipt names a next charge only for a subscription that goes on to one.
#[tokio::test]
async fn a_receipt_names_a_next_charge_only_when_one_is_coming() {
    use BillingReason::*;
    for (status, reason, named) in [
        (Some(PlanStatus::Active), SubscriptionCycle, true),
        (Some(PlanStatus::PastDue), SubscriptionCycle, true),
        // The trial's first charge can arrive before the status moves on.
        (Some(PlanStatus::Trialing), SubscriptionCycle, true),
        (
            Some(PlanStatus::PendingCancellation),
            SubscriptionCycle,
            false,
        ),
        // Ended, and an old open invoice is paid.
        (None, SubscriptionCycle, false),
        // The first purchase, before the subscription webhook sets a status.
        (None, SubscriptionCreate, true),
    ] {
        let invoice = BillingInvoice {
            billing_reason: reason,
            ..renewal(pro(), 9_999, 9_999)
        };
        let shape = |org: &mut Organization| org.base.plan_status = status;
        let sent = emails_for_org(pro(), shape, paid(invoice)).await;
        assert!(sent.contains(&campaign("usage_summary")), "{sent}");
        assert_eq!(
            sent.contains("Your next charge is on"),
            named,
            "{status:?} {reason:?}"
        );
    }
}

/// An org that moves onto a license during its trial isn't told the license renews at a price on
/// the day the trial ends.
#[tokio::test]
async fn a_license_switched_to_during_a_trial_reads_as_a_trial() {
    let trial_end = crate::server::shared::clock::now() + chrono::Duration::days(6);
    let plus = get_self_hosted_plus_plan();
    let switched = || BillingOperation::PlanChanged {
        from: pro(),
        to: plus,
        is_downgrade: false,
        next_renewal_at: Some(trial_end),
        license_key_type: None,
    };
    for (status, trialing) in [(PlanStatus::Trialing, true), (PlanStatus::Active, false)] {
        let shape = |org: &mut Organization| {
            org.base.plan_status = Some(status);
            org.base.trial_end_date = Some(trial_end);
        };
        let sent = emails_for_org(plus, shape, switched()).await;
        assert!(sent.contains(&campaign("self_hosted_welcome")), "{sent}");
        assert_eq!(sent.contains("Your trial continues until"), trialing);
        assert_eq!(sent.contains("It renews on"), !trialing);
    }
}

/// A receipt for a period that ended before the payment names no next charge: the renewal after it
/// has its own invoice.
#[tokio::test]
async fn a_late_payment_for_a_past_period_names_no_next_charge() {
    let now = crate::server::shared::clock::now();
    let mut invoice = renewal(pro(), 9_999, 9_999);
    invoice.created_at = now - chrono::Duration::days(40);
    invoice.paid_at = Some(now);
    invoice.line_items[0].period_end = now - chrono::Duration::days(10);
    let shape = |org: &mut Organization| org.base.plan_status = Some(PlanStatus::Active);
    let sent = emails_for_org(pro(), shape, paid(invoice)).await;
    assert!(sent.contains(&campaign("usage_summary")), "{sent}");
    assert!(!sent.contains("Your next charge is on"), "{sent}");
}

/// Stripe reports an invoice marked paid by hand with the same amounts as a charged one. The
/// webhook tells them apart, and the receipt doesn't say the customer was charged.
#[tokio::test]
async fn an_invoice_marked_paid_by_hand_is_not_called_a_charge() {
    for (payment_type, by_hand) in [("payment_record", true), ("payment_intent", false)] {
        let (state, _container) = test_state_with_email_dir(None).await;
        let org_id = Uuid::parse_str(FIXTURE_ORG_ID).unwrap();
        checked_out_org(&state, org_id).await;
        let billing = billing_with(&state, stripe_with_paid_invoice(payment_type)).await;
        let mut events = billing_events(&state);
        let event = json!({
            "id": "evt_paid", "object": "event", "type": "invoice.paid",
            "api_version": "2025-11-17.clover", "created": 1_798_059_299, "livemode": false,
            "pending_webhooks": 1, "request": null,
            "data": {"object": {"id": "in_paid", "object": "invoice"}}
        });
        try_deliver(&billing, &event.to_string()).await.unwrap();

        let mut invoice = None;
        while let Ok(event) = events.try_recv() {
            if let BillingOperation::PaymentSucceeded { invoice: paid, .. } = event.operation {
                invoice = Some(paid);
            }
        }
        let invoice = invoice.expect("the payment is published");
        assert_eq!(invoice.paid_outside_stripe, by_hand, "{payment_type}");
        let sent = emails_for(pro(), paid(invoice)).await;
        assert!(sent.contains(&campaign("usage_summary")), "{sent}");
        assert_eq!(sent.contains("You were charged"), !by_hand, "{sent}");
    }
}

/// A Stripe whose one invoice is paid by a payment of `payment_type`. As in Stripe, the payments
/// come only when asked for.
fn stripe_with_paid_invoice(payment_type: &'static str) -> Router {
    Router::new()
        .route(
            "/v1/invoices/{id}",
            get(move |uri: Uri| async move {
                let mut invoice: Value = serde_json::from_str(INVOICE).unwrap();
                invoice["status"] = "paid".into();
                invoice["amount_paid"] = 10_000.into();
                invoice["total"] = 10_000.into();
                if uri.query().is_some_and(|query| query.contains("payments")) {
                    let mut payment: Value = serde_json::from_str(INVOICE_PAYMENT).unwrap();
                    payment["status"] = "paid".into();
                    payment["payment"] = json!({"type": payment_type});
                    invoice["payments"] = json!({
                        "object": "list", "data": [payment], "has_more": false,
                        "url": "/v1/invoice_payments"
                    });
                }
                invoice.to_string()
            }),
        )
        .route(
            "/v1/subscriptions/{id}",
            get(|| async { SUBSCRIPTION_DAHLIA }),
        )
        .fallback(|| async { EMPTY_LIST })
}

/// A paid air-gapped renewal sends a new-key email and a receipt. Each is retried on its own: one
/// that fails once still goes out, neither goes out twice, and one that keeps failing is reported
/// without holding back the other.
#[tokio::test]
async fn each_email_of_an_air_gapped_renewal_is_retried_on_its_own() {
    let new_key = "airgap_renewal";
    let receipt = "usage_summary";
    let plus = get_self_hosted_plus_plan();
    for (failing, times, expected) in [
        (new_key, 1, vec![new_key, receipt]),
        (receipt, 1, vec![new_key, receipt]),
        (new_key, usize::MAX, vec![receipt]),
        (receipt, usize::MAX, vec![new_key]),
    ] {
        let (state, _container) = test_state_with_email_dir(None).await;
        let mut org = create_org(&state, plus, None).await;
        create_owner(&state, org.id).await;
        org.base.license_key_type = Some(LicenseKeyType::Offline);
        save(&state, &mut org).await;

        let delivered = Arc::new(Mutex::new(Vec::new()));
        let service = email_service_with(
            &state,
            Box::new(Failing {
                campaign: failing,
                times: Mutex::new(times),
                delivered: delivered.clone(),
            }),
            DeploymentType::Cloud,
        );
        let handled = service
            .handle(vec![Event::new(
                OrgScope {
                    organization_id: org.id,
                },
                paid(renewal(plus, 600_000, 600_000)),
                AuthenticatedEntity::System,
            )])
            .await;
        // The bus counts this error and doesn't run the event again.
        let reported = handled.is_err_and(|e| e.is::<NonRetryable>());
        assert_eq!(reported, times > 1, "{failing} fails {times} times");
        let mut delivered = delivered.lock().unwrap().clone();
        delivered.sort();
        assert_eq!(delivered, expected, "{failing} fails {times} times");
    }
}

/// A relay that drops the connection on the first `times` emails of `campaign` and takes every
/// other.
struct Failing {
    campaign: &'static str,
    times: Mutex<usize>,
    delivered: Arc<Mutex<Vec<&'static str>>>,
}

#[async_trait::async_trait]
impl EmailTransport for Failing {
    async fn send(
        &self,
        _to: EmailAddress,
        email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        if email.campaign() == self.campaign {
            let mut times = self.times.lock().unwrap();
            if *times > 0 {
                *times -= 1;
                anyhow::bail!("connection dropped");
            }
        }
        self.delivered.lock().unwrap().push(email.campaign());
        Ok(())
    }
}

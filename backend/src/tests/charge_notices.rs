//! What a notice of a coming charge says and when it waits, with a stand-in Stripe answering the
//! invoice preview.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post};
use chrono::{DateTime, Duration, Utc};
use email_address::EmailAddress;
use serde_json::{Value, json};
use uuid::Uuid;

use super::email_dispatch::{converting_org, count, dispatch_billed, dispatch_for, dispatch_with};
use super::paid_subscription::save;
use super::self_hosted_license_emails::{
    create_owner, email_service_for, email_service_with, sent,
};
use super::self_hosted_licensing::{
    create_org, reload, test_state_with_email_dir, whole_seconds_from_now,
};
use super::stripe_webhooks::{STRIPE_OUTAGE, billing_with, subscription_for};
use super::terms_notices::RefusingRelay;
use crate::server::billing::plans::get_self_hosted_plus_plan;
use crate::server::billing::types::base::PlanStatus;
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::messages::Email;
use crate::server::email::transport::{EmailTransport, SES_MESSAGE_TAGS};
use crate::server::license::types::LicenseKeyType;

const PREVIEW: &str =
    include_str!("../server/billing/service/fixtures/invoice_preview.discount_extras.json");
const TRIAL_NOTICE: &str = "self_hosted_trial_ending_has_payment";

/// What the stand-in answers an invoice preview with.
#[derive(Clone, Copy)]
enum Preview {
    Invoice { cents: i64, bills_at: DateTime<Utc> },
    NoneAhead,
    Outage,
}

type Answer = Arc<Mutex<Preview>>;

/// A Stripe holding one live subscription for the org, whose preview is `answer` at that moment.
fn stripe(org_id: Uuid, answer: Answer) -> Router {
    let subscription: Value = serde_json::from_str(&subscription_for(org_id)).unwrap();
    let list = json!({
        "object": "list", "data": [subscription], "has_more": false, "url": "/v1/subscriptions"
    })
    .to_string();
    Router::new()
        .route("/v1/subscriptions", get(move || async move { list }))
        .route(
            "/v1/invoices/create_preview",
            post(move || async move {
                match *answer.lock().unwrap() {
                    Preview::Invoice { cents, bills_at } => {
                        let mut invoice: Value = serde_json::from_str(PREVIEW).unwrap();
                        invoice["amount_due"] = cents.into();
                        invoice["period_end"] = bills_at.timestamp().into();
                        (StatusCode::OK, invoice.to_string())
                    }
                    Preview::NoneAhead => (
                        StatusCode::NOT_FOUND,
                        json!({"error": {
                            "type": "invalid_request_error", "code": "invoice_upcoming_none",
                            "message": "No upcoming invoices for customer"
                        }})
                        .to_string(),
                    ),
                    Preview::Outage => (StatusCode::BAD_REQUEST, STRIPE_OUTAGE.to_string()),
                }
            }),
        )
}

/// One dispatch pass at `now` on Scanopy Cloud, with `preview` as Stripe's answer.
async fn pass(state: &AppState, dir: &Path, org_id: Uuid, preview: Preview, now: DateTime<Utc>) {
    let billing = billing_with(state, stripe(org_id, Arc::new(Mutex::new(preview)))).await;
    dispatch_billed(
        state,
        email_service_for(state, dir, DeploymentType::Cloud),
        Some(Arc::new(billing)),
    )
    .run_pass(now)
    .await
    .unwrap();
}

fn tags(dir: &Path, slug: &str) -> String {
    sent(dir)
        .lines()
        .find(|line| line.starts_with(SES_MESSAGE_TAGS) && line.contains(slug))
        .unwrap_or_default()
        .to_string()
}

/// The notice and its record name Stripe's amount, and Stripe's date when it differs from ours.
#[tokio::test]
async fn a_notice_names_the_amount_and_date_stripe_previews() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = converting_org(&state, whole_seconds_from_now(5)).await;
    let bills_at = whole_seconds_from_now(6);
    let preview = Preview::Invoice {
        cents: 12_345,
        bills_at,
    };
    pass(
        &state,
        dir.path(),
        org.id,
        preview,
        crate::server::shared::clock::now(),
    )
    .await;

    let tags = tags(dir.path(), TRIAL_NOTICE);
    assert!(tags.contains("amount_cents=12345"), "{tags}");
    assert!(!tags.contains("plan_price_cents"), "{tags}");
    let date = format!("charge_date={}", bills_at.format("%Y-%m-%d"));
    assert!(tags.contains(&date), "{date} not in {tags}");
    let text = sent(dir.path());
    assert!(text.contains("$123.45"), "{text}");
    assert!(
        text.contains(&bills_at.format("%B %-d, %Y").to_string()),
        "{text}"
    );
}

/// A notice is not sent while Stripe has nothing to charge, and goes out once it has.
#[tokio::test]
async fn a_notice_waits_while_nothing_will_be_charged() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let bills_at = whole_seconds_from_now(5);
    let org = converting_org(&state, bills_at).await;
    let invoice = |cents| Preview::Invoice { cents, bills_at };

    for nothing in [Preview::NoneAhead, invoice(0)] {
        pass(
            &state,
            dir.path(),
            org.id,
            nothing,
            crate::server::shared::clock::now(),
        )
        .await;
        assert_eq!(count(dir.path(), TRIAL_NOTICE), 0);
    }
    pass(
        &state,
        dir.path(),
        org.id,
        invoice(9_999),
        crate::server::shared::clock::now(),
    )
    .await;
    assert_eq!(count(dir.path(), TRIAL_NOTICE), 1);
}

/// While Stripe can't be read, the notice waits for the amount until 3 days before the charge,
/// then names the plan's price.
#[tokio::test]
async fn a_notice_waits_for_stripe_until_three_days_before_the_charge() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let trial_end = whole_seconds_from_now(6);
    let org = converting_org(&state, trial_end).await;

    let early = trial_end - Duration::days(4);
    pass(&state, dir.path(), org.id, Preview::Outage, early).await;
    assert_eq!(count(dir.path(), TRIAL_NOTICE), 0);

    let late = trial_end - Duration::days(3);
    pass(&state, dir.path(), org.id, Preview::Outage, late).await;
    assert_eq!(count(dir.path(), TRIAL_NOTICE), 1);
    let tags = tags(dir.path(), TRIAL_NOTICE);
    assert!(tags.contains("plan_price_cents="), "{tags}");
}

/// A paused subscription's reminder waits for Stripe to say whether the renewal is charged,
/// however close the renewal is.
#[tokio::test]
async fn a_paused_subscriptions_reminder_waits_for_stripe() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let renews_at = whole_seconds_from_now(2);
    let mut org = create_org(&state, get_self_hosted_plus_plan(), None).await;
    create_owner(&state, org.id).await;
    org.base.plan_status = Some(PlanStatus::Paused);
    org.base.stripe_customer_id = Some("cus_paused".to_string());
    org.base.next_renewal_at = Some(renews_at);
    save(&state, &mut org).await;

    let slug = "annual_renewal_reminder";
    pass(
        &state,
        dir.path(),
        org.id,
        Preview::Outage,
        crate::server::shared::clock::now(),
    )
    .await;
    assert_eq!(count(dir.path(), slug), 0);
    let preview = Preview::Invoice {
        cents: 600_000,
        bills_at: renews_at,
    };
    pass(
        &state,
        dir.path(),
        org.id,
        preview,
        crate::server::shared::clock::now(),
    )
    .await;
    assert_eq!(count(dir.path(), slug), 1);
}

/// An air-gapped key stops whatever is charged, so its owner is told when the renewal is free.
#[tokio::test]
async fn an_air_gapped_key_notice_goes_out_when_the_renewal_is_free() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let bills_at = whole_seconds_from_now(5);
    let mut org = create_org(&state, get_self_hosted_plus_plan(), None).await;
    create_owner(&state, org.id).await;
    org.base.plan_status = Some(PlanStatus::Active);
    org.base.has_payment_method = true;
    org.base.stripe_customer_id = Some("cus_free".to_string());
    org.base.license_key_type = Some(LicenseKeyType::Offline);
    org.base.license_paid_through = Some(bills_at);
    save(&state, &mut org).await;

    let free = Preview::Invoice { cents: 0, bills_at };
    pass(
        &state,
        dir.path(),
        org.id,
        free,
        crate::server::shared::clock::now(),
    )
    .await;
    let tags = tags(dir.path(), "airgap_expiring");
    assert!(tags.contains("amount_cents=0"), "{tags}");
    assert!(!sent(dir.path()).contains("$0.00"));
}

/// A connection that fails leaves the notice due. A relay that refuses it for good does not.
#[tokio::test]
async fn a_notice_is_retried_unless_the_relay_refuses_it_for_good() {
    for (relay, retried) in [
        (RefusingRelay::Unreachable, true),
        // A wrong SMTP password.
        (RefusingRelay::Reply(535), true),
        (RefusingRelay::Reply(550), false),
    ] {
        let (state, _container) = test_state_with_email_dir(None).await;
        let dir = tempfile::tempdir().unwrap();
        let org = converting_org(&state, whole_seconds_from_now(5)).await;
        dispatch_with(
            &state,
            email_service_with(&state, Box::new(relay), DeploymentType::Cloud),
        )
        .run_pass(crate::server::shared::clock::now())
        .await
        .unwrap();
        let notifications = reload(&state, org.id).await.base.notifications;
        assert_eq!(notifications.trial_notice_sent_for.is_none(), retried);

        dispatch_for(&state, dir.path(), DeploymentType::Cloud)
            .run_pass(crate::server::shared::clock::now())
            .await
            .unwrap();
        assert_eq!(count(dir.path(), TRIAL_NOTICE), usize::from(retried));
    }
}

/// A relay that never answers may be delivering each send, so after three the notice is tried once
/// a day.
#[tokio::test]
async fn a_notice_the_relay_never_answers_is_sent_daily_after_three_tries() {
    let (state, _container) = test_state_with_email_dir(None).await;
    converting_org(&state, whole_seconds_from_now(6)).await;
    let sends = Arc::new(AtomicUsize::new(0));
    let dispatch = dispatch_with(
        &state,
        email_service_with(
            &state,
            Box::new(Unanswering(sends.clone())),
            DeploymentType::Cloud,
        ),
    );
    let start = crate::server::shared::clock::now();
    for hour in 0..24 {
        dispatch
            .run_pass(start + Duration::hours(hour))
            .await
            .unwrap();
    }
    assert_eq!(sends.load(Ordering::SeqCst), 3, "the first day");
    for hour in 24..50 {
        dispatch
            .run_pass(start + Duration::hours(hour))
            .await
            .unwrap();
    }
    assert_eq!(sends.load(Ordering::SeqCst), 4, "one more the next day");
}

/// A relay whose connection always drops before its answer, counting the first-charge notices.
struct Unanswering(Arc<AtomicUsize>);

#[async_trait::async_trait]
impl EmailTransport for Unanswering {
    async fn send(
        &self,
        _to: EmailAddress,
        email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        if email.campaign() == TRIAL_NOTICE {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        anyhow::bail!("connection dropped")
    }
}

//! Which emails an organization on a self-hosted plan receives from the cloud
//! app, and who may reach the license key endpoints.
//!
//! The same `SelfHostedStandard` / `SelfHostedPlus` plan sits on two types of
//! org: the cloud org that bought the license (locked out of the app, nothing
//! scanned there) and the org on the customer's own server (`plan_for_license`),
//! where daemon and limit emails are the ones that matter. Several tests here
//! run both deployments side by side for that reason.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::middleware::{self, Next};
use axum::routing::{get, post};
use email_address::EmailAddress;
use uuid::Uuid;

use super::email_dispatch::count;
use super::self_hosted_licensing::{
    create_org, reload, test_state_with_email_dir, whole_seconds_from_now,
};
use super::user;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_enterprise_plan, get_free_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::types::base::{BillingPlan, PlanConfig};
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::EmailService;
use crate::server::email::logging::LoggingEmailProvider;
use crate::server::email::service::format_timestamp;
use crate::server::email::transport::EmailTransport;
use crate::server::license::handlers::{
    create_license_key, get_current_license_key, rotate_license_key,
};
use crate::server::license::types::LicenseKeyType;
use crate::server::shared::events::traits::{Event, OrgScope, Subscriber};
use crate::server::shared::events::types::{BillingOperation, TrialExtensionSource, UpdateReason};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

pub(super) async fn create_owner(state: &AppState, organization_id: Uuid) {
    let mut owner = user(&organization_id);
    owner.base.email = EmailAddress::new_unchecked("owner@example.test");
    owner.base.permissions = UserOrgPermissions::Owner;
    owner.base.email_verified = true;
    state
        .services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
}

/// Every message the logging transport wrote, joined, without the inline images it writes next
/// to them. Tests match on the `utm_campaign` slug in the rendered links, never on copy.
pub(super) fn sent(dir: &Path) -> String {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_none_or(|ext| ext != "png"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn campaign(slug: &str) -> String {
    format!("utm_campaign={slug}")
}

/// An email service over the state's own services, writing to `dir`, for a
/// chosen deployment. The state's own service reads as a self-hosted
/// deployment because the test config has no Stripe secret.
pub(super) fn email_service_for(
    state: &AppState,
    dir: &Path,
    deployment_type: DeploymentType,
) -> EmailService {
    email_service_with(
        state,
        Box::new(LoggingEmailProvider::new(Some(dir.to_path_buf()))),
        deployment_type,
    )
}

/// [`email_service_for`] sending through `transport`.
pub(super) fn email_service_with(
    state: &AppState,
    transport: Box<dyn EmailTransport>,
    deployment_type: DeploymentType,
) -> EmailService {
    let services = &state.services;
    EmailService::new(
        transport,
        services.user_service.clone(),
        services.organization_service.clone(),
        services.host_service.clone(),
        services.site_service.clone(),
        services.service_service.clone(),
        services.daemon_service.clone(),
        services.license_instance_service.clone(),
        "https://app.example.test".to_string(),
        deployment_type,
    )
}

pub(super) async fn handle_billing(
    state: &AppState,
    organization_id: Uuid,
    operation: BillingOperation,
) {
    state
        .services
        .email_service
        .clone()
        .unwrap()
        .handle(vec![Event::new(
            OrgScope { organization_id },
            operation,
            AuthenticatedEntity::System,
        )])
        .await
        .unwrap();
}

#[tokio::test]
async fn a_self_hosted_trial_ending_gets_the_license_email_and_no_usage_recap() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    create_owner(&state, org.id).await;

    handle_billing(
        &state,
        org.id,
        BillingOperation::TrialWillEnd {
            plan: get_self_hosted_standard_plan(),
            has_payment_method: false,
            trial_started_at: None,
            can_extend: true,
            quote_pending: false,
        },
    )
    .await;

    let sent = sent(dir.path());
    assert!(
        sent.contains(&campaign("self_hosted_trial_ending_no_payment")),
        "{sent}"
    );
    assert!(!sent.contains(&campaign("trial_ending_")), "{sent}");
}

#[tokio::test]
async fn a_cloud_trial_ending_still_gets_the_usage_recap() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    create_owner(&state, org.id).await;

    handle_billing(
        &state,
        org.id,
        BillingOperation::TrialWillEnd {
            plan: get_enterprise_plan(),
            has_payment_method: false,
            trial_started_at: None,
            can_extend: true,
            quote_pending: false,
        },
    )
    .await;

    let sent = sent(dir.path());
    assert!(
        sent.contains(&campaign("trial_ending_no_payment")),
        "{sent}"
    );
    assert!(!sent.contains(&campaign("self_hosted_")), "{sent}");
}

/// The first-charge notice went out a week ahead, so Stripe's 3-day webhook sends an org that can
/// pay nothing more.
#[tokio::test]
async fn a_trial_that_can_pay_gets_no_email_from_the_three_day_webhook() {
    for plan in [get_enterprise_plan(), get_self_hosted_standard_plan()] {
        let dir = tempfile::tempdir().unwrap();
        let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
        let org = create_org(&state, plan, None).await;
        create_owner(&state, org.id).await;
        handle_billing(
            &state,
            org.id,
            BillingOperation::TrialWillEnd {
                plan,
                has_payment_method: true,
                trial_started_at: None,
                can_extend: true,
                quote_pending: false,
            },
        )
        .await;
        assert_eq!(sent(dir.path()), "");
    }
}

/// Stripe ends a card-less cloud trial by deleting the subscription, so the
/// cancelled event carries `was_trialing`; that is what picks the
/// trial-expired email over the cancelled one.
#[tokio::test]
async fn a_cloud_trial_that_runs_out_gets_the_trial_expired_email() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let pro = crate::server::billing::plans::get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)))
        .unwrap();
    let org = create_org(&state, pro, None).await;
    create_owner(&state, org.id).await;

    let cancelled = |was_trialing: bool| BillingOperation::SubscriptionCancelled {
        plan: pro,
        reason_code: None,
        stripe_feedback: None,
        stripe_reason: None,
        internal_reason: None.into(),
        comment: None.into(),
        period_end: crate::server::shared::clock::now(),
        was_trialing,
        mrr_amount_cents: 0,
        tenure_days: 14,
        license_key_type: None,
        defaulted: false,
    };

    handle_billing(&state, org.id, cancelled(true)).await;
    let sent_after_trial = sent(dir.path());
    assert!(
        sent_after_trial.contains(&campaign("trial_expired")),
        "{sent_after_trial}"
    );
    assert!(
        !sent_after_trial.contains(&campaign("subscription_cancelled")),
        "{sent_after_trial}"
    );

    handle_billing(&state, org.id, cancelled(false)).await;
    let sent_after_cancel = sent(dir.path());
    assert!(
        sent_after_cancel.contains(&campaign("subscription_cancelled")),
        "{sent_after_cancel}"
    );
}

#[tokio::test]
async fn a_cancelled_license_sends_the_license_ended_email_not_the_cloud_one() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    // Decided on the plan the event carries, not the org row: the org keeps
    // its plan when it lapses, but dispatch order between subscribers is
    // unspecified either way.
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    create_owner(&state, org.id).await;

    handle_billing(
        &state,
        org.id,
        BillingOperation::SubscriptionCancelled {
            plan: get_self_hosted_standard_plan(),
            reason_code: None,
            stripe_feedback: None,
            stripe_reason: None,
            internal_reason: None.into(),
            comment: None.into(),
            period_end: crate::server::shared::clock::now(),
            was_trialing: true,
            mrr_amount_cents: 0,
            tenure_days: 14,
            license_key_type: Some(LicenseKeyType::Online),
            defaulted: false,
        },
    )
    .await;

    let sent = sent(dir.path());
    assert!(
        sent.contains(&campaign("self_hosted_license_ended")),
        "{sent}"
    );
    assert!(
        !sent.contains(&campaign("subscription_cancelled")),
        "{sent}"
    );
}

/// The three owner-only key routes, served with `entity` already
/// authenticated (the extractor reads it from request extensions).
async fn serve_key_routes(state: Arc<AppState>, entity: AuthenticatedEntity) -> String {
    let app = Router::new()
        .route("/keys", post(create_license_key))
        .route("/keys/current", get(get_current_license_key))
        .route("/keys/rotate", post(rotate_license_key))
        .layer(middleware::from_fn(
            move |mut request: Request<Body>, next: Next| {
                let entity = entity.clone();
                async move {
                    request.extensions_mut().insert(entity);
                    next.run(request).await
                }
            },
        ))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// Status and body for each of the three key routes.
async fn call_key_routes(base: &str) -> Vec<(&'static str, u16, String)> {
    let client = crate::server::shared::outbound::local_client()
        .build()
        .unwrap();
    let requests = [
        (
            "POST /keys",
            client
                .post(format!("{base}/keys"))
                .json(&serde_json::json!({ "key_type": LicenseKeyType::Online })),
        ),
        (
            "GET /keys/current",
            client.get(format!("{base}/keys/current")),
        ),
        (
            "POST /keys/rotate",
            client.post(format!("{base}/keys/rotate")),
        ),
    ];
    let mut responses = Vec::new();
    for (route, request) in requests {
        let response = request.send().await.unwrap();
        responses.push((
            route,
            response.status().as_u16(),
            response.text().await.unwrap(),
        ));
    }
    responses
}

fn user_entity(organization_id: Uuid, permissions: UserOrgPermissions) -> AuthenticatedEntity {
    AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id,
        permissions,
        access: crate::tests::access_on(permissions, &[]),
        email: EmailAddress::new_unchecked("user@example.test"),
        email_verified: true,
        terms_accepted_at: None,
    }
}

#[tokio::test]
async fn license_key_routes_refuse_everyone_below_owner() {
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;

    let base = serve_key_routes(
        state.clone(),
        user_entity(org.id, UserOrgPermissions::Admin),
    )
    .await;
    for (route, status, body) in call_key_routes(&base).await {
        assert_eq!(status, 403, "{route}: {body}");
    }
    assert_eq!(reload(&state, org.id).await.base.license_key_version, 0);
}

#[tokio::test]
async fn license_key_routes_refuse_a_demo_organization_owner() {
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, BillingPlan::Demo(PlanConfig::default()), None).await;

    // The demo-mode middleware lets owners and every GET through, so without
    // the handler's own refusal `rotate` would bump the key version.
    let base = serve_key_routes(
        state.clone(),
        user_entity(org.id, UserOrgPermissions::Owner),
    )
    .await;
    for (route, status, body) in call_key_routes(&base).await {
        assert_eq!(status, 403, "{route}: {body}");
        assert!(body.contains("auth_demo_mode"), "{route}: {body}");
    }
    assert_eq!(reload(&state, org.id).await.base.license_key_version, 0);
}

/// Only the license plans carry a key, so an owner on any cloud plan can't
/// mint, read or rotate one, and no key state is written on the way.
#[tokio::test]
async fn license_key_routes_refuse_a_cloud_plan_owner() {
    let (state, _container) = test_state_with_email_dir(None).await;
    for plan in [
        get_free_plan(),
        BillingPlan::Starter(PlanConfig::default()),
        BillingPlan::Pro(PlanConfig::default()),
        BillingPlan::Team(PlanConfig::default()),
        BillingPlan::Business(PlanConfig::default()),
        get_enterprise_plan(),
    ] {
        let org = create_org(&state, plan, None).await;
        let base = serve_key_routes(
            state.clone(),
            user_entity(org.id, UserOrgPermissions::Owner),
        )
        .await;
        for (route, status, body) in call_key_routes(&base).await {
            assert_eq!(status, 403, "{plan:?} {route}: {body}");
            assert!(
                body.contains(ErrorCode::LicensePlanHasNoKey.code()),
                "{plan:?} {route}: {body}"
            );
        }
        let org = reload(&state, org.id).await;
        assert_eq!(org.base.license_key_version, 0, "{plan:?}");
        assert_eq!(org.base.license_key_type, None, "{plan:?}");
        assert_eq!(org.base.license_key_issued_at, None, "{plan:?}");
    }
}

/// The license-plan path is untouched: an owner on Self-Hosted Standard gets
/// a key and can rotate it.
#[tokio::test]
async fn license_key_routes_serve_a_license_plan_owner() {
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(
        &state,
        get_self_hosted_standard_plan(),
        Some(crate::server::shared::clock::now() + chrono::Duration::days(30)),
    )
    .await;
    let base = serve_key_routes(
        state.clone(),
        user_entity(org.id, UserOrgPermissions::Owner),
    )
    .await;
    for (route, status, body) in call_key_routes(&base).await {
        assert_eq!(status, 200, "{route}: {body}");
    }
    assert_eq!(reload(&state, org.id).await.base.license_key_version, 1);
}

/// A trial with a quote out and no card still ends without payment, since the quote pays for
/// nothing until it is accepted. The email asks for the quote to be accepted, not for a card.
#[tokio::test]
async fn a_trial_ending_with_a_quote_out_asks_for_the_quote_not_a_card() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    create_owner(&state, org.id).await;

    handle_billing(
        &state,
        org.id,
        BillingOperation::TrialWillEnd {
            plan: get_self_hosted_standard_plan(),
            has_payment_method: false,
            trial_started_at: None,
            can_extend: false,
            quote_pending: true,
        },
    )
    .await;

    let sent = sent(dir.path());
    assert!(
        sent.contains(&campaign("self_hosted_trial_ending_quote")),
        "{sent}"
    );
    assert!(
        !sent.contains(&campaign("self_hosted_trial_ending_no_payment")),
        "{sent}"
    );
}

/// Every failed attempt is emailed, on Cloud and license plans alike.
#[tokio::test]
async fn every_failed_payment_attempt_is_emailed() {
    for (plan, slug) in [
        (get_enterprise_plan(), "payment_failed"),
        (
            get_self_hosted_standard_plan(),
            "self_hosted_payment_failed",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
        let org = create_org(&state, plan, Some(whole_seconds_from_now(0))).await;
        create_owner(&state, org.id).await;
        for attempt_count in 1..=3 {
            fail_payment(&state, org.id, plan, attempt_count).await;
        }
        assert_eq!(count(dir.path(), slug), 3, "{slug}");
    }
}

/// The license email names the day the key stops, and once that day has passed says the key has
/// stopped: Stripe keeps retrying for longer than the key keeps working.
#[tokio::test]
async fn a_failed_license_payment_says_whether_the_key_still_works() {
    for (paid_through_days, works) in [(0, true), (-20, false)] {
        let dir = tempfile::tempdir().unwrap();
        let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
        let plan = get_self_hosted_standard_plan();
        let paid_through = whole_seconds_from_now(paid_through_days);
        let org = create_org(&state, plan, Some(paid_through)).await;
        create_owner(&state, org.id).await;
        fail_payment(&state, org.id, plan, 2).await;

        let sent = sent(dir.path());
        let stops = format_timestamp(org.license_lockout_at().unwrap());
        assert!(sent.contains(&stops), "{stops} not in {sent}");
        assert_eq!(sent.contains("has stopped working"), !works, "{sent}");
    }
}

async fn fail_payment(state: &AppState, org_id: Uuid, plan: BillingPlan, attempt_count: u32) {
    handle_billing(
        state,
        org_id,
        BillingOperation::PaymentFailed {
            invoice_id: "in_failed".to_string().into(),
            amount_cents: 1_000,
            plan,
            attempt_count,
        },
    )
    .await;
}

/// The license-ended, trial and cancellation emails name the day the server goes read-only, 14 days after the paid
/// or trialed period. A card that keeps failing ends the subscription after that day, and the
/// license-ended email then says the key has stopped.
#[tokio::test]
async fn license_emails_name_the_day_the_server_goes_read_only() {
    let plan = get_self_hosted_standard_plan();
    let ended = |was_trialing| BillingOperation::SubscriptionCancelled {
        plan,
        reason_code: None,
        stripe_feedback: None,
        stripe_reason: None,
        internal_reason: None.into(),
        comment: None.into(),
        period_end: crate::server::shared::clock::now(),
        was_trialing,
        mrr_amount_cents: 0,
        tenure_days: 14,
        license_key_type: Some(LicenseKeyType::Online),
        defaulted: false,
    };
    let trial_ending = |quote_pending| BillingOperation::TrialWillEnd {
        plan,
        has_payment_method: false,
        trial_started_at: None,
        can_extend: false,
        quote_pending,
    };
    let extended = |cancellation_scheduled| BillingOperation::TrialExtended {
        plan,
        days_added: 7,
        new_trial_end: whole_seconds_from_now(3),
        source: TrialExtensionSource::User,
        has_payment_method: false,
        cancellation_scheduled,
    };
    let cancelling = BillingOperation::CancellationInitiated {
        plan: Some(plan),
        reason_code: None,
        stripe_feedback: None,
        stripe_reason: None,
        comment: None.into(),
        save_offer_shown: vec![],
        save_offer_redeemed: None,
        planned_period_end: whole_seconds_from_now(30),
        subscription_id: String::new(),
    };
    for (operation, paid_through_days, works) in [
        (cancelling, 30, true),
        (ended(false), 0, true),
        (ended(true), 0, true),
        (ended(false), -20, false),
        (trial_ending(false), 3, true),
        (trial_ending(true), 3, true),
        (extended(false), 3, true),
        (extended(true), 3, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
        let paid_through = whole_seconds_from_now(paid_through_days);
        let mut org = create_org(&state, plan, Some(paid_through)).await;
        // A server has checked in, so the emails say what happens to it.
        org.base.license_checkin_at = Some(crate::server::shared::clock::now());
        state
            .services
            .organization_service
            .update(
                &mut org,
                AuthenticatedEntity::System,
                UpdateReason::EntityRequested,
            )
            .await
            .unwrap();
        create_owner(&state, org.id).await;
        let name = format!("{operation:?}");
        handle_billing(&state, org.id, operation).await;

        let sent = sent(dir.path());
        let read_only_from = format_timestamp(org.license_lockout_at().unwrap());
        assert!(sent.contains(&read_only_from), "{name}: {sent}");
        assert_eq!(
            sent.contains(&format!("works until {read_only_from}"))
                || sent.contains(&format!("working until {read_only_from}")),
            works,
            "{name}: {sent}"
        );
    }
}

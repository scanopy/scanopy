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

use super::self_hosted_licensing::{create_org, reload, test_state_with_email_dir};
use super::{daemon, host, site, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{
    get_enterprise_plan, get_free_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::types::base::{BillingPlan, PlanConfig};
use crate::server::config::{AppState, DeploymentType};
use crate::server::daemons::r#impl::api::DaemonHealth;
use crate::server::email::EmailService;
use crate::server::email::logging::LoggingEmailProvider;
use crate::server::issues::types::{Issue, IssueEntry};
use crate::server::license::handlers::{
    create_license_key, get_current_license_key, rotate_license_key,
};
use crate::server::license::types::LicenseKeyType;
use crate::server::shared::events::traits::{Event, OrgScope, Subscriber};
use crate::server::shared::events::types::BillingOperation;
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

/// Everything the logging transport wrote, joined. Tests match on the
/// `utm_campaign` slug in the rendered links, never on copy.
pub(super) fn sent(dir: &Path) -> String {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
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
    let services = &state.services;
    EmailService::new(
        Box::new(LoggingEmailProvider::new(Some(dir.to_path_buf()))),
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
            has_payment_method: true,
            trial_started_at: None,
            can_extend: true,
        },
    )
    .await;

    let sent = sent(dir.path());
    assert!(
        sent.contains(&campaign("trial_ending_has_payment")),
        "{sent}"
    );
    assert!(!sent.contains(&campaign("self_hosted_")), "{sent}");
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
        internal_reason: None,
        comment: None,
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
            internal_reason: None,
            comment: None,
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

/// A self-hosted plan with two included sites, so two site rows are at
/// the limit. (`check_plan_limits` ignores limits of one or less.)
fn self_hosted_plan_with_two_sites() -> BillingPlan {
    BillingPlan::SelfHostedStandard(PlanConfig {
        included_sites: Some(2),
        ..get_self_hosted_standard_plan().config()
    })
}

#[tokio::test]
async fn plan_limit_emails_skip_the_cloud_license_org_and_reach_the_customers_own_server() {
    let cloud_dir = tempfile::tempdir().unwrap();
    let own_server_dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, self_hosted_plan_with_two_sites(), None).await;
    create_owner(&state, org.id).await;
    for name in ["Office", "Warehouse"] {
        let mut site = site(&org.id);
        site.base.name = name.to_string();
        state
            .services
            .site_service
            .create(site, AuthenticatedEntity::System)
            .await
            .unwrap();
    }
    let notifications_before = reload(&state, org.id).await.base.notifications;

    // On the cloud app the limit describes the customer's own server, so
    // nothing is sent and the ratchet is left for a later move back to cloud.
    email_service_for(&state, cloud_dir.path(), DeploymentType::Cloud)
        .check_plan_limits(org.id, false)
        .await
        .unwrap();
    assert_eq!(sent(cloud_dir.path()), "");
    assert_eq!(
        reload(&state, org.id).await.base.notifications,
        notifications_before
    );

    // The customer's own server holds the very same plan, and there the limit
    // is real.
    email_service_for(&state, own_server_dir.path(), DeploymentType::Commercial)
        .check_plan_limits(org.id, false)
        .await
        .unwrap();
    assert!(
        sent(own_server_dir.path()).contains(&campaign("plan_limit_")),
        "{}",
        sent(own_server_dir.path())
    );
}

/// An unreachable daemon's Issue, for a daemon on `site_id`.
fn unreachable_issue(daemon_id: Uuid, site_id: Uuid) -> IssueEntry {
    IssueEntry::new(Issue::DaemonHealth {
        daemon_id,
        name: "edge-01".to_string(),
        site_id,
        health: DaemonHealth::Unreachable,
        sunset: None,
    })
}

/// A license-plan org gets the Issue email on Scanopy Cloud, where its server limit alerts, and on
/// its own server. What Cloud lists for it is its account's Issues only
/// ([`IssueContext::account_only`](crate::server::issues::items::IssueContext::account_only)).
#[tokio::test]
async fn issue_emails_reach_the_cloud_license_org_and_its_own_server() {
    let cloud_dir = tempfile::tempdir().unwrap();
    let own_server_dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    create_owner(&state, org.id).await;
    let site = state
        .services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let entry = unreachable_issue(Uuid::new_v4(), site.id);
    let issues = &state.services.issue_service;

    let limit = IssueEntry::new(Issue::LicenseInstanceLimit {
        active: 2,
        limit: 1,
    });
    issues
        .send_issue_alert(
            &org,
            &[&limit],
            &[],
            &email_service_for(&state, cloud_dir.path(), DeploymentType::Cloud),
        )
        .await
        .unwrap();
    assert!(
        sent(cloud_dir.path()).contains("tab=license"),
        "{}",
        sent(cloud_dir.path())
    );

    issues
        .send_issue_alert(
            &org,
            &[&entry],
            &[],
            &email_service_for(&state, own_server_dir.path(), DeploymentType::Commercial),
        )
        .await
        .unwrap();
    assert!(
        sent(own_server_dir.path()).contains(&campaign("issue_alert")),
        "{}",
        sent(own_server_dir.path())
    );
}

/// One Issue email per sweep reaches the owner and the installer of each daemon it names, and
/// skips a recipient who turned `issue_alerts` off.
#[tokio::test]
async fn an_issue_email_reaches_the_owner_and_installers_with_issue_alerts_on() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    create_owner(&state, org.id).await;
    let site = state
        .services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();

    let installer = |address: &str, issue_alerts: bool| {
        let mut member = user(&org.id);
        member.base.email = EmailAddress::new_unchecked(address);
        member.base.permissions = UserOrgPermissions::Member;
        member.base.email_settings.issue_alerts = issue_alerts;
        member
    };
    let mut entries = Vec::new();
    for (address, issue_alerts) in [
        ("installer@example.test", true),
        ("quiet@example.test", false),
    ] {
        let member = state
            .services
            .user_service
            .create(
                installer(address, issue_alerts),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        let daemon_host = state
            .services
            .host_service
            .create(host(&site.id), AuthenticatedEntity::System)
            .await
            .unwrap();
        let mut d = daemon(&site.id, &daemon_host.id);
        d.base.user_id = member.id;
        let d = state
            .services
            .daemon_service
            .create(d, AuthenticatedEntity::System)
            .await
            .unwrap();
        entries.push(unreachable_issue(d.id, site.id));
    }

    state
        .services
        .issue_service
        .send_issue_alert(
            &org,
            &entries.iter().collect::<Vec<_>>(),
            &[],
            &email_service_for(&state, dir.path(), DeploymentType::Commercial),
        )
        .await
        .unwrap();
    let sent = sent(dir.path());
    assert!(sent.contains("To: owner@example.test"), "{sent}");
    assert!(sent.contains("To: installer@example.test"), "{sent}");
    assert!(!sent.contains("To: quiet@example.test"), "{sent}");
    // One email per recipient, written as an .html and a .txt file.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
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
    let client = reqwest::Client::new();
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

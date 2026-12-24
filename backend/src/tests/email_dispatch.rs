//! The email dispatch pass against a real database: each scheduled email goes out once, however
//! many passes run, and the claims hold when two containers run a pass at the same moment.

use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use email_address::EmailAddress;
use uuid::Uuid;

use super::paid_subscription::save;
use super::self_hosted_license_emails::{
    campaign, create_owner, email_service_for, email_service_with,
};
use super::self_hosted_licensing::{
    create_org, reload, test_state_with_email_dir, whole_seconds_from_now,
};
use super::terms_notices::DeferringRelay;
use super::{daemon, host, site, user};
use crate::server::auth::access::Assignment;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_plus_plan};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::{BillingPlan, PlanConfig, PlanStatus};
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::EmailService;
use crate::server::email::dispatch::EmailDispatchService;
use crate::server::email::rate_limit;
use crate::server::email::transport::SES_MESSAGE_TAGS;
use crate::server::issues::service::IssueService;
use crate::server::license::types::LicenseKeyType;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::site_assignments::r#impl::base::Principal;
use crate::server::users::r#impl::base::User;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// A dispatcher over the state's own services, sending through a logging transport that writes to
/// `dir`, as `deployment_type` would.
pub(super) fn dispatch_for(
    state: &AppState,
    dir: &Path,
    deployment_type: DeploymentType,
) -> EmailDispatchService {
    dispatch_with(state, email_service_for(state, dir, deployment_type))
}

/// A dispatcher over the state's own services, sending through `email_service`.
pub(super) fn dispatch_with(state: &AppState, email_service: EmailService) -> EmailDispatchService {
    dispatch_billed(state, email_service, None)
}

/// [`dispatch_with`], reading what Stripe will charge from `billing_service`.
pub(super) fn dispatch_billed(
    state: &AppState,
    email_service: EmailService,
    billing_service: Option<Arc<BillingService>>,
) -> EmailDispatchService {
    let issue_service = state.services.issue_service.clone();
    dispatch_reading(state, email_service, billing_service, issue_service)
}

/// [`dispatch_billed`], reading the Issues from `issue_service`.
pub(super) fn dispatch_reading(
    state: &AppState,
    email_service: EmailService,
    billing_service: Option<Arc<BillingService>>,
    issue_service: Arc<IssueService>,
) -> EmailDispatchService {
    let services = &state.services;
    let deployment_type = email_service.deployment_type;
    EmailDispatchService::new(
        Some(Arc::new(email_service)),
        billing_service,
        services.organization_service.clone(),
        services.user_service.clone(),
        services.daemon_service.clone(),
        services.site_service.clone(),
        services.host_service.clone(),
        issue_service,
        services.setup_service.clone(),
        services.access_service.clone(),
        deployment_type,
        rate_limit::per_second(1000),
    )
}

/// How many emails of `slug` the logging transport wrote. It writes each email as an `.html` and
/// a `.txt` file, so only the `.html` files are read.
pub(super) fn count(dir: &Path, slug: &str) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "html"))
        .filter(|path| {
            std::fs::read_to_string(path)
                .unwrap()
                .contains(&campaign(slug))
        })
        .count()
}

fn emails(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "html")
        })
        .count()
}

async fn owner(state: &AppState) -> User {
    state
        .services
        .user_service
        .get_by_email(&EmailAddress::new_unchecked("owner@example.test"))
        .await
        .unwrap()
        .unwrap()
}

/// Store `user_id`'s `role` on `site_ids`, as signup and invites do. The dispatcher sends each
/// recipient only the Issues the access a session of theirs holds can read.
pub(super) async fn grant(
    state: &AppState,
    user_id: Uuid,
    role: UserOrgPermissions,
    site_ids: &[Uuid],
) {
    state
        .services
        .access_service
        .set_access(
            Principal::User(user_id),
            role,
            &Assignment::for_person(role, site_ids),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
}

/// An unreachable daemon on `site_id`, installed by `user_id`.
pub(super) async fn create_unreachable_daemon(state: &AppState, site_id: Uuid, user_id: Uuid) {
    let services = &state.services;
    let daemon_host = services
        .host_service
        .create(host(&site_id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let mut unreachable = daemon(&site_id, &daemon_host.id);
    unreachable.base.user_id = user_id;
    unreachable.base.is_unreachable = true;
    services
        .daemon_service
        .create(unreachable, AuthenticatedEntity::System)
        .await
        .unwrap();
}

/// Two dispatchers' passes at once, as two containers run them.
async fn concurrent_passes(dispatchers: &[EmailDispatchService], now: DateTime<Utc>) {
    let results =
        futures::future::join_all(dispatchers.iter().map(|dispatch| dispatch.run_pass(now))).await;
    for result in results {
        result.unwrap();
    }
}

/// An org with an unreachable daemon, installed by its owner: a Critical Issue, which alerts as
/// soon as the sweep opens it.
async fn org_with_unreachable_daemon(state: &AppState) -> Organization {
    let org = create_org(state, get_enterprise_plan(), None).await;
    create_owner(state, org.id).await;
    let site = state
        .services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let owner_id = owner(state).await.id;
    grant(state, owner_id, UserOrgPermissions::Owner, &[]).await;
    create_unreachable_daemon(state, site.id, owner_id).await;
    org
}

/// An alert and the first weekly digest due together go out as one digest carrying the alert,
/// once, though two passes run at once and a third follows.
#[tokio::test]
async fn concurrent_passes_send_one_digest_carrying_the_alert() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = org_with_unreachable_daemon(&state).await;
    let now = crate::server::shared::clock::now();
    state.services.issue_service.sweep_all(now).await.unwrap();

    let dispatchers: Vec<_> = (0..2)
        .map(|_| dispatch_for(&state, dir.path(), DeploymentType::Commercial))
        .collect();
    concurrent_passes(&dispatchers, now).await;
    assert_eq!(emails(dir.path()), 1);
    assert_eq!(count(dir.path(), "issue_digest"), 1);
    let notifications = reload(&state, org.id).await.base.notifications;
    assert_eq!(notifications.issue_digest_sent_at, Some(now));
    assert_eq!(notifications.issues_reported.len(), 1);

    // Nothing new is due an hour later.
    dispatchers[0]
        .run_pass(now + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(emails(dir.path()), 1);
}

/// With the digest already sent this week, the alert goes out alone, to the owner and each
/// installer, and skips a recipient who turned Issue alerts off.
#[tokio::test]
async fn an_alert_reaches_the_owner_and_installers_with_issue_alerts_on() {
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
    grant(
        &state,
        owner(&state).await.id,
        UserOrgPermissions::Owner,
        &[],
    )
    .await;
    for (address, issue_alerts) in [
        ("installer@example.test", true),
        ("quiet@example.test", false),
    ] {
        let mut member = user(&org.id);
        member.base.email = EmailAddress::new_unchecked(address);
        member.base.permissions = UserOrgPermissions::Member;
        member.base.email_settings.issue_alerts = issue_alerts;
        let member = state
            .services
            .user_service
            .create(member, AuthenticatedEntity::System)
            .await
            .unwrap();
        grant(&state, member.id, UserOrgPermissions::Member, &[site.id]).await;
        create_unreachable_daemon(&state, site.id, member.id).await;
    }
    let now = crate::server::shared::clock::now();
    state.services.issue_service.sweep_all(now).await.unwrap();
    state
        .services
        .organization_service
        .modify(
            org.id,
            AuthenticatedEntity::System,
            UpdateReason::OrganizationNotificationRecorded,
            |org| org.base.notifications.issue_digest_sent_at = Some(now),
        )
        .await
        .unwrap();

    dispatch_for(&state, dir.path(), DeploymentType::Commercial)
        .run_pass(now)
        .await
        .unwrap();
    let sent = super::self_hosted_license_emails::sent(dir.path());
    assert!(sent.contains("To: owner@example.test"), "{sent}");
    assert!(sent.contains("To: installer@example.test"), "{sent}");
    assert!(!sent.contains("To: quiet@example.test"), "{sent}");
    assert_eq!(count(dir.path(), "issue_alert"), 2);
}

/// A self-hosted plan with two included sites, so two site rows are at the limit. A limit of one
/// or less never sends.
fn self_hosted_plan_with_two_sites() -> BillingPlan {
    BillingPlan::SelfHostedPlus(PlanConfig {
        included_sites: Some(2),
        ..get_self_hosted_plus_plan().config()
    })
}

/// An air-gapped key near its end and a plan limit reached, both for one owner: each goes out
/// once, the air-gap warning first, under passes that run two at a time.
#[tokio::test]
async fn air_gap_and_plan_limit_claims_hold_under_concurrent_passes() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(
        &state,
        self_hosted_plan_with_two_sites(),
        Some(whole_seconds_from_now(7)),
    )
    .await;
    create_owner(&state, org.id).await;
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

    let dispatchers: Vec<_> = (0..2)
        .map(|_| dispatch_for(&state, dir.path(), DeploymentType::Commercial))
        .collect();
    let now = crate::server::shared::clock::now();
    concurrent_passes(&dispatchers, now).await;
    assert_eq!(count(dir.path(), "airgap_expiring"), 1);
    assert_eq!(count(dir.path(), "plan_limit_reached"), 0);

    for hours in 1..=3 {
        concurrent_passes(&dispatchers, now + Duration::hours(hours)).await;
    }
    assert_eq!(count(dir.path(), "airgap_expiring"), 1);
    assert_eq!(count(dir.path(), "plan_limit_reached"), 1);
}

/// On Scanopy Cloud a license-plan org's limits describe its own server, so the pass sends no
/// limit email there and leaves the marker for a later move back to a cloud plan.
#[tokio::test]
async fn plan_limits_skip_the_cloud_license_org() {
    let dir = tempfile::tempdir().unwrap();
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
    let before = reload(&state, org.id).await.base.notifications;

    dispatch_for(&state, dir.path(), DeploymentType::Cloud)
        .run_pass(crate::server::shared::clock::now())
        .await
        .unwrap();
    assert_eq!(count(dir.path(), "plan_limit_reached"), 0);
    assert_eq!(
        reload(&state, org.id).await.base.notifications.sites,
        before.sites
    );
}

/// The Setup digest waits until the org is two days old, then goes weekly while a first step is
/// open.
#[tokio::test]
async fn the_setup_digest_goes_weekly_from_day_two() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    create_owner(&state, org.id).await;
    let dispatch = dispatch_for(&state, dir.path(), DeploymentType::Commercial);
    let created = org.created_at;
    // Two passes an hour apart at each step, so an email of higher priority due the same day
    // can't hold the digest back.
    let passes = |day: i64| {
        let dispatch = &dispatch;
        async move {
            for hour in 0..2 {
                dispatch
                    .run_pass(created + Duration::days(day) + Duration::hours(hour))
                    .await
                    .unwrap();
            }
        }
    };

    passes(1).await;
    assert_eq!(count(dir.path(), "setup_digest"), 0);
    passes(2).await;
    assert_eq!(count(dir.path(), "setup_digest"), 1);
    passes(5).await;
    assert_eq!(count(dir.path(), "setup_digest"), 1);
    passes(10).await;
    assert_eq!(count(dir.path(), "setup_digest"), 2);
}

/// An org on a trial that ends at `trial_end`, with a card on file and a Stripe customer.
pub(super) async fn converting_org(state: &AppState, trial_end: DateTime<Utc>) -> Organization {
    let mut org = create_org(state, get_self_hosted_plus_plan(), None).await;
    create_owner(state, org.id).await;
    org.base.plan_status = Some(PlanStatus::Trialing);
    org.base.has_payment_method = true;
    org.base.stripe_customer_id = Some("cus_converting".to_string());
    org.base.trial_end_date = Some(trial_end);
    save(state, &mut org).await;
    org
}

/// The first-charge notice goes out once for a trial end, tagged with what a dispute needs, and
/// once more for the later end an extension sets.
#[tokio::test]
async fn a_first_charge_notice_goes_out_once_per_trial_end() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let trial_end = whole_seconds_from_now(5);
    let org = converting_org(&state, trial_end).await;
    let slug = "self_hosted_trial_ending_has_payment";
    let dispatch = dispatch_for(&state, dir.path(), DeploymentType::Cloud);
    let now = crate::server::shared::clock::now();

    for hour in 0..2 {
        dispatch
            .run_pass(now + Duration::hours(hour))
            .await
            .unwrap();
    }
    assert_eq!(count(dir.path(), slug), 1);
    let html = super::self_hosted_license_emails::sent(dir.path());
    let tags = html
        .lines()
        .find(|line| line.starts_with(SES_MESSAGE_TAGS) && line.contains(slug))
        .expect("a cloud send carries SES tags");
    for tag in [
        "record=billing".to_string(),
        "customer=cus_converting".to_string(),
        format!("org_id={}", org.id),
        format!(
            "plan_price_cents={}",
            get_self_hosted_plus_plan().config().base_cents
        ),
        format!("charge_date={}", trial_end.format("%Y-%m-%d")),
    ] {
        assert!(tags.contains(&tag), "{tag} not in {tags}");
    }

    let extended = whole_seconds_from_now(12);
    let mut org = reload(&state, org.id).await;
    org.base.trial_end_date = Some(extended);
    save(&state, &mut org).await;
    dispatch.run_pass(now + Duration::hours(2)).await.unwrap();
    assert_eq!(count(dir.path(), slug), 1, "12 days out");
    dispatch.run_pass(now + Duration::days(6)).await.unwrap();
    assert_eq!(count(dir.path(), slug), 2, "6 days out");
}

/// A first-charge notice the relay defers goes back to due, so the next pass sends it.
#[tokio::test]
async fn a_first_charge_notice_the_relay_defers_is_sent_on_the_next_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = converting_org(&state, whole_seconds_from_now(5)).await;
    let now = crate::server::shared::clock::now();

    dispatch_with(
        &state,
        email_service_with(&state, Box::new(DeferringRelay), DeploymentType::Cloud),
    )
    .run_pass(now)
    .await
    .unwrap();
    let notifications = reload(&state, org.id).await.base.notifications;
    assert_eq!(notifications.trial_notice_sent_for, None);

    dispatch_for(&state, dir.path(), DeploymentType::Cloud)
        .run_pass(now)
        .await
        .unwrap();
    assert_eq!(count(dir.path(), "self_hosted_trial_ending_has_payment"), 1);
}

/// A self-hosted server has no Stripe subscription of its own: no notice, and no SES tags on what
/// it does send.
#[tokio::test]
async fn a_self_hosted_server_sends_no_first_charge_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    converting_org(&state, whole_seconds_from_now(5)).await;
    dispatch_for(&state, dir.path(), DeploymentType::Commercial)
        .run_pass(crate::server::shared::clock::now())
        .await
        .unwrap();
    let sent = super::self_hosted_license_emails::sent(dir.path());
    assert!(!sent.contains(&campaign("self_hosted_trial_ending_has_payment")));
    assert!(!sent.contains(SES_MESSAGE_TAGS), "{sent}");
}

/// An air-gapped key's owner is warned before it stops whether or not the subscription renews.
/// The warning names a charge only when one is coming.
#[tokio::test]
async fn an_air_gapped_key_notice_names_a_charge_only_when_one_is_coming() {
    for (status, has_payment_method, renews) in [
        (PlanStatus::Active, true, true),
        (PlanStatus::PendingCancellation, true, false),
        (PlanStatus::Trialing, false, false),
    ] {
        let (state, _container) = test_state_with_email_dir(None).await;
        let dir = tempfile::tempdir().unwrap();
        let mut org = create_org(&state, get_self_hosted_plus_plan(), None).await;
        create_owner(&state, org.id).await;
        org.base.plan_status = Some(status);
        org.base.has_payment_method = has_payment_method;
        org.base.license_key_type = Some(LicenseKeyType::Offline);
        org.base.license_paid_through = Some(whole_seconds_from_now(5));
        save(&state, &mut org).await;

        dispatch_for(&state, dir.path(), DeploymentType::Cloud)
            .run_pass(crate::server::shared::clock::now())
            .await
            .unwrap();
        assert_eq!(count(dir.path(), "airgap_expiring"), 1, "{status:?}");
        let sent = super::self_hosted_license_emails::sent(dir.path());
        let tags = sent
            .lines()
            .find(|line| line.starts_with(SES_MESSAGE_TAGS) && line.contains("airgap_expiring"))
            .unwrap();
        assert_eq!(tags.contains("charge_date="), renews, "{status:?}: {tags}");
        assert_eq!(
            tags.contains("plan_price_cents="),
            renews,
            "{status:?}: {tags}"
        );
    }
}

//! The email dispatch pass against a real database: each scheduled email goes out once, however
//! many passes run, and the claims hold when two containers run a pass at the same moment.

use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use email_address::EmailAddress;
use uuid::Uuid;

use super::self_hosted_license_emails::{campaign, create_owner, email_service_for};
use super::self_hosted_licensing::{
    create_org, reload, test_state_with_email_dir, whole_seconds_from_now,
};
use super::{daemon, host, site, user};
use crate::server::auth::access::Assignment;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_plus_plan};
use crate::server::billing::types::base::{BillingPlan, PlanConfig};
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::EmailService;
use crate::server::email::dispatch::EmailDispatchService;
use crate::server::email::rate_limit;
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
    let services = &state.services;
    let deployment_type = email_service.deployment_type;
    EmailDispatchService::new(
        Some(Arc::new(email_service)),
        services.organization_service.clone(),
        services.user_service.clone(),
        services.daemon_service.clone(),
        services.site_service.clone(),
        services.host_service.clone(),
        services.issue_service.clone(),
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
async fn grant(state: &AppState, user_id: Uuid, role: UserOrgPermissions, site_ids: &[Uuid]) {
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
    let daemon_host = state
        .services
        .host_service
        .create(host(&site.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let owner_id = owner(state).await.id;
    grant(state, owner_id, UserOrgPermissions::Owner, &[]).await;
    let mut unreachable = daemon(&site.id, &daemon_host.id);
    unreachable.base.user_id = owner_id;
    unreachable.base.is_unreachable = true;
    state
        .services
        .daemon_service
        .create(unreachable, AuthenticatedEntity::System)
        .await
        .unwrap();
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
        let daemon_host = state
            .services
            .host_service
            .create(host(&site.id), AuthenticatedEntity::System)
            .await
            .unwrap();
        let mut unreachable = daemon(&site.id, &daemon_host.id);
        unreachable.base.user_id = member.id;
        unreachable.base.is_unreachable = true;
        state
            .services
            .daemon_service
            .create(unreachable, AuthenticatedEntity::System)
            .await
            .unwrap();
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

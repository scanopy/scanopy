//! Deleting inactive organizations on Scanopy Cloud: the 30-day and 7-day notices, deletion, the
//! confirmation, and what keeps an organization (a sign-in, a live subscription, the demo plan, a
//! self-hosted server). Also: sign-ins recorded, and license check-ins expired after 12 months.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;

use anyhow::Error;
use async_trait::async_trait;
use axum::extract::State;
use axum_client_ip::ClientIp;
use axum_extra::extract::Host;
use chrono::{DateTime, Duration, Months, Utc};
use email_address::EmailAddress;
use strum::IntoEnumIterator;
use tower_sessions::Session;
use tower_sessions_memory_store::MemoryStore;
use uuid::Uuid;

use super::email_dispatch::count;
use super::self_hosted_license_emails::email_service_for;
use super::self_hosted_licensing::{cloud_test_state, reload, test_state_with_email_dir};
use super::{organization, user};
use crate::server::auth::handlers::session::login;
use crate::server::auth::r#impl::api::LoginRequest;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::service::hash_password;
use crate::server::billing::types::base::{BillingPlan, PlanStatus};
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::messages::Email;
use crate::server::email::service::EmailService;
use crate::server::email::transport::EmailTransport;
use crate::server::license::instances::service::CheckIn;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::organizations::r#impl::inactivity::{
    FINAL_NOTICE_DAYS, FIRST_NOTICE_DAYS, inactive_at,
};
use crate::server::organizations::lifecycle::OrganizationLifecycleService;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::{Storable, Storage};
use crate::server::shared::types::api::ApiJson;
use crate::server::users::r#impl::base::{User, UserBase};
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const NOTICE_30: &str = "inactive_org_notice_30";
const NOTICE_7: &str = "inactive_org_notice_7";
const DELETED: &str = "inactive_org_deleted";

/// A transport that refuses every email.
struct Refusing;

#[async_trait]
impl EmailTransport for Refusing {
    async fn send(
        &self,
        _: EmailAddress,
        _: &dyn Email,
        _: &str,
        _: bool,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Result<(), Error> {
        Err(anyhow::anyhow!("mail server down"))
    }
}

/// The lifecycle service over the state's own services, with `email_service` and
/// `deployment_type`.
fn lifecycle_with(
    state: &AppState,
    email_service: EmailService,
    deployment_type: DeploymentType,
) -> OrganizationLifecycleService {
    let services = &state.services;
    OrganizationLifecycleService {
        organization_service: services.organization_service.clone(),
        user_service: services.user_service.clone(),
        tag_service: services.tag_service.clone(),
        tag_group_service: services.tag_group_service.clone(),
        site_service: services.site_service.clone(),
        user_api_key_service: services.user_api_key_service.clone(),
        invite_service: services.invite_service.clone(),
        credential_service: services.credential_service.clone(),
        license_instance_service: services.license_instance_service.clone(),
        email_service: Some(Arc::new(email_service)),
        billing_service: None,
        event_bus: services.event_bus.clone(),
        deployment_type,
    }
}

/// The Cloud lifecycle service, writing emails to `dir`.
fn cloud_lifecycle(state: &AppState, dir: &Path) -> OrganizationLifecycleService {
    lifecycle_with(
        state,
        email_service_for(state, dir, DeploymentType::Cloud),
        DeploymentType::Cloud,
    )
}

/// The Cloud lifecycle service with every email refused.
fn refusing_lifecycle(state: &AppState) -> OrganizationLifecycleService {
    let services = &state.services;
    let email_service = EmailService::new(
        Box::new(Refusing),
        services.user_service.clone(),
        services.organization_service.clone(),
        services.host_service.clone(),
        services.site_service.clone(),
        services.service_service.clone(),
        services.daemon_service.clone(),
        services.license_instance_service.clone(),
        "https://app.example.test".to_string(),
        DeploymentType::Cloud,
    );
    lifecycle_with(state, email_service, DeploymentType::Cloud)
}

/// A whole-second instant, so it round-trips through Postgres exactly.
fn instant(days_from_now: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(
        (crate::server::shared::clock::now() + Duration::days(days_from_now)).timestamp(),
        0,
    )
    .unwrap()
}

/// An organization on `plan` with `status`, and two users who last signed in at `last_login_at`.
async fn org_with_users(
    state: &AppState,
    plan: BillingPlan,
    status: Option<PlanStatus>,
    last_login_at: DateTime<Utc>,
) -> Organization {
    let mut org = organization();
    org.base.plan = plan;
    org.base.plan_status = status;
    let org = state
        .services
        .organization_service
        .create(org, AuthenticatedEntity::System)
        .await
        .unwrap();
    for (i, permissions) in [UserOrgPermissions::Owner, UserOrgPermissions::Member]
        .into_iter()
        .enumerate()
    {
        let mut member = user(&org.id);
        member.base.email = EmailAddress::new_unchecked(format!("user{i}-{}@example.test", org.id));
        member.base.permissions = permissions;
        member.base.email_verified = true;
        member.base.last_login_at = last_login_at;
        state
            .services
            .user_service
            .create(member, AuthenticatedEntity::System)
            .await
            .unwrap();
    }
    org
}

fn free() -> BillingPlan {
    crate::server::billing::plans::get_free_plan()
}

async fn users_of(state: &AppState, organization_id: Uuid) -> Vec<User> {
    state
        .services
        .user_service
        .get_all(StorableFilter::<User>::new_from_org_id(&organization_id))
        .await
        .unwrap()
}

async fn exists(state: &AppState, organization_id: Uuid) -> bool {
    state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await
        .unwrap()
        .is_some()
}

#[tokio::test]
async fn an_inactive_free_org_is_warned_twice_then_deleted_and_told() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let lifecycle = cloud_lifecycle(&state, dir.path());
    let login = instant(-800);
    let org = org_with_users(&state, free(), None, login).await;
    let deletion = inactive_at(login);
    let first_due = deletion - Duration::days(FIRST_NOTICE_DAYS);
    let final_due = deletion - Duration::days(FINAL_NOTICE_DAYS);

    lifecycle
        .sweep_inactive_organizations(first_due - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_30), 0, "not due yet");

    lifecycle
        .sweep_inactive_organizations(first_due)
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_30), 2, "one per user");
    lifecycle
        .sweep_inactive_organizations(first_due + Duration::days(1))
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_30), 2, "sent once");
    assert_eq!(count(dir.path(), NOTICE_7), 0);

    lifecycle
        .sweep_inactive_organizations(final_due)
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_7), 2);

    lifecycle
        .sweep_inactive_organizations(deletion - Duration::seconds(1))
        .await
        .unwrap();
    assert!(exists(&state, org.id).await, "not before the date");

    lifecycle
        .sweep_inactive_organizations(deletion)
        .await
        .unwrap();
    assert!(!exists(&state, org.id).await);
    assert!(users_of(&state, org.id).await.is_empty());
    assert_eq!(count(dir.path(), DELETED), 2, "every former user is told");
}

/// A notice whose emails all failed isn't recorded, so deletion waits for one that went out and
/// then the full 30 days after it.
#[tokio::test]
async fn a_failed_notice_holds_deletion_until_one_goes_out() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let login = instant(-800);
    let org = org_with_users(&state, free(), None, login).await;
    let deletion = inactive_at(login);

    let refusing = refusing_lifecycle(&state);
    refusing
        .sweep_inactive_organizations(deletion - Duration::days(FIRST_NOTICE_DAYS))
        .await
        .unwrap();
    refusing
        .sweep_inactive_organizations(deletion + Duration::days(60))
        .await
        .unwrap();
    assert!(exists(&state, org.id).await);
    assert_eq!(
        reload(&state, org.id)
            .await
            .base
            .notifications
            .inactivity_notices,
        None,
        "nothing went out, so nothing is recorded"
    );

    let lifecycle = cloud_lifecycle(&state, dir.path());
    let sent = deletion + Duration::days(61);
    lifecycle.sweep_inactive_organizations(sent).await.unwrap();
    assert_eq!(count(dir.path(), NOTICE_30), 2);
    lifecycle
        .sweep_inactive_organizations(sent + Duration::days(FIRST_NOTICE_DAYS - FINAL_NOTICE_DAYS))
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_7), 2);
    lifecycle
        .sweep_inactive_organizations(
            sent + Duration::days(FIRST_NOTICE_DAYS) - Duration::seconds(1),
        )
        .await
        .unwrap();
    assert!(exists(&state, org.id).await);
    lifecycle
        .sweep_inactive_organizations(sent + Duration::days(FIRST_NOTICE_DAYS))
        .await
        .unwrap();
    assert!(!exists(&state, org.id).await);
}

#[tokio::test]
async fn a_sign_in_after_a_notice_cancels_and_a_later_silence_warns_again() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let lifecycle = cloud_lifecycle(&state, dir.path());
    let login = instant(-800);
    let org = org_with_users(&state, free(), None, login).await;
    let first_due = inactive_at(login) - Duration::days(FIRST_NOTICE_DAYS);

    lifecycle
        .sweep_inactive_organizations(first_due)
        .await
        .unwrap();
    assert_eq!(count(dir.path(), NOTICE_30), 2);

    let member = users_of(&state, org.id).await.remove(0);
    let signed_in = first_due + Duration::days(2);
    state
        .services
        .user_service
        .record_login(&member.id, signed_in)
        .await
        .unwrap();
    lifecycle
        .sweep_inactive_organizations(first_due + Duration::days(FIRST_NOTICE_DAYS))
        .await
        .unwrap();
    assert!(exists(&state, org.id).await);
    assert_eq!(
        reload(&state, org.id)
            .await
            .base
            .notifications
            .inactivity_notices,
        None
    );
    assert_eq!(count(dir.path(), NOTICE_7), 0);

    let next_due = inactive_at(signed_in) - Duration::days(FIRST_NOTICE_DAYS);
    lifecycle
        .sweep_inactive_organizations(next_due)
        .await
        .unwrap();
    assert_eq!(
        count(dir.path(), NOTICE_30),
        4,
        "the new silence is warned again"
    );
}

/// A live subscription (a paused or cancelling one included) and the demo plan keep an
/// inactive organization, and a self-hosted server never deletes one.
#[tokio::test]
async fn subscribed_demo_and_self_hosted_orgs_are_never_warned_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let login = instant(-1000);
    let cloud_paid = BillingPlan::iter()
        .find(|plan| plan.is_stripe_managed() && plan.license_plan().is_none())
        .unwrap();
    let demo = BillingPlan::iter().find(BillingPlan::is_demo).unwrap();

    let mut kept = Vec::new();
    for status in [
        PlanStatus::Active,
        PlanStatus::Trialing,
        PlanStatus::PastDue,
        PlanStatus::Paused,
        PlanStatus::PendingCancellation,
    ] {
        kept.push(org_with_users(&state, cloud_paid, Some(status), login).await);
    }
    kept.push(org_with_users(&state, demo, None, login).await);
    let free_org = org_with_users(&state, free(), None, login).await;

    let self_hosted = lifecycle_with(
        &state,
        email_service_for(&state, dir.path(), DeploymentType::Commercial),
        DeploymentType::Commercial,
    );
    for day in [0, 30, 60] {
        self_hosted
            .sweep_inactive_organizations(instant(day))
            .await
            .unwrap();
    }
    assert!(
        exists(&state, free_org.id).await,
        "self-hosted never deletes"
    );
    assert_eq!(count(dir.path(), NOTICE_30), 0);

    let lifecycle = cloud_lifecycle(&state, dir.path());
    for day in [0, 30, 60] {
        lifecycle
            .sweep_inactive_organizations(instant(day))
            .await
            .unwrap();
    }
    assert!(!exists(&state, free_org.id).await, "the Free org goes");
    assert_eq!(
        count(dir.path(), NOTICE_30),
        2,
        "only the Free org was warned"
    );
    for org in kept {
        assert!(exists(&state, org.id).await, "{:?}", org.base.plan);
    }
}

/// An API key or a daemon still in use is not a person using Scanopy.
#[tokio::test]
async fn automation_does_not_keep_an_inactive_org() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let lifecycle = cloud_lifecycle(&state, dir.path());
    let login = instant(-800);
    let org = org_with_users(&state, free(), None, login).await;
    let owner = users_of(&state, org.id)
        .await
        .into_iter()
        .find(|u| u.base.permissions == UserOrgPermissions::Owner)
        .unwrap();

    let deletion = inactive_at(login);
    let mut key = crate::server::user_api_keys::r#impl::base::UserApiKey::new(
        crate::server::user_api_keys::r#impl::base::UserApiKeyBase {
            name: "Script".to_string(),
            user_id: owner.id,
            organization_id: org.id,
            permissions: UserOrgPermissions::Owner,
            ..Default::default()
        },
    );
    key.base.last_used = Some(deletion);
    state
        .services
        .user_api_key_service
        .storage()
        .create(&key)
        .await
        .unwrap();

    for at in [
        deletion - Duration::days(FIRST_NOTICE_DAYS),
        deletion - Duration::days(FINAL_NOTICE_DAYS),
        deletion,
    ] {
        lifecycle.sweep_inactive_organizations(at).await.unwrap();
    }
    assert!(!exists(&state, org.id).await);
}

#[tokio::test]
async fn a_password_login_records_the_sign_in() {
    let (state, _db) = test_state_with_email_dir(None).await;
    let email = "someone@example.test";
    let password = "Correct-Horse-Battery-9";

    let org = state
        .services
        .organization_service
        .create(organization(), AuthenticatedEntity::System)
        .await
        .unwrap();
    let signed_up = state
        .services
        .user_service
        .create(
            User::new(UserBase::new_password(
                EmailAddress::new_unchecked(email),
                true,
                hash_password(password).unwrap(),
                org.id,
                UserOrgPermissions::Owner,
                vec![],
                Some(crate::server::shared::clock::now()),
            )),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    let stored = |id| {
        let state = state.clone();
        async move {
            state
                .services
                .user_service
                .get_by_id(&id)
                .await
                .unwrap()
                .unwrap()
        }
    };
    let mut old = stored(signed_up.id).await;
    old.base.last_login_at = instant(-400);
    state
        .services
        .user_service
        .storage()
        .update(&mut old)
        .await
        .unwrap();

    let before = crate::server::shared::clock::now();
    let _signed_in = login(
        State(state.clone()),
        ClientIp(IP),
        Host("localhost".to_string()),
        None,
        Session::new(None, Arc::new(MemoryStore::default()), None),
        ApiJson(LoginRequest {
            email: EmailAddress::new_unchecked(email),
            password: password.to_string(),
        }),
    )
    .await
    .unwrap();
    let after = stored(signed_up.id).await;
    assert!(after.base.last_login_at >= before);
    assert_eq!(
        after.base.session_epoch, old.base.session_epoch,
        "recording the sign-in leaves the rest of the row alone"
    );
}

/// Check-ins go 12 months after the license stops working, and not a day sooner.
#[tokio::test]
async fn license_check_ins_are_deleted_twelve_months_after_the_license_ends() {
    let (state, _db) = cloud_test_state().await;
    let lifecycle = lifecycle_with(
        &state,
        email_service_for(
            &state,
            tempfile::tempdir().unwrap().path(),
            DeploymentType::Cloud,
        ),
        DeploymentType::Cloud,
    );
    let now = instant(0);

    let mut ended = Vec::new();
    for paid_through in [instant(-500), instant(-100)] {
        let mut org = organization();
        org.base.plan = BillingPlan::iter()
            .find(|plan| plan.license_plan().is_some())
            .unwrap();
        org.base.plan_status = Some(PlanStatus::Cancelled);
        org.base.license_paid_through = Some(paid_through);
        let org = state
            .services
            .organization_service
            .create(org, AuthenticatedEntity::System)
            .await
            .unwrap();
        state
            .services
            .license_instance_service
            .record_check_in(
                CheckIn {
                    organization_id: org.id,
                    instance_id: Some(Uuid::new_v4()),
                    server_version: None,
                    ip: Some(IP),
                    non_production: Some(false),
                    at: paid_through,
                    entitlement_expires_at: org.license_lockout_at(),
                },
                org.license_instance_limits(),
            )
            .await
            .unwrap();
        ended.push(org);
    }
    let instances = |org: &Organization| {
        let state = state.clone();
        let id = org.id;
        async move {
            state
                .services
                .license_instance_service
                .list(id)
                .await
                .unwrap()
        }
    };

    let long_ago = &ended[0];
    let cutoff = now.checked_sub_months(Months::new(12)).unwrap();
    let lockout = long_ago.license_lockout_at().unwrap();
    assert!(lockout < cutoff);
    lifecycle
        .expire_license_check_ins(lockout + Months::new(12) - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(instances(long_ago).await.len(), 1, "not a second early");

    lifecycle.expire_license_check_ins(now).await.unwrap();
    assert!(instances(long_ago).await.is_empty());
    assert_eq!(
        instances(&ended[1]).await.len(),
        1,
        "ended under 12 months ago"
    );
}

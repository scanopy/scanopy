//! A self-hosted server's own Issues (its license, release and settings) reach the hourly sweep
//! from what the server holds and records, with no request in hand, and Scanopy Cloud lists none
//! of the server settings' Issues.

use std::collections::BTreeSet;

use email_address::EmailAddress;
use semver::Version;
use uuid::Uuid;

use super::self_hosted_licensing::{cloud_test_state, create_org, reload, test_state_from};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::plans::get_enterprise_plan,
    config::{AppState, ServerConfig},
    github::latest_release::CACHE_KEY,
    issues::types::{IssueCategory, IssueDiscriminants as T},
    license::{key::test_support::license_token, types::LicensePlan},
    organizations::r#impl::base::Organization,
    shared::clock,
    users::r#impl::permissions::UserOrgPermissions,
};

/// The Issue types the sweep saw open on `org`.
async fn swept_types(state: &AppState, org: &Organization) -> BTreeSet<T> {
    state
        .services
        .issue_service
        .sweep_all(clock::now())
        .await
        .unwrap();
    reload(state, org.id)
        .await
        .base
        .notifications
        .issues_open
        .iter()
        .map(|open| open.key.issue_type())
        .collect()
}

/// Record the facts a request through a proxy at an address other than the public URL, and a
/// failed send, leave on the server's row.
async fn record_server_facts(state: &AppState) {
    let instances = &state.services.license_instance_service;
    let now = clock::now();
    instances
        .record_request(Some("http://10.0.0.5:60072".to_string()), true, now)
        .await
        .unwrap();
    instances
        .record_email_outcome(Some("535 authentication failed".to_string()), now)
        .await
        .unwrap();
}

/// Every Issue a self-hosted server once read on a request only is swept from what it holds:
/// its license in memory, the release check in the router's cache, and the request and email
/// facts on its `server_instance` row.
#[tokio::test]
async fn the_sweep_lists_the_servers_own_issues_with_no_request() {
    let (state, _container) = test_state_from(ServerConfig {
        license_key: Some(license_token(None, Some(LicensePlan::Plus), 5)),
        public_url: "https://scanopy.internal".to_string(),
        public_url_configured: false,
        use_secure_session_cookies: false,
        client_ip_source: None,
        smtp_relay: Some("smtp.example.test".to_string()),
        ..ServerConfig::default()
    })
    .await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    record_server_facts(&state).await;
    state
        .services
        .app_cache
        .set(CACHE_KEY, Version::new(999, 0, 0), 1)
        .await;

    let swept = swept_types(&state, &org).await;
    for issue_type in [
        T::LicenseExpiring,
        T::UpgradeAvailable,
        T::EmailDeliveryFailing,
        T::PublicUrlNotSet,
        T::DefaultDatabasePassword,
        T::InsecureSessionCookies,
        T::ClientIpSourceNotSet,
    ] {
        assert!(swept.contains(&issue_type), "{issue_type:?} in {swept:?}");
    }
}

/// Scanopy Cloud's sweep and Issues tab list none of the server settings' Issues, even with
/// facts on a `server_instance` row.
#[tokio::test]
async fn cloud_lists_no_server_setting_issues() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    record_server_facts(&state).await;
    let is_server_issue = |t: &T| t.issue_category() == IssueCategory::Server;

    let swept = swept_types(&state, &org).await;
    assert!(!swept.iter().any(is_server_issue), "{swept:?}");

    let owner = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: crate::tests::access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.test"),
        email_verified: true,
        terms_accepted_at: None,
    };
    let listed = state
        .services
        .issue_service
        .for_user(&org, &owner)
        .await
        .unwrap();
    assert!(
        !listed
            .iter()
            .map(|entry| T::from(&entry.item))
            .any(|t| is_server_issue(&t)),
        "{listed:?}"
    );
}

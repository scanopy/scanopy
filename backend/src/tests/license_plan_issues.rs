//! The Issues a license-plan org reads on Scanopy Cloud, through the real router and a real key.

use std::net::SocketAddr;

use chrono::{Duration, Utc};

use super::api_key_site_access::{serve, set_user_access, user_key_of};
use super::self_hosted_licensing::{cloud_test_state, create_org};
use super::{daemon, host, site, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_standard_plan};
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::AppState;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// An org on `plan`, trialing without a card until `trial_left` from now, with a daemon that
/// never reported a version, which is a network Issue on a Cloud plan. Returns its owner's key.
async fn trialing_org(state: &AppState, plan: BillingPlan, trial_left: Duration) -> String {
    let org = create_org(state, plan, None).await;
    let services = &state.services;
    let mut org = services
        .organization_service
        .get_by_id(&org.id)
        .await
        .unwrap()
        .unwrap();
    org.base.trial_end_date = Some(Utc::now() + trial_left);
    services
        .organization_service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    let mut owner = user(&org.id);
    owner.base.email = format!("owner-{}@example.com", org.id).parse().unwrap();
    let owner = services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    set_user_access(state, owner.id, UserOrgPermissions::Owner, &[]).await;
    let site = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let host = services
        .host_service
        .create(host(&site.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let mut daemon = daemon(&site.id, &host.id);
    daemon.base.user_id = owner.id;
    services
        .daemon_service
        .create(daemon, AuthenticatedEntity::System)
        .await
        .unwrap();
    user_key_of(
        state,
        owner.id,
        org.id,
        UserOrgPermissions::Owner,
        Some(vec![site.id]),
    )
    .await
    .1
}

/// The status and the Issue types the summary lists for `key`.
async fn summary_types(addr: SocketAddr, key: &str) -> (u16, Vec<String>) {
    let response = reqwest::Client::new()
        .get(format!("http://{addr}/api/v1/issues/summary"))
        .bearer_auth(key)
        .send()
        .await
        .unwrap();
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json().await.unwrap();
    let types = body["data"]["open"]
        .as_array()
        .map(|open| {
            open.iter()
                .map(|o| o["issue_type"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default();
    (status, types)
}

/// A license-plan org on Cloud reads its Issues list and summary, which hold its trial Issue from
/// the trial's first day and none of its network Issues, while the rest of the main app stays
/// locked to it.
#[tokio::test]
async fn a_license_plan_org_reads_only_its_billing_issues() {
    let (state, _container) = cloud_test_state().await;
    let key = trialing_org(&state, get_self_hosted_standard_plan(), Duration::days(14)).await;
    let addr = serve(&state).await;

    assert_eq!(
        summary_types(addr, &key).await,
        (200, vec!["TrialEndingWithoutPayment".to_string()])
    );

    let client = reqwest::Client::new();
    let list = client
        .get(format!("http://{addr}/api/v1/issues"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status().as_u16(), 200);
    let body = list.text().await.unwrap();
    assert!(body.contains("TrialEndingWithoutPayment"), "{body}");
    assert!(!body.contains("DaemonHealth"), "{body}");

    let hosts = client
        .get(format!("http://{addr}/api/v1/hosts"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(hosts.status().as_u16(), 403);
    let export = client
        .get(format!("http://{addr}/api/v1/issues/export/csv"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(export.status().as_u16(), 403);
}

/// A Cloud plan's trial without a card is reported in its last 3 days only, beside its network
/// Issues.
#[tokio::test]
async fn a_cloud_trial_is_reported_in_its_last_three_days() {
    let (state, _container) = cloud_test_state().await;
    let addr = serve(&state).await;

    let early = trialing_org(&state, get_enterprise_plan(), Duration::days(14)).await;
    let (status, types) = summary_types(addr, &early).await;
    assert_eq!(status, 200);
    assert!(types.contains(&"DaemonHealth".to_string()), "{types:?}");
    assert!(
        !types.contains(&"TrialEndingWithoutPayment".to_string()),
        "{types:?}"
    );

    let late = trialing_org(&state, get_enterprise_plan(), Duration::days(2)).await;
    let (_, types) = summary_types(addr, &late).await;
    assert!(
        types.contains(&"TrialEndingWithoutPayment".to_string()),
        "{types:?}"
    );
}

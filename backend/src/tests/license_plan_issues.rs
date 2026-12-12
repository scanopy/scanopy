//! The Issues a license-plan org reads on Scanopy Cloud, through the real router and a real key.

use std::net::SocketAddr;

use chrono::Duration;

use super::api_key_site_access::{serve, set_user_access, user_key_of};
use super::self_hosted_licensing::{cloud_test_state, create_org};
use super::{daemon, host, site, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_standard_plan};
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::AppState;
use crate::server::servers::service::CheckIn;
use crate::server::shared::clock;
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
    org.base.trial_end_date = Some(clock::now() + trial_left);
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
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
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

    let client = crate::server::shared::outbound::local_client()
        .build()
        .unwrap();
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
    assert_eq!(export.status().as_u16(), 200);
    let csv = export.text().await.unwrap();
    assert!(csv.contains("TrialEndingWithoutPayment"), "{csv}");
}

/// Scanopy Cloud sweeps a license-plan org: its trial Issue is recorded open and never reported
/// stuck.
#[tokio::test]
async fn the_cloud_sweep_records_a_license_plan_orgs_billing_issue() {
    use crate::server::issues::types::{IssueDiscriminants, IssueKey};

    let (state, _container) = cloud_test_state().await;
    trialing_org(&state, get_self_hosted_standard_plan(), Duration::days(14)).await;
    let services = &state.services;
    services
        .issue_service
        .sweep_all(clock::now())
        .await
        .unwrap();

    let orgs = services
        .organization_service
        .get_all(crate::server::shared::storage::filter::StorableFilter::new())
        .await
        .unwrap();
    let org = orgs
        .iter()
        .find(|o| o.base.plan.license_plan().is_some())
        .expect("the license-plan org");
    let trial = IssueKey::Org {
        issue_type: IssueDiscriminants::TrialEndingWithoutPayment,
    };
    let notifications = &org.base.notifications;
    assert!(notifications.issues_open.iter().any(|o| o.key == trial));
    assert!(notifications.issues_reported.is_empty());
}

/// Check `servers` production servers in with the org's key, as each would on Scanopy Cloud.
async fn check_in_servers(state: &AppState, org_id: uuid::Uuid, servers: usize) {
    let services = &state.services;
    let org = services
        .organization_service
        .get_by_id(&org_id)
        .await
        .unwrap()
        .unwrap();
    for _ in 0..servers {
        services
            .server_service
            .record_check_in(
                CheckIn {
                    organization_id: org_id,
                    instance_id: Some(uuid::Uuid::new_v4()),
                    server_version: None,
                    ip: None,
                    non_production: Some(false),
                    at: clock::now(),
                    entitlement_expires_at: None,
                    install_instance_id: None,
                },
                org.license_instance_limits(),
            )
            .await
            .unwrap();
    }
}

/// An owner's API key for the org.
async fn owner_key(state: &AppState, org_id: uuid::Uuid) -> String {
    let mut owner = user(&org_id);
    owner.base.email = format!("owner-{org_id}@example.com").parse().unwrap();
    let owner = state
        .services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    user_key_of(state, owner.id, org_id, UserOrgPermissions::Owner, None)
        .await
        .1
}

/// A license-plan org on Cloud past its server limit lists the server past it, and the sweep
/// reports it a day later. One within its limit lists nothing.
#[tokio::test]
async fn a_license_plan_org_over_its_server_limit_lists_and_reports_it() {
    use crate::server::issues::types::{IssueDiscriminants, IssueKey};

    let (state, _container) = cloud_test_state().await;
    let addr = serve(&state).await;
    let over = create_org(&state, get_self_hosted_standard_plan(), None).await;
    let within = create_org(&state, get_self_hosted_standard_plan(), None).await;
    check_in_servers(&state, over.id, 2).await;
    check_in_servers(&state, within.id, 1).await;

    let (_, types) = summary_types(addr, &owner_key(&state, over.id).await).await;
    assert!(types.contains(&"ServerHealth".to_string()), "{types:?}");
    let (_, types) = summary_types(addr, &owner_key(&state, within.id).await).await;
    assert!(!types.contains(&"ServerHealth".to_string()), "{types:?}");

    // Degraded: the first sweep opens it, and the dispatch pass a day later reports it.
    let services = &state.services;
    let start = clock::now();
    let limit = |key: &IssueKey| {
        matches!(
            key,
            IssueKey::Entity {
                issue_type: IssueDiscriminants::ServerHealth,
                ..
            }
        )
    };
    for (sweep_at, reported) in [(start, false), (start + Duration::hours(25), true)] {
        services.issue_service.sweep_all(sweep_at).await.unwrap();
        services
            .email_dispatch_service
            .run_pass(sweep_at)
            .await
            .unwrap();
        for (org_id, listed) in [(over.id, true), (within.id, false)] {
            let org = services
                .organization_service
                .get_by_id(&org_id)
                .await
                .unwrap()
                .unwrap();
            let notifications = &org.base.notifications;
            assert_eq!(
                notifications.issues_open.iter().any(|o| limit(&o.key)),
                listed
            );
            assert_eq!(
                notifications.issues_reported.iter().any(|r| limit(&r.key)),
                listed && reported
            );
        }
    }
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

/// A license-plan org on Cloud lists one Setup step, its server, which the Setup sweep reports
/// stuck on a trial after a day and records done once a server checks in. Its Issues then show
/// the server once it goes 7 days without checking in, reported stuck after a day, and clear it
/// at the next check-in.
#[tokio::test]
async fn a_license_plan_orgs_server_is_its_setup_step_and_its_silence_an_issue() {
    use crate::server::issues::types::{IssueDiscriminants, IssueKey};
    use crate::server::setup::types::SetupItemDiscriminants;

    let (state, _container) = cloud_test_state().await;
    let addr = serve(&state).await;
    let org = create_org(
        &state,
        get_self_hosted_standard_plan(),
        Some(clock::now() + Duration::days(300)),
    )
    .await;
    let key = owner_key(&state, org.id).await;
    let services = &state.services;
    services
        .organization_service
        .modify(
            org.id,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
            |org| org.base.trial_end_date = Some(clock::now() + Duration::days(10)),
        )
        .await
        .unwrap();

    let setup = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .get(format!("http://{addr}/api/v1/setup"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(setup.status().as_u16(), 200);
    let body: serde_json::Value = setup.json().await.unwrap();
    let steps: Vec<(String, String)> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["item"]["type"].as_str().unwrap().to_string(),
                entry["state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let open = |item: &str| (item.to_string(), "Open".to_string());
    assert_eq!(
        steps,
        [
            open("InstallServer"),
            open("AnswerReferralSource"),
            open("AnswerProfile")
        ]
    );

    let start = clock::now();
    services.setup_service.sweep_all(start).await.unwrap();
    services
        .setup_service
        .sweep_all(start + Duration::hours(25))
        .await
        .unwrap();
    let swept = reload_org(&state, org.id).await;
    assert_eq!(
        *swept.base.notifications.setup_items_reported,
        [SetupItemDiscriminants::InstallServer]
    );

    // A server checks in, eight days ago, and has been silent since.
    let instance_id = uuid::Uuid::new_v4();
    let (org_id, state_ref) = (org.id, &state);
    let check_in = |at| async move {
        services
            .organization_service
            .modify(
                org_id,
                AuthenticatedEntity::System,
                UpdateReason::EntityRequested,
                move |org| {
                    org.record_license_check_in(at, None);
                },
            )
            .await
            .unwrap();
        let limits = reload_org(state_ref, org_id)
            .await
            .license_instance_limits();
        services
            .server_service
            .record_check_in(
                CheckIn {
                    organization_id: org_id,
                    instance_id: Some(instance_id),
                    server_version: None,
                    ip: None,
                    non_production: Some(false),
                    at,
                    entitlement_expires_at: None,
                    install_instance_id: None,
                },
                limits,
            )
            .await
            .unwrap();
    };
    check_in(clock::now() - Duration::days(8)).await;
    services
        .setup_service
        .sweep_all(clock::now())
        .await
        .unwrap();
    assert!(
        reload_org(&state, org.id)
            .await
            .has_setup(SetupItemDiscriminants::InstallServer)
    );
    let (_, types) = summary_types(addr, &key).await;
    assert!(types.contains(&"ServerHealth".to_string()), "{types:?}");
    // The server recorded no entitlement it holds, so the Issue is due on the org's lockout date.
    let summary: serde_json::Value = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .get(format!("http://{addr}/api/v1/issues/summary"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let deadline = summary["data"]["open"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["issue_type"] == "ServerHealth")
        .and_then(|o| o["deadline"].as_str())
        .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
        .map(|d| d.timestamp());
    assert_eq!(
        deadline,
        reload_org(&state, org.id)
            .await
            .license_lockout_at()
            .map(|d| d.timestamp())
    );
    // A Deadline Issue alerts once its date is Approaching (14 days out), so sweep inside that.
    let lockout = reload_org(&state, org.id)
        .await
        .license_lockout_at()
        .unwrap();
    let now = clock::now().max(lockout - Duration::days(13));
    services.issue_service.sweep_all(now).await.unwrap();
    services
        .issue_service
        .sweep_all(now + Duration::hours(25))
        .await
        .unwrap();
    services
        .email_dispatch_service
        .run_pass(now + Duration::hours(25))
        .await
        .unwrap();
    let server_id = services.server_service.list(org.id).await.unwrap()[0].id;
    let silent = IssueKey::Entity {
        issue_type: IssueDiscriminants::ServerHealth,
        entity_id: server_id,
    };
    let notifications = reload_org(&state, org.id).await.base.notifications;
    assert!(
        notifications
            .issues_reported
            .iter()
            .any(|r| r.key == silent)
    );

    check_in(clock::now()).await;
    let (_, types) = summary_types(addr, &key).await;
    assert!(!types.contains(&"ServerHealth".to_string()), "{types:?}");
}

async fn reload_org(
    state: &AppState,
    org_id: uuid::Uuid,
) -> crate::server::organizations::r#impl::base::Organization {
    state
        .services
        .organization_service
        .get_by_id(&org_id)
        .await
        .unwrap()
        .unwrap()
}

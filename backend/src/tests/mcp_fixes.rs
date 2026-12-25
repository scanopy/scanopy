//! What an agent's fixes clear and which records they reach, through the real router and a real MCP
//! key.

use std::net::SocketAddr;
use std::sync::Arc;

use chrono::Duration;
use reqwest::Method;
use serde_json::{Value, json};
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::api_key_site_access::{send, serve, set_user_access, user_key_of};
use super::bulk_settle::{assumed_subnet, unconfirmed_host};
use super::mcp_keys::{call, retype};
use super::self_hosted_licensing::cloud_test_state;
use super::subnet;
use super::tenant_isolation::{
    Tenant, scan, stored_credential, stored_daemon, stored_site, tenant,
};
use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::config::AppState;
use crate::server::credentials::r#impl::base::Credential;
use crate::server::daemon_api_keys::r#impl::base::{DaemonApiKey, DaemonApiKeyBase};
use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
use crate::server::discovery::r#impl::base::Discovery;
use crate::server::issues::types::IssueActionDiscriminants as Fix;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::shared::api_key_common::{ApiKeyType, generate_api_key_for_storage};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Storable;
use crate::server::shared::types::entities::EntitySource;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

struct Agent {
    addr: SocketAddr,
    key: String,
}

impl Agent {
    /// An Admin of the organization's site.
    async fn new(state: &Arc<AppState>, mine: &Tenant) -> Self {
        // A key reaches no more than its owner does.
        let (owner, admin) = (UserOrgPermissions::Owner, UserOrgPermissions::Admin);
        set_user_access(state, mine.owner.id, owner, &[]).await;
        let sites = Some(vec![mine.site.id]);
        let (id, _) = user_key_of(state, mine.owner.id, mine.org.id, admin, sites).await;
        let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
        retype(state, id, ApiKeyType::Mcp, &key).await;
        Self {
            addr: serve(state).await,
            key,
        }
    }

    /// The open Issues that `action` fixes, as the agent reads them.
    async fn issues(&self, action: Fix) -> Vec<Value> {
        let (is_ok, answer) = call(self.addr, &self.key, "scanopy_issues", json!({})).await;
        assert!(is_ok, "{answer}");
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let issues = answer["issues"].as_array().unwrap().iter();
        issues
            .filter(|issue| issue["fix"]["action"]["type"] == json!(action))
            .cloned()
            .collect()
    }

    async fn save(&self, route: ToolRoute, id: Uuid, body: &Value) {
        let (status, answer) = call_on(self.addr, &self.key, route, id, body).await;
        assert_eq!(status, 200, "{route:?}: {answer}");
    }
}

/// Records a run of `scan` that ended in `phase`.
async fn finish_run(
    state: &AppState,
    scan: &Discovery,
    phase: DiscoveryPhase,
    reason: Option<DiscoveryTerminalReason>,
    warnings: Vec<DiscoveryWarning>,
) {
    let mut run = DiscoveryUpdatePayload::new(
        Uuid::new_v4(),
        scan.base.daemon_id,
        scan.base.site_id,
        scan.base.discovery_type.clone(),
        Some(scan.id),
    );
    let now = crate::server::shared::clock::now();
    run.phase = phase;
    run.reason = reason;
    run.started_at = Some(now - Duration::minutes(1));
    run.finished_at = Some(now);
    run.warnings = warnings;
    state.services.discovery_service.update_session(run).await;
}

#[tokio::test]
async fn a_change_clears_the_issue_it_was_made_for() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let site_id = mine.site.id;
    let agent = Agent::new(&state, &mine).await;

    // Only a credential a person added raises an Issue.
    let mut credential = stored_credential(&state, mine.org.id).await;
    credential.base.source = EntitySource::Manual;
    let services = &state.services;
    let credential_id = services
        .credential_service
        .create(
            Credential::new(credential.base.clone()),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap()
        .id;
    credential.base.assigned_site_ids = vec![site_id];
    let host = unconfirmed_host(&state, site_id).await.id;
    let subnet = assumed_subnet(&state, site_id, 1).await.id;
    for (action, route, id, body) in [
        (
            Fix::AssignCredentialTargets,
            ToolRoute::SaveCredential,
            credential_id,
            json!(credential),
        ),
        (
            Fix::ReviewUnconfirmedHosts,
            ToolRoute::ConfirmHosts,
            host,
            Value::Null,
        ),
        (
            Fix::ReviewUnconfirmedSubnets,
            ToolRoute::ConfirmSubnets,
            subnet,
            Value::Null,
        ),
    ] {
        assert_eq!(agent.issues(action).await.len(), 1, "{action:?}");
        agent.save(route, id, &body).await;
        assert_eq!(agent.issues(action).await, [] as [Value; 0], "{action:?}");
    }
}

/// A new setting leaves the Issue open, and the next run of that scan clears it.
#[tokio::test]
async fn a_scans_next_run_clears_its_issue() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let agent = Agent::new(&state, &mine).await;
    let daemon = stored_daemon(&state, &mine).await;
    let scan = state
        .services
        .discovery_service
        .create(scan(&daemon, vec![]), AuthenticatedEntity::System)
        .await
        .unwrap();

    let over_time = DiscoveryWarning::ScanTimeLimit {
        hours: 1,
        hosts_not_scanned: 3,
    };
    for (action, phase, reason, warnings) in [
        (
            Fix::RaiseMaxDuration,
            DiscoveryPhase::Complete,
            None,
            vec![over_time],
        ),
        (
            Fix::RetryScan,
            DiscoveryPhase::Failed,
            Some(DiscoveryTerminalReason::DaemonReportedFailure),
            vec![],
        ),
    ] {
        finish_run(&state, &scan, phase, reason, warnings).await;
        let open = agent.issues(action).await;
        assert_eq!(open.len(), 1, "{action:?}");
        assert_eq!(open[0]["cleared_by_scans"], json!([scan.id]), "{action:?}");

        let mut saved = json!(scan);
        saved["discovery_type"]["scan_settings"]["max_discovery_duration"] = json!(10_800);
        agent.save(ToolRoute::SaveScan, scan.id, &saved).await;
        assert_eq!(agent.issues(action).await.len(), 1, "{action:?}");

        finish_run(&state, &scan, DiscoveryPhase::Complete, None, vec![]).await;
        assert_eq!(agent.issues(action).await, [] as [Value; 0], "{action:?}");
    }
}

/// The routes that change a record, its id, and the body that saves it unchanged.
type Fixable = (&'static [ToolRoute], Uuid, Value);

/// The records an agent changes to fix an Issue.
async fn fixable_records(state: &AppState, tenant: &Tenant) -> [Fixable; 6] {
    let services = &state.services;
    let system = || AuthenticatedEntity::System;
    let site_id = tenant.site.id;
    let daemon = stored_daemon(state, tenant).await;
    let discovery = services
        .discovery_service
        .create(scan(&daemon, vec![]), system())
        .await
        .unwrap();
    let subnet = services
        .subnet_service
        .create(subnet(&site_id), system())
        .await
        .unwrap();
    let key = services
        .daemon_api_key_service
        .create(
            DaemonApiKey::new(DaemonApiKeyBase {
                key: format!("hash of {site_id}"),
                name: "key".to_string(),
                site_id,
                is_enabled: true,
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    let credential = stored_credential(state, tenant.org.id).await;
    [
        (
            &[ToolRoute::Scan, ToolRoute::SaveScan, ToolRoute::StartScan],
            discovery.id,
            json!(discovery),
        ),
        (
            &[
                ToolRoute::Subnet,
                ToolRoute::SaveSubnet,
                ToolRoute::ConfirmSubnets,
            ],
            subnet.id,
            json!(subnet),
        ),
        (
            &[ToolRoute::ConfirmHosts, ToolRoute::DismissHosts],
            daemon.base.host_id,
            Value::Null,
        ),
        (
            &[
                ToolRoute::Daemon,
                ToolRoute::DaemonInstallCommand,
                ToolRoute::DaemonUpgradeCommand,
                ToolRoute::ProvisionDaemon,
            ],
            daemon.id,
            Value::Null,
        ),
        (&[ToolRoute::RotateDaemonKey], key.id, Value::Null),
        (
            &[ToolRoute::Credential, ToolRoute::SaveCredential],
            credential.id,
            json!(credential),
        ),
    ]
}

/// Whether a fix calls `route` for one record. The scan lists hold only the caller's own.
fn fixes_a_record(route: ToolRoute) -> bool {
    match route {
        ToolRoute::ProvisionDaemon
        | ToolRoute::Daemon
        | ToolRoute::DaemonInstallCommand
        | ToolRoute::DaemonUpgradeCommand
        | ToolRoute::RotateDaemonKey
        | ToolRoute::Scan
        | ToolRoute::SaveScan
        | ToolRoute::StartScan
        | ToolRoute::Credential
        | ToolRoute::SaveCredential
        | ToolRoute::ConfirmHosts
        | ToolRoute::DismissHosts
        | ToolRoute::Subnet
        | ToolRoute::SaveSubnet
        | ToolRoute::ConfirmSubnets => true,
        ToolRoute::Scans
        | ToolRoute::RunningScans
        | ToolRoute::PreviewServerSetup
        | ToolRoute::ChoosePlan
        | ToolRoute::CreateLicenseKey
        | ToolRoute::ServerInstallCommand
        | ToolRoute::Server
        | ToolRoute::SaveServerSetup
        | ToolRoute::CreateSite
        | ToolRoute::CreateCredential => false,
    }
}

/// Calls `route` on the record `id`. Returns the answer with the id taken out.
async fn call_on(
    addr: SocketAddr,
    key: &str,
    route: ToolRoute,
    id: Uuid,
    saved: &Value,
) -> (u16, String) {
    let body = match route {
        ToolRoute::StartScan => json!(id),
        ToolRoute::ProvisionDaemon => json!({ "daemon_id": id }),
        ToolRoute::ConfirmHosts | ToolRoute::DismissHosts | ToolRoute::ConfirmSubnets => {
            json!([id])
        }
        _ => {
            let mut body = saved.clone();
            if body.is_object() {
                body["id"] = json!(id);
            }
            body
        }
    };
    let method = route.method();
    let body = (method != Method::GET && !body.is_null()).then_some(&body);
    let mut path = route.path(Some(id));
    if route == ToolRoute::DaemonInstallCommand {
        path.push_str("?purpose=rekey");
    }
    let (status, answer) = send(addr, method, &path, key, body).await;
    (status, answer.to_string().replace(&id.to_string(), "{id}"))
}

/// A record of another site or organization answers the agent as one that doesn't exist, and a key
/// that may only read changes none of its own.
#[tokio::test]
async fn a_fix_reaches_only_the_keys_own_records() {
    let (state, _container) = cloud_test_state().await;
    let mut mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    // A key reaches no more than its owner does.
    set_user_access(&state, mine.owner.id, UserOrgPermissions::Owner, &[]).await;
    let own = fixable_records(&state, &mine).await;
    for route in ToolRoute::iter().filter(|route| fixes_a_record(*route)) {
        let is_called = own.iter().any(|(routes, _, _)| routes.contains(&route));
        assert!(is_called, "{route:?}");
    }
    let another_organizations = fixable_records(&state, &theirs).await;

    let mut keys = Vec::new();
    for level in [UserOrgPermissions::Admin, UserOrgPermissions::Viewer] {
        let sites = Some(vec![mine.site.id]);
        let (id, _) = user_key_of(&state, mine.owner.id, mine.org.id, level, sites).await;
        let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
        retype(&state, id, ApiKeyType::Mcp, &key).await;
        keys.push(key);
    }
    let [admin, viewer] = &keys[..] else {
        panic!("two keys");
    };
    mine.site = stored_site(&state, mine.org.id).await;
    let another_sites = fixable_records(&state, &mine).await;
    let addr = serve(&state).await;

    for (foreign, is_same_organization) in [(&another_sites, true), (&another_organizations, false)]
    {
        for ((routes, foreign_id, _), (_, _, saved)) in foreign.iter().zip(&own) {
            // An organization's credential belongs to no site.
            if is_same_organization && routes.contains(&ToolRoute::Credential) {
                continue;
            }
            for route in *routes {
                let refused = call_on(addr, admin, *route, *foreign_id, saved).await;
                let missing = call_on(addr, admin, *route, Uuid::new_v4(), saved).await;
                assert_eq!(refused, missing, "{route:?}");
                assert!((400..500).contains(&refused.0), "{route:?}: {refused:?}");
            }
        }
    }
    for (routes, id, saved) in &own {
        for route in *routes {
            if route.method() != Method::GET {
                let (status, answer) = call_on(addr, viewer, *route, *id, saved).await;
                assert_eq!(status, 403, "{route:?}: {answer}");
            }
            let missing = call_on(addr, admin, *route, Uuid::new_v4(), saved).await;
            let answer = call_on(addr, admin, *route, *id, saved).await;
            assert!(answer.0 < 500, "{route:?}: {answer:?}");
            assert_ne!(answer, missing, "{route:?}");
        }
    }
}

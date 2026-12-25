//! That what an agent changes in Scanopy clears the Issue it was made for, through the real
//! router and a real MCP key.

use std::net::SocketAddr;
use std::sync::Arc;

use chrono::Duration;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{serve, set_user_access, user_key_of};
use super::bulk_settle::{assumed_subnet, unconfirmed_host};
use super::mcp_keys::{call, call_on, retype};
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{Tenant, scan, stored_credential, stored_daemon, tenant};
use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::config::AppState;
use crate::server::credentials::r#impl::base::Credential;
use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
use crate::server::discovery::r#impl::base::Discovery;
use crate::server::issues::types::IssueActionDiscriminants as Fix;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::shared::api_key_common::{ApiKeyType, generate_api_key_for_storage};
use crate::server::shared::services::traits::CrudService;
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

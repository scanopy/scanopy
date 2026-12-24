//! A daemon on standby, from the server's side: what a work request from it records, what the app
//! says about it, and which scans can be started on it.
//!
//! A DaemonPoll daemon up to `last_without_standby_polling` stops asking for work once it hears it
//! is on standby, so only a restart brings it back. Every other daemon wakes when a scan starts.

use std::net::SocketAddr;
use std::sync::Arc;

use chrono::Duration;
use semver::Version;
use uuid::Uuid;

use super::email_verification::{
    create_org_on, create_site, create_user, provision_request, serve_routes, session_entity,
    state_with_email,
};
use super::tenant_isolation::post;
use super::{TestDb, host, ip_address, subnet};
use crate::daemon::runtime::state::DaemonStatus;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::get_free_plan;
use crate::server::config::AppState;
use crate::server::daemons::r#impl::api::DaemonHealth;
use crate::server::daemons::r#impl::base::{Daemon, DaemonMode};
use crate::server::daemons::r#impl::version::DaemonVersionPolicy;
use crate::server::discovery::r#impl::base::{Discovery, DiscoveryBase};
use crate::server::discovery::r#impl::types::{DiscoveryType, RunType};
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::Storable;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// The last release that parks, and one that asks again.
const PARKS: Version = Version::new(0, 20, 7);
const ASKS_AGAIN: Version = Version::new(0, 20, 8);

struct Setup {
    state: Arc<AppState>,
    daemon: Daemon,
    owner: AuthenticatedEntity,
    _db: TestDb,
    _dir: tempfile::TempDir,
}

/// A daemon last seen an hour ago, as `change` leaves it.
async fn setup(version: Option<Version>, change: impl FnOnce(&mut Daemon)) -> Setup {
    let (state, db, dir) = state_with_email().await;
    let org = create_org_on(&state, get_free_plan()).await;
    let owner = create_user(
        &state,
        org.id,
        "o@example.com",
        UserOrgPermissions::Owner,
        true,
    )
    .await;
    let site = create_site(&state, org.id).await;
    let owner = session_entity(&owner, vec![site.id]);
    let daemons = &state.services.daemon_service;
    let (mut daemon, _key) = daemons
        .provision(&provision_request(site.id, "first"), None, owner.clone())
        .await
        .unwrap();
    daemon.base.version = version;
    daemon.base.last_seen = Some(hours_ago(1));
    change(&mut daemon);
    daemons
        .update(
            &mut daemon,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    Setup {
        state,
        daemon,
        owner,
        _db: db,
        _dir: dir,
    }
}

fn hours_ago(hours: i64) -> chrono::DateTime<chrono::Utc> {
    crate::server::shared::clock::now() - Duration::hours(hours)
}

fn health(daemon: &Daemon) -> DaemonHealth {
    let version = DaemonVersionPolicy::default().evaluate(daemon.base.version.as_ref());
    DaemonHealth::of(&daemon.base, &version, false)
}

impl Setup {
    async fn reload(&self) -> Daemon {
        let daemons = &self.state.services.daemon_service;
        daemons.get_by_id(&self.daemon.id).await.unwrap().unwrap()
    }

    async fn scan(&self) -> Discovery {
        let scan = Discovery::new(DiscoveryBase {
            name: "Office scan".to_string(),
            site_id: self.daemon.base.site_id,
            daemon_id: self.daemon.id,
            discovery_type: DiscoveryType::default(),
            run_type: RunType::AdHoc { last_run: None },
            tags: vec![],
        });
        self.state
            .services
            .discovery_service
            .create_discovery(scan, AuthenticatedEntity::System)
            .await
            .unwrap()
    }

    async fn sessions(&self) -> usize {
        let discoveries = &self.state.services.discovery_service;
        discoveries.sessions_on_daemon(&self.daemon.id).await.len()
    }

    /// Serves the scan routes to the owner.
    async fn discovery_routes(&self) -> SocketAddr {
        serve_routes(
            crate::server::discovery::handlers::create_router(),
            &self.state,
            self.owner.clone(),
        )
        .await
    }

    /// One work request from the daemon.
    async fn request_work(&self) -> (u16, serde_json::Value) {
        let addr = serve_routes(
            crate::server::daemons::handlers::create_internal_router(),
            &self.state,
            AuthenticatedEntity::Daemon {
                site_id: self.daemon.base.site_id,
                api_key_id: Uuid::new_v4(),
                daemon_id: self.daemon.id,
                version: None,
            },
        )
        .await;
        let status = DaemonStatus {
            url: None,
            name: "renamed".to_string(),
            mode: self.daemon.base.mode,
            version: Some(ASKS_AGAIN),
            capabilities: Default::default(),
            interfaced_subnets: None,
            interfaces_fingerprint: Some("changed".to_string()),
            ready_for_work: true,
            os: None,
        };
        post(
            addr,
            &format!("/{}/request-work", self.daemon.id),
            &serde_json::to_value(status).unwrap(),
        )
        .await
    }
}

/// The request shows the daemon runs, so the app keeps saying Standby instead of Not checking in.
#[tokio::test]
async fn a_work_request_on_standby_records_only_that_the_daemon_checked_in() {
    let setup = setup(Some(ASKS_AGAIN), |d| d.base.standby = true).await;
    let before = setup.reload().await;
    let (status, body) = setup.request_work().await;
    assert_eq!(status, 403, "{body}");

    let mut after = setup.reload().await;
    assert!(after.base.last_seen.unwrap() > hours_ago(0) - Duration::minutes(1));
    assert_eq!(health(&after), DaemonHealth::Standby);
    assert_eq!(setup.sessions().await, 0);
    after.base.last_seen = before.base.last_seen;
    assert_eq!(after.base, before.base);

    let recorded = setup.reload().await;
    let (status, body) = setup.request_work().await;
    assert_eq!(status, 403, "{body}");
    let unchanged = setup.reload().await;
    assert_eq!(
        unchanged.updated_at, recorded.updated_at,
        "wrote the row again for a request soon after the last"
    );
}

/// Which daemons need a restart, and which wake when a scan starts on them.
#[tokio::test]
async fn only_a_parked_daemon_needs_a_restart_before_a_scan() {
    let on_standby = |d: &mut Daemon| d.base.standby = true;
    // A scan started on a parked daemon before this version cleared the flag, and nothing came.
    let woken_in_vain = |d: &mut Daemon| d.base.standby_cleared_at = Some(hours_ago(0));
    let came_back = |d: &mut Daemon| {
        d.base.standby_cleared_at = Some(hours_ago(2));
    };
    let restarted_then_quiet = |d: &mut Daemon| d.base.standby_cleared_at = d.base.last_seen;
    let server_poll = |d: &mut Daemon| {
        d.base.mode = DaemonMode::ServerPoll;
        d.base.standby = true;
    };
    type Change = fn(&mut Daemon);
    let cases: [(&str, Option<Version>, Change, DaemonHealth); 8] = [
        (
            "parked",
            Some(PARKS),
            on_standby,
            DaemonHealth::RestartNeeded,
        ),
        ("no version", None, on_standby, DaemonHealth::RestartNeeded),
        (
            "woken in vain",
            Some(PARKS),
            woken_in_vain,
            DaemonHealth::RestartNeeded,
        ),
        (
            "went quiet later",
            Some(PARKS),
            came_back,
            DaemonHealth::NotCheckingIn,
        ),
        (
            "restarted, then quiet",
            Some(PARKS),
            restarted_then_quiet,
            DaemonHealth::NotCheckingIn,
        ),
        (
            "asks again, quiet",
            Some(ASKS_AGAIN),
            on_standby,
            DaemonHealth::NotCheckingIn,
        ),
        (
            "asks again, woken",
            Some(ASKS_AGAIN),
            woken_in_vain,
            DaemonHealth::NotCheckingIn,
        ),
        (
            "ServerPoll",
            Some(PARKS),
            server_poll,
            DaemonHealth::Standby,
        ),
    ];
    for (case, version, change, expected) in cases {
        let setup = setup(version, change).await;
        assert_eq!(health(&setup.reload().await), expected, "{case}");
        let is_parked = expected == DaemonHealth::RestartNeeded;

        let scan = setup.scan().await;
        let addr = setup.discovery_routes().await;
        for (path, body) in [
            ("/start-session", serde_json::json!(scan.id)),
            ("/bulk-start-session", serde_json::json!([scan.id])),
        ] {
            let (status, body) = post(addr, path, &body).await;
            if is_parked {
                assert_eq!(status, 409, "{case} {path}: {body}");
                assert_eq!(body["code"], "daemon_restart_needed", "{case} {path}");
                assert_eq!(body["params"]["daemon"], "first", "{case} {path}");
                assert_eq!(setup.sessions().await, 0, "{case} {path}");
                let unchanged = setup.reload().await;
                assert_eq!(unchanged.base.standby, setup.daemon.base.standby, "{case}");
            } else {
                assert_eq!(status, 200, "{case} {path}: {body}");
                assert!(!setup.reload().await.base.standby, "{case} {path}");
                let discoveries = &setup.state.services.discovery_service;
                discoveries
                    .clear_sessions_for_daemon(&setup.daemon.id)
                    .await;
            }
        }
    }
}

/// A rescan is refused before its discovery is created, so none is left behind.
#[tokio::test]
async fn a_rescan_on_a_parked_daemon_is_refused_and_leaves_nothing() {
    let setup = setup(Some(PARKS), |d| d.base.standby = true).await;
    let services = &setup.state.services;
    let last_scan = setup.scan().await;
    let mut found = host(&setup.daemon.base.site_id);
    found.last_discovery_id = Some(last_scan.id);
    let found = services
        .host_service
        .create(found, AuthenticatedEntity::System)
        .await
        .unwrap();
    let addr = serve_routes(
        crate::server::hosts::rescan::create_router(),
        &setup.state,
        setup.owner.clone(),
    )
    .await;
    let subnet = services
        .subnet_service
        .create(
            subnet(&setup.daemon.base.site_id),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    let mut address = ip_address(&setup.daemon.base.site_id, &subnet.id);
    address.base.host_id = found.id;
    services
        .ip_address_service
        .create(address, AuthenticatedEntity::System)
        .await
        .unwrap();

    let (status, body) = post(
        addr,
        &format!("/{}/rescan", found.id),
        &serde_json::Value::Null,
    )
    .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], "daemon_restart_needed");
    let rescans = StorableFilter::<Discovery>::new().rescan_discovery();
    let left = services.discovery_service.get_all(rescans).await.unwrap();
    assert!(left.is_empty());
}

/// The daemon holds the Free organization's one slot, and nothing in the app brings it back.
#[tokio::test]
async fn a_free_organization_is_offered_its_parked_daemon_for_deletion() {
    let setup = setup(Some(PARKS), |d| d.base.standby = true).await;
    let organization_id = setup.owner.organization_id().unwrap();
    let eligibility = setup
        .state
        .services
        .daemon_service
        .provision_eligibility(organization_id, &[setup.daemon.base.site_id])
        .await
        .unwrap();
    let listed: Vec<Uuid> = eligibility.inactive_daemons.iter().map(|d| d.id).collect();
    assert_eq!(listed, [setup.daemon.id]);
}

/// A woken daemon has until the end of the grace period to finish a scan.
#[tokio::test]
async fn the_nightly_check_leaves_a_woken_daemon_awake() {
    let setup = setup(Some(ASKS_AGAIN), |d| {
        d.base.standby = true;
        d.created_at = hours_ago(24 * 90);
    })
    .await;
    let daemons = &setup.state.services.daemon_service;
    let mut daemon = setup.reload().await;
    daemons.wake_from_standby(&mut daemon).await.unwrap();
    daemons.check_daemon_inactivity().await.unwrap();
    assert!(!setup.reload().await.base.standby);
}

/// The server leaves a ServerPoll daemon alone on standby and polls it again once woken.
#[tokio::test]
async fn a_server_poll_daemon_is_polled_again_once_woken() {
    let setup = setup(Some(PARKS), |d| {
        d.base.mode = DaemonMode::ServerPoll;
        d.base.standby = true;
    })
    .await;
    let daemons = &setup.state.services.daemon_service;
    let polled = || daemons.get_all(StorableFilter::<Daemon>::new_for_daemon_poller_system_job());
    assert!(polled().await.unwrap().is_empty());
    let mut daemon = setup.reload().await;
    daemons.wake_from_standby(&mut daemon).await.unwrap();
    assert_eq!(polled().await.unwrap().len(), 1);
}

/// A daemon that restarts and then goes quiet did come back, so it isn't parked.
#[tokio::test]
async fn a_restart_records_one_time_for_the_check_in_and_the_end_of_standby() {
    let setup = setup(Some(PARKS), |d| d.base.standby = true).await;
    let daemons = &setup.state.services.daemon_service;
    daemons
        .process_startup(setup.daemon.id, PARKS, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    let daemon = setup.reload().await;
    assert!(!daemon.base.standby);
    assert_eq!(daemon.base.standby_cleared_at, daemon.base.last_seen);
}

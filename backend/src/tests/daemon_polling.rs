//! What the server connects to, and what it logs, when it polls a daemon.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::{Json, Router, routing::get};
use semver::Version;
use tokio::net::TcpListener;

use super::email_verification::{
    create_org_on, create_site, create_user, provision_request, session_entity,
};
use super::logged;
use super::self_hosted_licensing::{cloud_test_state, test_state_from};
use super::tenant_isolation::{post, put, tenant};
use crate::daemon::shared::listener::HttpsOrHttpListener;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::get_enterprise_plan;
use crate::server::config::ServerConfig;
use crate::server::daemons::r#impl::api::ProvisionDaemonRequest;
use crate::server::daemons::r#impl::base::DaemonMode;
use crate::server::daemons::r#impl::tls::DaemonTlsKey;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::ApiResponse;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// Refuses every connection, and isn't one of the loopback addresses.
const HOST: &str = "0.0.0.0";

#[tokio::test]
async fn the_http_warning_names_the_daemon_and_skips_one_that_is_not_polled() {
    let (state, _container) = test_state_from(ServerConfig::default()).await;
    let org = create_org_on(&state, get_enterprise_plan()).await;
    let owner = create_user(
        &state,
        org.id,
        "o@example.com",
        UserOrgPermissions::Owner,
        true,
    )
    .await;
    let site = create_site(&state, org.id).await;
    let request = ProvisionDaemonRequest {
        mode: DaemonMode::ServerPoll,
        url: Some(format!("http://{HOST}:1")),
        ..provision_request(site.id, "polled")
    };
    let daemons = &state.services.daemon_service;
    let (mut daemon, _key) = daemons
        .provision(&request, None, session_entity(&owner, vec![site.id]))
        .await
        .unwrap();

    for (version, is_polled) in [("0.13.1", false), ("0.20.0", true)] {
        daemon.base.version = Some(version.parse().unwrap());
        // The first request fails at once. The poll then waits to send another.
        let poll = Box::pin(daemons.poll_daemon(&daemon));
        let poll = tokio::time::timeout(Duration::from_secs(2), poll);
        let (_, log) = logged(tracing::Level::WARN, poll).await;

        let warns = log.contains("unencrypted") && log.contains(&daemon.id.to_string());
        assert_eq!(warns, is_polled, "{version}: {log}");
        assert!(!log.contains(HOST), "{version}: {log}");
    }
}

/// `listen_port` says that a reverse proxy answers at the address, with a certificate to check.
#[tokio::test]
async fn a_listen_port_needs_an_https_address() {
    let (state, _container) = test_state_from(ServerConfig::default()).await;
    let mine = tenant(&state, "mine@example.com").await;
    let provision = |url: &str| {
        serde_json::json!({
            "name": "proxied", "site_id": mine.site.id, "mode": "server_poll",
            "url": url, "listen_port": 60073,
        })
    };
    let path = "/api/v1/daemons/provision";
    let (status, _) = post(mine.addr, path, &provision("http://proxy.example.com")).await;
    assert_eq!(status, 400, "create");
    let (status, created) = post(mine.addr, path, &provision("https://proxy.example.com")).await;
    assert_eq!(status, 200, "{created}");

    let mut daemon = created["data"]["daemon"].clone();
    let path = format!("/api/v1/daemons/{}", daemon["id"].as_str().unwrap());
    let (status, answer) = put(mine.addr, &path, &daemon).await;
    assert_eq!(status, 200, "{answer}");
    daemon["url"] = "http://proxy.example.com".into();
    let (status, _) = put(mine.addr, &path, &daemon).await;
    assert_eq!(status, 400, "update");
}

/// Checking a proxy's certificate connects to an address the user typed, so Cloud's rule against
/// internal addresses holds for it.
#[tokio::test]
async fn cloud_checks_no_proxy_certificate_at_an_internal_address() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "mine@example.com").await;
    let internal = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = internal.local_addr().unwrap().port();
    for host in ["127.0.0.1", "localhost"] {
        let body = serde_json::json!({
            "url": format!("https://{host}:{port}"), "behind_proxy": true,
        });
        let (status, answer) = post(mine.addr, "/api/v1/daemons/test-reachability", &body).await;
        assert_eq!(status, 400, "{answer}");
    }
    let connection = tokio::time::timeout(Duration::from_millis(200), internal.accept()).await;
    assert!(connection.is_err(), "the server connected");
}

/// A daemon's port that answers its health and status checks, counting the requests that reach it.
async fn daemon_port(tls: Option<rustls::ServerConfig>) -> (u16, Arc<AtomicUsize>) {
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = tcp.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    let app = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route(
            "/api/status",
            get(|| async {
                let status = serde_json::json!({ "name": "polled", "mode": "server_poll" });
                Json(ApiResponse::success(status))
            }),
        )
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            counter.fetch_add(1, Ordering::SeqCst);
            next.run(request)
        }));
    match tls {
        Some(tls) => {
            let listener = HttpsOrHttpListener::new(tcp, tls).unwrap();
            tokio::spawn(async move { axum::serve(listener, app).await });
        }
        None => {
            tokio::spawn(async move { axum::serve(tcp, app).await });
        }
    }
    (port, requests)
}

#[tokio::test]
async fn a_daemon_is_reached_only_over_its_own_https() {
    let (state, _container) = test_state_from(ServerConfig::default()).await;
    let org = create_org_on(&state, get_enterprise_plan()).await;
    let owner = create_user(
        &state,
        org.id,
        "o@example.com",
        UserOrgPermissions::Owner,
        true,
    )
    .await;
    let site = create_site(&state, org.id).await;
    let daemons = &state.services.daemon_service;
    let request = ProvisionDaemonRequest {
        mode: DaemonMode::ServerPoll,
        url: Some("http://127.0.0.1:1".to_string()),
        ..provision_request(site.id, "polled")
    };
    let (daemon, key) = daemons
        .provision(&request, None, session_entity(&owner, vec![site.id]))
        .await
        .unwrap();
    let tls = |key: &str| Some(DaemonTlsKey::from_api_key(key).server_config().unwrap());
    let stored = || async { daemons.get_by_id(&daemon.id).await.unwrap().unwrap() };
    let store = |url: String, is_unreachable: bool| async move {
        let mut daemon = daemons.get_by_id(&daemon.id).await.unwrap().unwrap();
        daemon.base.url = url;
        // One that has connected before: a daemon still being installed isn't marked unreachable.
        daemon.base.last_seen = Some(crate::server::shared::clock::now());
        daemon.base.version = Some(Version::new(99, 0, 0));
        daemon.base.is_unreachable = is_unreachable;
        let system = AuthenticatedEntity::System;
        let reason = UpdateReason::EntityMaintained;
        daemons.update(&mut daemon, system, reason).await.unwrap();
        daemon
    };

    let (own, own_requests) = daemon_port(tls(&key)).await;
    let (other, other_requests) = daemon_port(tls("another key")).await;
    let (plain, plain_requests) = daemon_port(None).await;

    // An http:// address moves once the daemon serves HTTPS there, and only then.
    let unmoved = store(format!("http://127.0.0.1:{plain}"), false).await;
    let polled = daemons.moved_to_https(&unmoved, &key).await;
    assert_eq!(polled.base.url, unmoved.base.url);
    let unmoved = store(format!("http://127.0.0.1:{other}"), false).await;
    let polled = daemons.moved_to_https(&unmoved, &key).await;
    assert_eq!(polled.base.url, unmoved.base.url);
    let moving = store(format!("http://127.0.0.1:{own}"), false).await;
    let polled = daemons.moved_to_https(&moving, &key).await;
    assert_eq!(polled.base.url, format!("https://127.0.0.1:{own}"));
    assert_eq!(stored().await.base.url, polled.base.url);

    // An https:// address is refused, and kept, when something else answers there.
    for port in [other, plain] {
        let daemon = store(format!("https://127.0.0.1:{port}"), false).await;
        let poll = Box::pin(daemons.poll_daemon(&daemon));
        let poll = tokio::time::timeout(Duration::from_secs(4), poll).await;
        assert!(poll.expect("a refusal isn't retried").is_err());
        let refused = stored().await;
        assert!(refused.base.is_unreachable);
        assert_eq!(refused.base.url, daemon.base.url);
        daemons.resume_reachable_daemons().await.unwrap();
        assert!(stored().await.base.is_unreachable);
    }
    assert_eq!(other_requests.load(Ordering::SeqCst), 0);
    assert_eq!(plain_requests.load(Ordering::SeqCst), 0);

    // Polling resumes once the daemon answers with the current key.
    store(format!("https://127.0.0.1:{own}"), true).await;
    let before = own_requests.load(Ordering::SeqCst);
    daemons.resume_reachable_daemons().await.unwrap();
    assert!(!stored().await.base.is_unreachable);
    assert_eq!(own_requests.load(Ordering::SeqCst), before + 1);
}

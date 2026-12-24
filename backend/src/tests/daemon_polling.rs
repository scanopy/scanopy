//! What the server logs when it polls a daemon over `http://`.

use std::time::Duration;

use super::email_verification::{
    create_org_on, create_site, create_user, provision_request, session_entity,
};
use super::paid_subscription::logged;
use super::self_hosted_licensing::test_state_from;
use crate::server::billing::plans::get_enterprise_plan;
use crate::server::config::ServerConfig;
use crate::server::daemons::r#impl::api::ProvisionDaemonRequest;
use crate::server::daemons::r#impl::base::DaemonMode;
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

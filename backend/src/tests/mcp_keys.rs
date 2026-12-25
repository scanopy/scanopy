//! What an MCP key opens, through the real router and a real key.

use std::net::SocketAddr;

use email_address::EmailAddress;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve, set_user_access, user_key, user_key_of};
use super::cross_tenant_probe::serve_as;
use super::self_hosted_licensing::{cloud_test_state, create_org, test_state_from};
use super::tenant_isolation::{
    Tenant, scan, stored_credential, stored_daemon, stored_site, tenant,
};
use super::tier_search::link;
use super::{access_on, host, ip_address, port, service, site, subnet, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::demo_mode::demo_mode_middleware;
use crate::server::billing::plans::{get_enterprise_plan, get_purchasable_plans};
use crate::server::billing::types::base::{BillingPlan, PlanStatus};
use crate::server::config::{AppState, ServerConfig};
use crate::server::daemon_api_keys::r#impl::base::{DaemonApiKey, DaemonApiKeyBase};
use crate::server::hosts::r#impl::name::{HostName, HostNameSources};
use crate::server::interfaces::r#impl::base::{Interface, InterfaceBase};
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::mcp::tools::KEY_LEVEL;
use crate::server::shared::api_key_common::{
    ApiKeyType, generate_api_key_for_storage, hash_api_key,
};
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::handlers::factory::create_router;
use crate::server::shared::outbound::local_client;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::{
    filter::StorableFilter,
    traits::{Storable, Storage},
};
use crate::server::shared::types::metadata::HasId;
use crate::server::user_api_keys::r#impl::base::UserApiKey;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

async fn stored(state: &AppState, id: Uuid) -> UserApiKey {
    state
        .services
        .user_api_key_service
        .get_by_id(&id)
        .await
        .unwrap()
        .unwrap()
}

/// Rewrites a key's stored type and hash, leaving its plaintext to the caller.
pub(super) async fn retype(state: &AppState, id: Uuid, key_type: ApiKeyType, plaintext: &str) {
    let mut key = stored(state, id).await;
    key.base.key_type = key_type;
    key.base.key = hash_api_key(plaintext);
    state
        .services
        .user_api_key_service
        .storage()
        .update(&mut key)
        .await
        .unwrap();
}

/// An MCP key opens the exports and no other REST route. A key whose prefix and stored type
/// disagree opens nothing, in either direction: an older server rotates an MCP key to a user
/// prefix, and accepting that key here would open the REST API to it.
#[tokio::test]
async fn an_mcp_key_opens_only_its_routes() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let (id, user_plaintext) = user_key(&state, org.id, UserOrgPermissions::Owner, vec![]).await;
    let addr = serve(&state).await;

    let (status, _) = send(addr, Method::GET, "/api/v1/tags", &user_plaintext, None).await;
    assert_eq!(status, 200, "a user key reads the API");

    // A daemon key is refused for its type, before anyone looks it up.
    let (daemon_plaintext, _) = generate_api_key_for_storage(ApiKeyType::Daemon);
    let (status, _) = send(addr, Method::POST, "/mcp", &daemon_plaintext, None).await;
    assert_eq!(status, 403, "a daemon key on the MCP server");

    let (mcp_plaintext, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
    retype(&state, id, ApiKeyType::Mcp, &mcp_plaintext).await;
    for (method, path, expected) in [
        (Method::GET, "/api/v1/tags/export/csv", 200),
        (Method::GET, "/api/v1/tags", 403),
        (Method::GET, "/api/v1/hosts", 403),
        (Method::POST, "/api/v1/tags", 403),
        (Method::GET, "/api/v1/user-api-keys", 403),
        // A share's id is its public link, and keys are never exported to an agent.
        (Method::GET, "/api/v1/shares/export/csv", 403),
        (Method::GET, "/api/v1/user-api-keys/export/csv", 403),
        (Method::GET, "/api/v1/daemon-api-keys/export/csv", 403),
    ] {
        let (status, body) = send(addr, method.clone(), path, &mcp_plaintext, None).await;
        assert_eq!(status, expected, "{method} {path}: {body}");
    }

    retype(&state, id, ApiKeyType::Mcp, &user_plaintext).await;
    let (status, _) = send(addr, Method::GET, "/api/v1/tags", &user_plaintext, None).await;
    assert_eq!(status, 401, "a user prefix on an MCP key");

    retype(&state, id, ApiKeyType::User, &mcp_plaintext).await;
    let (status, _) = send(
        addr,
        Method::GET,
        "/api/v1/tags/export/csv",
        &mcp_plaintext,
        None,
    )
    .await;
    assert_eq!(status, 401, "an MCP prefix on a user key");
}

/// An address that doesn't exist answers 404 to everyone, and the MCP server opens to an MCP key only.
#[tokio::test]
async fn an_unknown_address_is_not_the_mcp_server() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let (_, key) = user_key(&state, org.id, UserOrgPermissions::Owner, vec![]).await;
    let session = AuthenticatedEntity::User {
        user_id: owner_of(&state, org.id).await,
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.test"),
        email_verified: true,
        terms_accepted_at: None,
    };
    let (router, _) = create_router(state.clone());
    let app = router.with_state(state.clone());

    for (caller, app, key, refused) in [
        ("no login", app.clone(), None, 401),
        ("a user key", app.clone(), Some(&key), 403),
        ("a session", app.layer(axum::Extension(session)), None, 401),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let service = app.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

        for (path, expected) in [("/api/v1/no-such-thing", 404), ("/mcp", refused)] {
            let mut request = local_client()
                .build()
                .unwrap()
                .post(format!("http://{addr}{path}"));
            if let Some(key) = key {
                request = request.bearer_auth(key);
            }
            let status = request.send().await.unwrap().status();
            assert_eq!(status, expected, "{caller} on {path}");
        }
    }
}

/// Calls an MCP tool over HTTP. Returns whether it succeeded, with its answer or error text.
pub(super) async fn call(
    addr: SocketAddr,
    key: &str,
    tool: &str,
    arguments: Value,
) -> (bool, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .post(format!("http://{addr}/mcp"))
        .bearer_auth(key)
        .header("accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        }))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    assert!(status.is_success(), "{tool}: {status} {text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    let result = &body["result"];
    (
        result["isError"] != json!(true),
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool}: {text}"))
            .to_string(),
    )
}

/// Every tool answers from the key's own sites. A record on another site gets the same answer as
/// an id that doesn't exist, and a user key is turned away at the door.
#[tokio::test]
async fn mcp_tools_read_only_the_keys_sites() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let mut hosts = Vec::new();
    for name in ["reachable-host", "foreign-host"] {
        let site = state
            .services
            .site_service
            .create(site(&org.id), AuthenticatedEntity::System)
            .await
            .unwrap();
        let mut host = host(&site.id);
        host.base.name = HostName::manual(name.to_string());
        let host = state
            .services
            .host_service
            .create(host, AuthenticatedEntity::System)
            .await
            .unwrap();
        hosts.push((site.id, host.id));
    }
    let [(own_site, own_host), (foreign_site, foreign_host)] = hosts[..] else {
        panic!("two hosts");
    };
    let (id, user_plaintext) =
        user_key(&state, org.id, UserOrgPermissions::Viewer, vec![own_site]).await;
    let addr = serve(&state).await;

    let (status, _) = send(
        addr,
        Method::POST,
        "/mcp",
        &user_plaintext,
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, 403, "a user key on the MCP server");

    let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
    retype(&state, id, ApiKeyType::Mcp, &key).await;

    let (ok, text) = call(
        addr,
        &key,
        "scanopy_query",
        json!({ "record_type": "Host" }),
    )
    .await;
    assert!(ok, "{text}");
    let answer: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(answer["total"], 1, "{text}");
    assert_eq!(answer["records"][0]["id"], json!(own_host), "{text}");

    let (_, text) = call(
        addr,
        &key,
        "scanopy_query",
        json!({ "record_type": "Host", "filters": { "site_ids": [foreign_site] } }),
    )
    .await;
    assert!(!text.contains("foreign-host"), "{text}");

    for tool in ["scanopy_host_profile", "scanopy_neighbors"] {
        let (ok, text) = call(addr, &key, tool, json!({ "host": "reachable-host" })).await;
        assert!(ok && text.contains(&own_host.to_string()), "{tool}: {text}");
        let (ok, text) = call(addr, &key, tool, json!({ "host": "foreign-host" })).await;
        assert!(!ok, "{tool}: {text}");
    }

    let mut answers = Vec::new();
    for id in [foreign_host, Uuid::new_v4()] {
        let arguments = json!({ "record_type": "Host", "id": id });
        let (ok, text) = call(addr, &key, "scanopy_get", arguments).await;
        assert!(!ok, "{text}");
        answers.push(text.replace(&id.to_string(), "ID"));
    }
    assert_eq!(answers[0], answers[1], "a foreign id and a missing id");

    // Part of a name isn't the name, even when only one host has it.
    let (ok, text) = call(
        addr,
        &key,
        "scanopy_host_profile",
        json!({ "host": "reachable" }),
    )
    .await;
    assert!(!ok && text.contains(&own_host.to_string()), "{text}");

    // The exports hold the key's own sites, and nothing of the others.
    for format in ["csv", "zip"] {
        let path = format!("/api/v1/hosts/export/{format}");
        let url = format!("http://{addr}{path}");
        let client = crate::server::shared::outbound::local_client();
        let request = client.build().unwrap().get(url).bearer_auth(&key);
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 200, "{path}");
        let mut body = response.bytes().await.unwrap().to_vec();
        if format == "zip" {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(body)).unwrap();
            body = Vec::new();
            for i in 0..zip.len() {
                std::io::Read::read_to_end(&mut zip.by_index(i).unwrap(), &mut body).unwrap();
            }
        }
        let text = String::from_utf8(body).unwrap();
        assert!(text.contains(&own_host.to_string()), "{path}: {text}");
        for foreign in [foreign_host, foreign_site] {
            assert!(!text.contains(&foreign.to_string()), "{path}: {text}");
        }
    }

    for limit in [0, 101] {
        let arguments = json!({ "record_type": "Host", "limit": limit });
        let (ok, text) = call(addr, &key, "scanopy_query", arguments).await;
        assert!(!ok, "limit {limit}: {text}");
    }
    let (ok, text) = call(addr, &key, "scanopy_issues", json!({})).await;
    assert!(ok, "{text}");
    let (ok, text) = call(
        addr,
        &key,
        "scanopy_describe",
        json!({ "record_type": "Host" }),
    )
    .await;
    assert!(ok && text.contains("site_ids"), "{text}");
}

/// A signed-in user creates an MCP key and can't turn it into a user key, and can't create a
/// daemon key here. Paths under the MCP server's lead nowhere.
#[tokio::test]
async fn a_keys_type_is_set_once() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let site = state
        .services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let owner = state
        .services
        .user_service
        .create(user(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let addr = serve_as(
        &state,
        AuthenticatedEntity::User {
            user_id: owner.id,
            organization_id: org.id,
            permissions: UserOrgPermissions::Viewer,
            access: access_on(UserOrgPermissions::Viewer, &[site.id]),
            email: owner.base.email.clone(),
            email_verified: true,
            terms_accepted_at: None,
        },
    )
    .await;
    let path = "/api/v1/user-api-keys";
    let body = |key_type: &str| {
        json!({
            "name": "agent",
            "key_type": key_type,
            "permissions": "Viewer",
            "is_enabled": true,
            "expires_at": null,
            "site_ids": [site.id],
        })
    };

    let (status, text) = send(addr, Method::POST, path, "", Some(&body("daemon"))).await;
    assert_eq!(status, 400, "{text}");

    let (status, created) = send(addr, Method::POST, path, "", Some(&body("mcp"))).await;
    assert_eq!(status, 200, "{created}");
    let plaintext = created["data"]["key"].as_str().unwrap();
    assert_eq!(ApiKeyType::from_key(plaintext), (ApiKeyType::Mcp, true));

    let id: Uuid = created["data"]["api_key"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let update = format!("{path}/{id}");
    let (status, text) = send(addr, Method::PUT, &update, "", Some(&body("user"))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(stored(&state, id).await.base.key_type, ApiKeyType::Mcp);

    let (status, rotated) = send(addr, Method::POST, &format!("{update}/rotate"), "", None).await;
    assert_eq!(status, 200, "{rotated}");
    let plaintext = rotated["data"]["key"].as_str().unwrap();
    assert_eq!(ApiKeyType::from_key(plaintext), (ApiKeyType::Mcp, true));
    let command = rotated["data"]["mcp_install"]["unix"].as_str().unwrap();
    assert!(command.contains(plaintext), "{command}");

    // Only an MCP key has a command.
    let (status, created) = send(addr, Method::POST, path, "", Some(&body("user"))).await;
    assert_eq!(status, 200, "{created}");
    let id = created["data"]["api_key"]["id"].as_str().unwrap();
    let rotate = format!("{path}/{id}/rotate");
    let (status, rotated) = send(addr, Method::POST, &rotate, "", None).await;
    assert_eq!(status, 200, "{rotated}");
    assert!(rotated["data"]["mcp_install"].is_null(), "{rotated}");

    // No key of either type gets anywhere below the MCP server's own path.
    let (_, user_plaintext) = user_key_of(
        &state,
        owner.id,
        org.id,
        UserOrgPermissions::Viewer,
        Some(vec![site.id]),
    )
    .await;
    let real = serve(&state).await;
    for path in ["/mcp/", "/mcp/tools"] {
        for key in [plaintext, user_plaintext.as_str()] {
            let (status, _) = send(real, Method::POST, path, key, Some(&json!({}))).await;
            assert_eq!(status, 404, "{path}");
        }
    }
}

/// A key reaches what its owner still can: once the owner is a Member on one site, an All sites
/// Owner key reads that site alone.
#[tokio::test]
async fn an_mcp_key_shrinks_with_its_owner() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let create_site = || {
        let sites = &state.services.site_service;
        sites.create(site(&org.id), AuthenticatedEntity::System)
    };
    let (kept, lost) = (create_site().await.unwrap(), create_site().await.unwrap());
    let users = &state.services.user_service;
    let mut owner = user(&org.id);
    owner.base.email = "shrinking@example.com".parse().unwrap();
    let owner = users
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    set_user_access(&state, owner.id, UserOrgPermissions::Owner, &[]).await;
    // A second Owner: an organization's only one can't be demoted.
    user_key(&state, org.id, UserOrgPermissions::Owner, vec![]).await;
    let (id, _) = user_key_of(&state, owner.id, org.id, UserOrgPermissions::Owner, None).await;
    let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
    retype(&state, id, ApiKeyType::Mcp, &key).await;
    let addr = serve(&state).await;
    let sites = json!({ "record_type": "Site" });

    let (ok, text) = call(addr, &key, "scanopy_query", sites.clone()).await;
    assert!(ok && text.contains(&lost.id.to_string()), "{text}");

    set_user_access(&state, owner.id, UserOrgPermissions::Member, &[kept.id]).await;
    let (ok, text) = call(addr, &key, "scanopy_query", sites).await;
    assert!(ok && text.contains(&kept.id.to_string()), "{text}");
    assert!(!text.contains(&lost.id.to_string()), "{text}");
}

/// A lookup that can't read every match names no host, and a dismissed host is nobody's neighbor.
#[tokio::test]
async fn mcp_lookups_say_when_they_stop_and_leave_out_dismissed_hosts() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let services = &state.services;
    let site = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let hosts = services.host_service.storage();
    let named = |name: String| {
        let mut host = host(&site.id);
        host.base.name = HostName::manual(name);
        host
    };
    let many: Vec<_> = (0..501).map(|i| named(format!("rack-{i}"))).collect();
    hosts.create_many(&many).await.unwrap();
    let (switch, shown, mut dismissed) = (
        named("edge-switch".to_string()),
        named("shown-nas".to_string()),
        named("dismissed-nas".to_string()),
    );
    for host in [&switch, &shown, &dismissed] {
        hosts.create(host).await.unwrap();
    }
    for other in [shown.id, dismissed.id] {
        link(services, site.id, switch.id, other).await;
    }
    dismissed.dismissed_at = Some(crate::server::shared::clock::now());
    hosts.update(&mut dismissed).await.unwrap();

    let (id, _) = user_key(&state, org.id, UserOrgPermissions::Owner, vec![site.id]).await;
    let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
    retype(&state, id, ApiKeyType::Mcp, &key).await;
    let addr = serve(&state).await;

    let (ok, text) = call(addr, &key, "scanopy_neighbors", json!({ "host": "rack-0" })).await;
    assert!(ok, "a full name matches few enough hosts to read: {text}");
    let (ok, text) = call(addr, &key, "scanopy_neighbors", json!({ "host": "rack-" })).await;
    assert!(!ok && text.contains("only the first 500"), "{text}");

    for tool in ["scanopy_neighbors", "scanopy_host_profile"] {
        let (ok, text) = call(addr, &key, tool, json!({ "host": "edge-switch" })).await;
        assert!(ok && text.contains("shown-nas"), "{tool}: {text}");
        assert!(!text.contains(&dismissed.id.to_string()), "{tool}: {text}");

        let (ok, text) = call(addr, &key, tool, json!({ "host": dismissed.id })).await;
        assert!(ok && text.contains("dismissed_at"), "{tool}: {text}");
    }
}

/// A port is named as the device names it, whatever the interface export writes in its cell.
#[tokio::test]
async fn an_mcp_answer_names_a_port_as_the_device_does() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let services = &state.services;
    let site = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let hosts = services.host_service.storage();
    let mut switch = host(&site.id);
    switch.base.name = HostName::manual("edge-switch".to_string());
    let nas = host(&site.id);
    for host in [&switch, &nas] {
        hosts.create(host).await.unwrap();
    }
    link(services, site.id, switch.id, nas.id).await;
    let interfaces = services.interface_service.storage();
    let filter = StorableFilter::<Interface>::new_from_host_ids(&[switch.id]);
    let mut port = interfaces.get_all(filter).await.unwrap().remove(0);
    port.base.if_name = Some("-uplink".to_string());
    interfaces.update(&mut port).await.unwrap();

    let owner = owner_of(&state, org.id).await;
    let key = mcp_key(&state, owner, org.id, UserOrgPermissions::Owner).await;
    let addr = serve(&state).await;

    for (tool, list) in [
        ("scanopy_neighbors", "links"),
        ("scanopy_host_profile", "connected"),
    ] {
        let (ok, text) = call(addr, &key, tool, json!({ "host": "edge-switch" })).await;
        assert!(ok, "{tool}: {text}");
        let answer: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(answer[list][0]["port"]["name"], "-uplink", "{tool}: {text}");
    }
}

/// An MCP key of `permissions`, on every site of an Owner of the organization.
pub(super) async fn mcp_key(
    state: &AppState,
    owner: Uuid,
    organization_id: Uuid,
    permissions: UserOrgPermissions,
) -> String {
    let (id, _) = user_key_of(state, owner, organization_id, permissions, None).await;
    let (key, _) = generate_api_key_for_storage(ApiKeyType::Mcp);
    retype(state, id, ApiKeyType::Mcp, &key).await;
    key
}

pub(super) async fn owner_of(state: &AppState, organization_id: Uuid) -> Uuid {
    let mut owner = user(&organization_id);
    // An address belongs to one user.
    owner.base.email = EmailAddress::new_unchecked(format!("{}@example.test", Uuid::new_v4()));
    let users = &state.services.user_service;
    let mut owner = users
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    owner.base.email_verified = true;
    let owner = users
        .update(
            &mut owner,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    set_user_access(state, owner.id, UserOrgPermissions::Owner, &[]).await;
    owner.id
}

/// Each setup route needs the level its tool names, and a daemon goes only on a site the key holds.
#[tokio::test]
async fn setup_needs_the_level_the_tool_names() {
    use UserOrgPermissions::{Admin, Member, Owner, Viewer};
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let owner = owner_of(&state, org.id).await;
    let own_site = site(&org.id);
    let own_site = state
        .services
        .site_service
        .create(own_site, AuthenticatedEntity::System)
        .await
        .unwrap();
    let addr = serve(&state).await;

    let daemon_on = |site_id: Uuid| json!({ "name": "edge", "site_id": site_id, "mode": "daemon_poll", "os": "linux" });
    let site = json!({ "name": "Branch", "organization_id": org.id });
    let preview = json!({ "key_type": "Online" });
    for (level, creates_site, provisions, sets_up_server) in [
        (Viewer, false, false, false),
        (Member, false, false, false),
        (Admin, true, true, false),
        (Owner, true, true, true),
    ] {
        let key = mcp_key(&state, owner, org.id, level).await;
        for (path, body, allowed) in [
            ("/api/v1/sites", &site, creates_site),
            (
                "/api/v1/daemons/provision",
                &daemon_on(own_site.id),
                provisions,
            ),
            ("/api/v1/servers/setup/preview", &preview, sets_up_server),
        ] {
            let (status, answer) = send(addr, Method::POST, path, &key, Some(body)).await;
            assert_eq!(
                status != 403,
                allowed,
                "{level:?} {path}: {status} {answer}"
            );
            assert!(status < 500, "{level:?} {path}: {status} {answer}");
        }
        // `scanopy mcp install` reads the level here and stops before a setup the key can't do.
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let tools = crate::server::shared::outbound::local_client()
            .build()
            .unwrap()
            .post(format!("http://{addr}/mcp"))
            .bearer_auth(&key)
            .header("accept", "application/json, text/event-stream")
            .json(&list)
            .send()
            .await
            .unwrap();
        let tools: Value = tools.json().await.unwrap();
        assert_eq!(tools["result"]["_meta"][KEY_LEVEL], json!(level));
        // The key can't look its organization up, so the tool leaves it out.
        let community = |path: &str| {
            json!({
                "name": format!("{level:?}"),
                "daemon_os": "Unix",
                "credential_type": {
                    "type": "SnmpCommunity",
                    "community": { "mode": "FilePath", "path": path }
                }
            })
        };
        let path = "/api/v1/credentials";
        let body = community(&format!("/etc/scanopy/{level:?}"));
        let (status, answer) = send(addr, Method::POST, path, &key, Some(&body)).await;
        assert_eq!(status == 200, creates_site, "{level:?}: {status} {answer}");
        if creates_site {
            let created = &answer["data"];
            assert_eq!(created["organization_id"], json!(org.id));

            // An update that leaves it out is refused, and the credential keeps its organization.
            let path = format!("{path}/{}", created["id"].as_str().unwrap());
            let (_, user_key) = user_key_of(&state, owner, org.id, level, None).await;
            let changed = community("/etc/scanopy/changed");
            let (status, answer) = send(addr, Method::PUT, &path, &user_key, Some(&changed)).await;
            assert_eq!(status, 403, "{answer}");
            let (_, now) = send(addr, Method::GET, &path, &user_key, None).await;
            assert_eq!(now["data"]["organization_id"], json!(org.id));
            assert_eq!(now["data"]["credential_type"], created["credential_type"]);
        }
    }

    let foreign_org = create_org(&state, get_enterprise_plan(), None).await;
    let foreign_site = state
        .services
        .site_service
        .create(super::site(&foreign_org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let key = mcp_key(&state, owner, org.id, Owner).await;
    let mut answers = Vec::new();
    for site_id in [foreign_site.id, Uuid::new_v4()] {
        let body = daemon_on(site_id);
        let (status, answer) = send(
            addr,
            Method::POST,
            "/api/v1/daemons/provision",
            &key,
            Some(&body),
        )
        .await;
        assert!((400..500).contains(&status), "{status} {answer}");
        answers.push((status, answer["error"].clone()));
    }
    assert_eq!(answers[0], answers[1]);

    let foreign_owner = owner_of(&state, foreign_org.id).await;
    let foreign_key = mcp_key(&state, foreign_owner, foreign_org.id, Owner).await;
    let (status, answer) = send(
        addr,
        Method::POST,
        "/api/v1/daemons/provision",
        &foreign_key,
        Some(&daemon_on(foreign_site.id)),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    let foreign_daemon = answer["data"]["daemon"]["id"].as_str().unwrap().to_string();
    for (key, id, expected) in [
        (&foreign_key, &foreign_daemon, 200),
        (&key, &foreign_daemon, 404),
        (&key, &Uuid::new_v4().to_string(), 404),
    ] {
        let path = format!("/api/v1/daemons/{id}/install-command?purpose=install");
        let (status, answer) = send(addr, Method::GET, &path, key, None).await;
        assert_eq!(status, expected, "{answer}");
    }
}

#[tokio::test]
async fn the_demo_organization_is_set_up_only_by_its_owner() {
    let (state, _container) = cloud_test_state().await;
    let plan = BillingPlan::Demo(get_enterprise_plan().config());
    let org = create_org(&state, plan, None).await;
    let owner = owner_of(&state, org.id).await;
    let gate = axum::middleware::from_fn_with_state(state.clone(), demo_mode_middleware);
    let (router, _) = create_router(state.clone());
    let app = router.layer(gate).with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let service = app.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

    let site = json!({ "name": "Branch", "organization_id": org.id });
    for (level, expected) in [
        (UserOrgPermissions::Admin, 403),
        (UserOrgPermissions::Owner, 200),
    ] {
        let key = mcp_key(&state, owner, org.id, level).await;
        let (status, answer) = send(addr, Method::POST, "/api/v1/sites", &key, Some(&site)).await;
        assert_eq!(status, expected, "{level:?}: {answer}");
    }
}

/// Buying a plan for a server setup does what the user agreed to, or nothing.
#[tokio::test]
async fn a_plan_is_not_bought_under_a_change_that_no_longer_holds() {
    let (state, _container) = test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        stripe_webhook_secret: Some("whsec_unused".to_string()),
        ..ServerConfig::default()
    })
    .await;
    let billing = state.services.billing_service.as_ref().unwrap();
    billing.plans.set(get_purchasable_plans()).unwrap();
    let mut org = create_org(&state, get_enterprise_plan(), None).await;
    let pro = get_purchasable_plans()
        .into_iter()
        .find(|plan| plan.id() == "Pro")
        .unwrap();
    org.base.plan = pro;
    org.base.plan_status = Some(PlanStatus::Active);
    org.base.has_payment_method = true;
    state
        .services
        .organization_service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    let owner = owner_of(&state, org.id).await;
    let key = mcp_key(&state, owner, org.id, UserOrgPermissions::Owner).await;
    let addr = serve(&state).await;

    let setup = json!({ "key_type": "Online" });
    let preview = "/api/v1/servers/setup/preview";
    let (status, answer) = send(addr, Method::POST, preview, &key, Some(&setup)).await;
    assert_eq!(status, 200, "{answer}");
    let change = &answer["data"];
    assert!(
        change["name"].as_str().unwrap().contains("pay-now"),
        "{answer}"
    );

    let body = json!({
        "plan": change["plan"],
        "agreed": { "setup": setup, "change": "start-trial-until-2020-01-01" },
    });
    let (status, answer) = send(
        addr,
        Method::POST,
        "/api/billing/checkout",
        &key,
        Some(&body),
    )
    .await;
    assert_eq!(status, 409, "{answer}");
}

/// Every field a tool offers comes back when the record has it, and one the list doesn't carry is
/// refused by name instead of left out.
#[tokio::test]
async fn an_mcp_query_returns_the_fields_it_offers() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let services = &state.services;
    let site = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let host = host(&site.id);
    services.host_service.storage().create(&host).await.unwrap();
    let service = service(&site.id, &host.id);
    services
        .service_service
        .storage()
        .create(&service)
        .await
        .unwrap();
    let subnet = subnet(&site.id);
    services
        .subnet_service
        .storage()
        .create(&subnet)
        .await
        .unwrap();
    let mut address = ip_address(&site.id, &subnet.id);
    address.base.host_id = host.id;
    address.base.ip_address = "fe80::1".parse().unwrap();
    services
        .ip_address_service
        .storage()
        .create(&address)
        .await
        .unwrap();
    let port = port(&site.id, &host.id);
    services.port_service.storage().create(&port).await.unwrap();
    let interface = Interface::new(InterfaceBase {
        host_id: host.id,
        site_id: site.id,
        if_index: Some(1),
        if_name: Some("Gi1/0/1".to_string()),
        ..Default::default()
    });
    services
        .interface_service
        .storage()
        .create(&interface)
        .await
        .unwrap();
    let owner = owner_of(&state, org.id).await;
    let key = mcp_key(&state, owner, org.id, UserOrgPermissions::Owner).await;
    let addr = serve(&state).await;

    // A host always comes with its addresses, and with its other children when asked.
    for (fields, carried) in [
        (json!([]), vec!["interface_ip"]),
        (
            json!(["services", "ports", "interfaces"]),
            vec!["interface_ip", "services", "ports", "interfaces"],
        ),
    ] {
        let query = json!({ "record_type": "Host", "fields": fields });
        let (ok, text) = call(addr, &key, "scanopy_query", query).await;
        assert!(ok, "{text}");
        let answer: Value = serde_json::from_str(&text).unwrap();
        for field in carried {
            let children = answer["records"][0][field].as_array();
            assert_eq!(children.map(Vec::len), Some(1), "{field}: {text}");
        }
    }

    for spelling in ["FE80::1", "fe80:0:0:0:0:0:0:1"] {
        let profile = json!({ "host": spelling });
        let (ok, text) = call(addr, &key, "scanopy_host_profile", profile).await;
        assert!(ok && text.contains(&host.id.to_string()), "{text}");
    }

    for (record_type, field) in [("IPAddress", "services"), ("Site", "subnets")] {
        let query = json!({ "record_type": record_type, "fields": [field] });
        let (ok, text) = call(addr, &key, "scanopy_query", query).await;
        assert!(!ok && text.contains(field), "{record_type}: {text}");
    }
}

/// The agent reads why its filter was refused, so it can correct it.
#[tokio::test]
async fn an_mcp_answer_gives_the_reason_for_a_refusal() {
    let (state, _container) = cloud_test_state().await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let owner = owner_of(&state, org.id).await;
    let key = mcp_key(&state, owner, org.id, UserOrgPermissions::Owner).await;
    let addr = serve(&state).await;
    let query = json!({ "record_type": "Host", "filters": { "site_ids": ["Boston"] } });
    let (ok, text) = call(addr, &key, "scanopy_query", query).await;
    assert!(!ok && text.contains("UUID"), "{text}");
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
            &[ToolRoute::Daemon, ToolRoute::DaemonUpgradeCommand],
            daemon.id,
            Value::Null,
        ),
        (&[ToolRoute::RotateDaemonKey], key.id, Value::Null),
        // An organization's credential belongs to no site, so it comes last.
        (
            &[ToolRoute::Credential, ToolRoute::SaveCredential],
            credential.id,
            json!(credential),
        ),
    ]
}

/// Calls `route` on the record `id`. Returns the answer with the id taken out.
pub(super) async fn call_on(
    addr: SocketAddr,
    key: &str,
    route: ToolRoute,
    id: Uuid,
    saved: &Value,
) -> (u16, String) {
    let body = match route {
        ToolRoute::StartScan => json!(id),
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
    let (status, answer) = send(addr, method, &route.path(Some(id)), key, body).await;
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

    for foreign in [&another_sites[..5], &another_organizations] {
        for ((routes, foreign_id, _), (_, _, saved)) in foreign.iter().zip(&own) {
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

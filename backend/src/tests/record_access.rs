//! Requests that name one record, through the real router. A record the caller can't access
//! answers exactly as one that doesn't exist. Each request also names the caller's own record,
//! since an address that doesn't exist answers 404 too.

use std::collections::HashMap;
use std::sync::Arc;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve, set_user_access, user_key, user_key_of};
use super::self_hosted_licensing::{cloud_test_state, test_state_from};
use super::tenant_isolation::{
    Tenant, scan, serve_as_daemon, stored_daemon, stored_site, stored_topology, stored_user, tenant,
};
use super::{host, ip_address, service, subnet};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::bindings::r#impl::base::{Binding, BindingBase, BindingType};
use crate::server::config::{AppState, ServerConfig};
use crate::server::daemon_api_keys::r#impl::base::{DaemonApiKey, DaemonApiKeyBase};
use crate::server::interfaces::r#impl::base::{Interface, InterfaceBase};
use crate::server::invites::r#impl::base::{Invite, InviteBase};
use crate::server::shared::clock;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Storable;
use crate::server::shared::types::entities::{EntitySource, InferredVia};
use crate::server::shares::r#impl::base::{Share, ShareBase};
use crate::server::snapshots::types::base::Snapshot;
use crate::server::tags::r#impl::base::{Tag, TagBase};
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// Stands for the record's id in a request's path and body.
pub(super) const ID: &str = "{id}";

/// Whose record: the caller's, or another organization's.
#[derive(Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
enum Side {
    Own,
    Foreign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Record {
    Host,
    MergedHost,
    SpareHost,
    Daemon,
    Subnet,
    IpAddress,
    Service,
    Binding,
    Interface,
    Discovery,
    Session,
    DaemonKey,
    UserKey,
    Topology,
    Share,
    Snapshot,
    Tag,
    User,
}

/// A tenant's records by type, with the body that saves each unchanged.
type Records = HashMap<Record, (Uuid, Value)>;

async fn records(state: &Arc<AppState>, tenant: &Tenant, side: Side) -> Records {
    let services = &state.services;
    let system = || AuthenticatedEntity::System;
    let site_id = tenant.site.id;
    let mut records = Records::new();

    let mut row = host(&site_id);
    if side == Side::Foreign {
        // A host whose own state refuses a merge, a rescan and a delete.
        row.base.source = EntitySource::Inferred {
            via: InferredVia::Neighbour,
        };
    }
    let stored_host = services.host_service.create(row, system()).await.unwrap();
    records.insert(
        Record::Host,
        (
            stored_host.id,
            json!({ "name": "renamed", "tags": [], "id": stored_host.id }),
        ),
    );
    let merged = services
        .host_service
        .create(host(&site_id), system())
        .await
        .unwrap();
    records.insert(Record::MergedHost, (merged.id, Value::Null));
    let spare = services
        .host_service
        .create(host(&site_id), system())
        .await
        .unwrap();
    records.insert(Record::SpareHost, (spare.id, Value::Null));

    let mut daemon = stored_daemon(state, tenant).await;

    let stored_subnet = services
        .subnet_service
        .create(subnet(&site_id), system())
        .await
        .unwrap();
    records.insert(Record::Subnet, (stored_subnet.id, json!(stored_subnet)));

    let mut row = ip_address(&site_id, &stored_subnet.id);
    row.base.host_id = merged.id;
    let address = services
        .ip_address_service
        .create(row, system())
        .await
        .unwrap();
    records.insert(Record::IpAddress, (address.id, json!(address)));

    let stored_service = services
        .service_service
        .create(service(&site_id, &merged.id), system())
        .await
        .unwrap();
    let binding = services
        .binding_service
        .create(
            Binding::new(BindingBase::new(
                stored_service.id,
                site_id,
                BindingType::IPAddress {
                    ip_address_id: address.id,
                },
            )),
            system(),
        )
        .await
        .unwrap();
    records.insert(Record::Binding, (binding.id, json!(binding)));

    let interface = services
        .interface_service
        .create(
            Interface::new(InterfaceBase {
                host_id: merged.id,
                site_id,
                if_index: Some(1),
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    records.insert(Record::Interface, (interface.id, Value::Null));

    let discovery = services
        .discovery_service
        .create(scan(&daemon, vec![]), system())
        .await
        .unwrap();
    records.insert(Record::Discovery, (discovery.id, json!(discovery)));
    services
        .discovery_service
        .start_session(discovery.clone(), system())
        .await
        .unwrap();
    let session = services
        .discovery_service
        .start_session(scan(&daemon, vec![]), system())
        .await
        .unwrap();
    records.insert(Record::Session, (session.session_id, Value::Null));

    let key = services
        .daemon_api_key_service
        .create(
            DaemonApiKey::new(DaemonApiKeyBase {
                key: format!("hash of {side}"),
                name: "key".to_string(),
                site_id,
                is_enabled: true,
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    records.insert(Record::DaemonKey, (key.id, json!(key)));
    daemon.base.api_key_id = Some(key.id);
    let daemon = services
        .daemon_service
        .update(&mut daemon, system(), UpdateReason::EntityRequested)
        .await
        .unwrap();
    records.insert(Record::Daemon, (daemon.id, json!(daemon)));

    let topology = stored_topology(state, site_id).await;
    records.insert(Record::Topology, (topology.id, json!(topology)));
    let share = services
        .share_service
        .create(
            Share::new(ShareBase {
                site_id,
                topology_id: topology.id,
                name: "shared".to_string(),
                created_by: tenant.owner.id,
                is_enabled: true,
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    records.insert(Record::Share, (share.id, json!({ "share": share })));
    let snapshot = services
        .snapshot_service
        .create(Snapshot::new(site_id, clock::now(), None), system())
        .await
        .unwrap();
    records.insert(Record::Snapshot, (snapshot.id, Value::Null));

    let tag = services
        .tag_service
        .create(
            Tag::new(TagBase {
                name: format!("tag of {side}"),
                organization_id: tenant.org.id,
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    records.insert(Record::Tag, (tag.id, json!(tag)));

    let colleague = stored_user(state, tenant.org.id, &format!("{side}@example.com")).await;
    records.insert(Record::User, (colleague.id, json!(colleague)));
    records
}

/// The request with `id` in place of [`ID`], and its answer with `id` taken out again.
async fn answer(
    tenant: &Tenant,
    (method, path, body): &(Method, String, Value),
    id: Uuid,
) -> (u16, String) {
    let id = id.to_string();
    let body = body.to_string().replace(ID, &id);
    let body: Value = serde_json::from_str(&body).unwrap();
    let (status, answer) = send(
        tenant.addr,
        method.clone(),
        &path.replace(ID, &id),
        "session",
        (!body.is_null()).then_some(&body),
    )
    .await;
    (status, answer.to_string().replace(&id, ID))
}

#[tokio::test]
async fn a_record_the_caller_cannot_access_answers_as_a_missing_one() {
    // With email on, so the emailed install command reaches its daemon.
    let emails = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        email_log_dir: Some(emails.path().to_path_buf()),
        ..ServerConfig::default()
    })
    .await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let mut own = records(&state, &mine, Side::Own).await;
    let mut foreign = records(&state, &theirs, Side::Foreign).await;

    // A user key belongs to one user, so another user's key in the same organization is foreign.
    let viewer = UserOrgPermissions::Viewer;
    let (own_key, _) = user_key_of(&state, mine.owner.id, mine.org.id, viewer, Some(vec![])).await;
    let (foreign_key, _) = user_key(&state, mine.org.id, viewer, vec![]).await;
    let stored = state
        .services
        .user_api_key_service
        .get_by_id(&own_key)
        .await
        .unwrap()
        .unwrap();
    own.insert(Record::UserKey, (own_key, json!(stored)));
    foreign.insert(Record::UserKey, (foreign_key, Value::Null));

    let saved = |record: Record| own[&record].1.clone();
    let site = mine.site.id;
    let spare = own[&Record::SpareHost].0;
    let subnet = own[&Record::Subnet].0;
    let mut long_named_host = saved(Record::Host);
    long_named_host["name"] = json!("n".repeat(101));
    let mut long_named_tag = saved(Record::Tag);
    long_named_tag["name"] = json!("n".repeat(101));
    let email = json!({ "daemon_id": ID, "os": "linux", "purpose": "reconfigure" });

    let (get, post, put, delete) = (Method::GET, Method::POST, Method::PUT, Method::DELETE);
    let none = Value::Null;
    // Deletes come last, so each earlier request finds the caller's own record.
    let requests = [
        (Record::Tag, &get, "/tags/{id}", none.clone()),
        (Record::Tag, &put, "/tags/{id}", saved(Record::Tag)),
        (Record::Tag, &put, "/tags/{id}", long_named_tag),
        (Record::Host, &get, "/hosts/{id}", none.clone()),
        (Record::Host, &put, "/hosts/{id}", saved(Record::Host)),
        (Record::Host, &put, "/hosts/{id}", long_named_host),
        (Record::Host, &post, "/hosts/{id}/rescan", none.clone()),
        (Record::Host, &post, "/hosts/bulk-rescan", json!([ID])),
        (Record::Daemon, &get, "/daemons/{id}", none.clone()),
        (Record::Daemon, &put, "/daemons/{id}", saved(Record::Daemon)),
        (
            Record::Daemon,
            &get,
            "/daemons/{id}/install-command?purpose=reconfigure",
            none.clone(),
        ),
        (
            Record::Daemon,
            &get,
            "/daemons/{id}/upgrade-command",
            none.clone(),
        ),
        (
            Record::Daemon,
            &post,
            "/daemons/email-install-command",
            email,
        ),
        (
            Record::Daemon,
            &post,
            "/daemons/{id}/retry-connection",
            none.clone(),
        ),
        (
            Record::Daemon,
            &post,
            "/daemons/bulk-retry-connection",
            json!([ID]),
        ),
        (
            Record::Daemon,
            &post,
            "/daemons/test-reachability",
            json!({ "daemon_id": ID }),
        ),
        (Record::Subnet, &get, "/subnets/{id}", none.clone()),
        (Record::Subnet, &put, "/subnets/{id}", saved(Record::Subnet)),
        (
            Record::Subnet,
            &post,
            "/subnets/{id}/merge",
            json!({ "into": subnet }),
        ),
        (
            Record::Binding,
            &put,
            "/bindings/{id}",
            saved(Record::Binding),
        ),
        (
            Record::Interface,
            &get,
            "/interfaces/{id}/neighbours",
            none.clone(),
        ),
        (
            Record::Discovery,
            &put,
            "/discoveries/{id}",
            saved(Record::Discovery),
        ),
        (
            Record::Discovery,
            &post,
            "/discoveries/start-session",
            json!(ID),
        ),
        (
            Record::Discovery,
            &post,
            "/discoveries/bulk-start-session",
            json!([ID]),
        ),
        (
            Record::Discovery,
            &post,
            "/discoveries/bulk-cancel",
            json!([ID]),
        ),
        (
            Record::Discovery,
            &post,
            "/discoveries/bulk-set-enabled",
            json!({ "ids": [ID], "enabled": true }),
        ),
        (
            Record::Session,
            &post,
            "/discoveries/{id}/cancel",
            none.clone(),
        ),
        (
            Record::DaemonKey,
            &put,
            "/daemon-api-keys/{id}",
            saved(Record::DaemonKey),
        ),
        (
            Record::DaemonKey,
            &post,
            "/daemon-api-keys/{id}/rotate",
            none.clone(),
        ),
        (Record::UserKey, &get, "/user-api-keys/{id}", none.clone()),
        (
            Record::UserKey,
            &put,
            "/user-api-keys/{id}",
            saved(Record::UserKey),
        ),
        (
            Record::UserKey,
            &post,
            "/user-api-keys/{id}/rotate",
            none.clone(),
        ),
        (Record::User, &get, "/users/{id}", none.clone()),
        (Record::User, &put, "/users/{id}/admin", saved(Record::User)),
        (
            Record::Topology,
            &put,
            "/topologies/{id}",
            saved(Record::Topology),
        ),
        (
            Record::Topology,
            &get,
            "/topologies/{id}/export/mermaid",
            none.clone(),
        ),
        (
            Record::Topology,
            &get,
            "/topologies/{id}/export/confluence",
            none.clone(),
        ),
        (
            Record::Snapshot,
            &get,
            "/topologies/data?site_id={site}&snapshot_id={id}",
            none.clone(),
        ),
        (Record::Share, &put, "/shares/{id}", saved(Record::Share)),
        (
            Record::IpAddress,
            &put,
            "/ip-addresses/{id}",
            saved(Record::IpAddress),
        ),
        (
            Record::IpAddress,
            &delete,
            "/ip-addresses/{id}",
            none.clone(),
        ),
        (
            Record::Discovery,
            &delete,
            "/discoveries/{id}",
            none.clone(),
        ),
        (
            Record::DaemonKey,
            &delete,
            "/daemon-api-keys/{id}",
            none.clone(),
        ),
        (Record::User, &delete, "/users/{id}", none.clone()),
        (
            Record::UserKey,
            &delete,
            "/user-api-keys/{id}",
            none.clone(),
        ),
        (
            Record::MergedHost,
            &post,
            "/hosts/{host}/merge/{id}",
            none.clone(),
        ),
        (
            Record::Host,
            &post,
            "/hosts/{id}/merge/{spare}",
            none.clone(),
        ),
        (Record::Host, &delete, "/hosts/{id}", none.clone()),
        (Record::Daemon, &delete, "/daemons/{id}", none.clone()),
        (Record::Tag, &delete, "/tags/{id}", none.clone()),
    ]
    .map(|(record, method, path, body)| {
        let path = path
            .replace("{site}", &site.to_string())
            .replace("{host}", &own[&Record::Host].0.to_string())
            .replace("{spare}", &spare.to_string());
        (record, (method.clone(), format!("/api/v1{path}"), body))
    });

    let mut wrong = Vec::new();
    for (record, request) in &requests {
        let name = format!("{} {}", request.0, request.1);
        let missing = answer(&mine, request, Uuid::new_v4()).await;
        let refused = answer(&mine, request, foreign[record].0).await;
        if missing.0 != 404 || refused != missing {
            wrong.push(format!("{name}: foreign {refused:?}, missing {missing:?}"));
        }
        let own = answer(&mine, request, own[record].0).await;
        if own.0 == 404 || own.0 >= 500 {
            wrong.push(format!("{name}: the caller's own record {own:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_subnet_merge_answers_alike_for_a_foreign_and_a_missing_target() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let stored = async |tenant: &Tenant| {
        state
            .services
            .subnet_service
            .create(subnet(&tenant.site.id), AuthenticatedEntity::System)
            .await
            .unwrap()
            .id
    };
    let (own, foreign) = (stored(&mine).await, stored(&theirs).await);
    let request = (
        Method::POST,
        format!("/api/v1/subnets/{own}/merge"),
        json!({ "into": ID }),
    );
    let missing = answer(&mine, &request, Uuid::new_v4()).await;
    assert_eq!(missing.0, 404, "{}", missing.1);
    assert_eq!(answer(&mine, &request, foreign).await, missing);
}

/// The site a record is saved to is the caller's to name, so a refusal there says so.
#[tokio::test]
async fn saving_a_record_to_a_site_the_caller_cannot_access_is_forbidden() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let own = records(&state, &mine, Side::Own).await;

    for (record, path) in [
        (Record::Binding, "bindings"),
        (Record::DaemonKey, "daemon-api-keys"),
    ] {
        let (id, mut moved) = own[&record].clone();
        moved["site_id"] = json!(theirs.site.id);
        let request = (Method::PUT, format!("/api/v1/{path}/{ID}"), moved);
        assert_eq!(answer(&mine, &request, id).await.0, 403, "{path}");
    }
}

/// A stored invite to the tenant's organization.
async fn stored_invite(state: &AppState, tenant: &Tenant) -> Uuid {
    let invite = Invite::new(InviteBase {
        organization_id: tenant.org.id,
        permissions: UserOrgPermissions::Viewer,
        url: "https://example.com/invite".to_string(),
        created_by: tenant.owner.id,
        expires_at: clock::now() + chrono::Duration::days(1),
        ..Default::default()
    });
    let service = &state.services.invite_service;
    let stored = service.create(invite, AuthenticatedEntity::System).await;
    stored.unwrap().id
}

/// An API key of the tenant's owner.
async fn stored_user_key(state: &AppState, tenant: &Tenant) -> Uuid {
    let role = UserOrgPermissions::Viewer;
    set_user_access(state, tenant.owner.id, UserOrgPermissions::Owner, &[]).await;
    user_key_of(state, tenant.owner.id, tenant.org.id, role, None)
        .await
        .0
}

#[tokio::test]
async fn a_bulk_delete_skips_the_records_the_caller_cannot_access() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let own = records(&state, &mine, Side::Own).await;
    let foreign = records(&state, &theirs, Side::Foreign).await;

    let of = |record: Record| (own[&record].0, foreign[&record].0);
    let invites = (
        stored_invite(&state, &mine).await,
        stored_invite(&state, &theirs).await,
    );
    let keys = (
        stored_user_key(&state, &mine).await,
        stored_user_key(&state, &theirs).await,
    );
    for (path, (own, foreign)) in [
        ("bindings", of(Record::Binding)),
        ("interfaces", of(Record::Interface)),
        ("ip-addresses", of(Record::IpAddress)),
        ("shares", of(Record::Share)),
        ("tags", of(Record::Tag)),
        ("users", of(Record::User)),
        ("hosts", of(Record::SpareHost)),
        ("subnets", of(Record::Subnet)),
        ("invites", invites),
        ("user-api-keys", keys),
    ] {
        let delete = async |ids: Value| {
            let request = (Method::POST, format!("/api/v1/{path}/bulk-delete"), ids);
            answer(&mine, &request, foreign).await
        };
        let missing = Uuid::new_v4().to_string();
        let skipped = delete(json!([ID])).await;
        assert_eq!(skipped.0, 200, "{path}: {}", skipped.1);
        assert_eq!(delete(json!([missing])).await, skipped, "{path}");

        let mixed = delete(json!([own, ID, missing])).await;
        assert_eq!(mixed.0, 200, "{path}: {}", mixed.1);
        let counts: Value = serde_json::from_str(&mixed.1).unwrap();
        assert_eq!(counts["data"]["deleted_count"], 1, "{path}: {}", mixed.1);
        assert_eq!(counts["data"]["requested_count"], 3, "{path}");
        let alone = (Method::DELETE, format!("/api/v1/{path}/{ID}"), Value::Null);
        assert_eq!(
            answer(&mine, &alone, own).await.0,
            404,
            "{path}: own row stays"
        );
        let theirs = answer(&theirs, &alone, foreign).await;
        assert_eq!(theirs.0, 200, "{path}: {}", theirs.1);
    }
}

#[tokio::test]
async fn a_closed_copy_answers_as_a_missing_record() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let service = &state.services.subnet_service;
    let mut copy = subnet(&mine.site.id);
    copy.valid_to = Some(clock::now());
    let copy = service.create(copy, AuthenticatedEntity::System).await;
    let copy = copy.unwrap();

    let one = format!("/api/v1/subnets/{ID}");
    for request in [
        (
            Method::POST,
            "/api/v1/subnets/bulk-delete".to_string(),
            json!([ID]),
        ),
        (Method::PUT, one.clone(), json!(copy)),
        (Method::DELETE, one, Value::Null),
    ] {
        let closed = answer(&mine, &request, copy.id).await;
        let missing = answer(&mine, &request, Uuid::new_v4()).await;
        assert_eq!(closed, missing, "{} {}", request.0, request.1);
    }
    let kept = service.get_by_id(&copy.id).await.unwrap();
    assert!(!kept.expect("the copy stays").is_live_row());
}

/// A key in use and a running scan refuse a delete with 409, which only their own site sees.
#[tokio::test]
async fn a_bulk_delete_is_refused_for_the_state_of_the_callers_records_only() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let own = records(&state, &mine, Side::Own).await;
    let foreign = records(&state, &theirs, Side::Foreign).await;

    for (record, path) in [
        (Record::DaemonKey, "daemon-api-keys"),
        (Record::Discovery, "discoveries"),
    ] {
        let path = format!("/api/v1/{path}/bulk-delete");
        let foreign = foreign[&record].0;
        let request = (Method::POST, path.clone(), json!([ID]));
        let skipped = answer(&mine, &request, foreign).await;
        assert_eq!(skipped.0, 200, "{record:?}: {}", skipped.1);
        assert_eq!(answer(&mine, &request, Uuid::new_v4()).await, skipped);
        let request = (Method::POST, path, json!([own[&record].0, ID]));
        let in_use = answer(&mine, &request, foreign).await;
        assert_eq!(in_use.0, 409, "{record:?}: {}", in_use.1);
    }
}

/// The last site stays, counted over the sites the request really names.
#[tokio::test]
async fn a_bulk_delete_of_sites_counts_the_sites_in_reach() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let second = stored_site(&state, mine.org.id).await;
    let holder = stored_user(&state, mine.org.id, "holder@example.com").await;
    set_user_access(&state, holder.id, UserOrgPermissions::Owner, &[]).await;
    let sites = Some(vec![mine.site.id, second.id]);
    let role = UserOrgPermissions::Admin;
    let (_, key) = user_key_of(&state, holder.id, mine.org.id, role, sites).await;
    let addr = serve(&state).await;

    let delete = async |ids: Value| {
        send(
            addr,
            Method::POST,
            "/api/v1/sites/bulk-delete",
            &key,
            Some(&ids),
        )
        .await
    };
    let foreign = delete(json!([theirs.site.id])).await;
    assert_eq!(foreign, delete(json!([Uuid::new_v4()])).await);
    let (status, body) = delete(json!([second.id, theirs.site.id, Uuid::new_v4()])).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["deleted_count"], 1, "{body}");
    let (status, body) = delete(json!([mine.site.id])).await;
    assert_eq!(status, 403, "{body}");
}

/// Deleting an organization needs a browser session, which this router has none of.
#[tokio::test]
async fn an_organization_route_answers_alike_for_every_other_organization() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;

    for path in ["reset", "populate-demo"] {
        let path = format!("/api/v1/organizations/{ID}/{path}");
        let request = (Method::POST, path, Value::Null);
        let missing = answer(&mine, &request, Uuid::new_v4()).await;
        assert_eq!(missing.0, 403, "{request:?}: {}", missing.1);
        assert_eq!(answer(&mine, &request, theirs.org.id).await, missing);
    }
}

/// A daemon registers again when its startup answers that it doesn't exist.
#[tokio::test]
async fn a_daemon_starting_on_another_site_is_not_told_it_is_missing() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let theirs = tenant(&state, "b@example.com").await;
    let daemon = stored_daemon(&state, &theirs).await;

    let addr = serve_as_daemon(&state, mine.site.id, daemon.id).await;
    let body = json!({ "daemon_version": env!("CARGO_PKG_VERSION") });
    let path = format!("/api/daemons/{}/startup", daemon.id);
    let (status, answer) = send(addr, Method::POST, &path, "daemon", Some(&body)).await;
    assert_eq!(status, 403, "{answer}");
}

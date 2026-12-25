//! Which of a credential's assignments a save may change, through the real router.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve};
use super::ip_address;
use super::request_body_ids::{key_with, stored_subnet};
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{Tenant, stored_credential, stored_daemon, stored_site, tenant};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::config::AppState;
use crate::server::credentials::r#impl::base::Credential;
use crate::server::credentials::r#impl::types::{
    CredentialHostAssignment, CredentialTypeDiscriminants,
};
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const CREDENTIALS: &str = "/api/v1/credentials";

/// The API as an Admin of the first of an organization's two sites, each with a daemon's host.
struct Admin {
    addr: SocketAddr,
    key: String,
    organization_id: Uuid,
    /// The Admin's own site.
    own: Place,
    other: Place,
}

#[derive(Clone, Copy)]
struct Place {
    site_id: Uuid,
    /// The host of the site's daemon.
    host_id: Uuid,
}

impl Admin {
    async fn new(state: &Arc<AppState>) -> Self {
        let mut tenant = tenant(state, "a@example.com").await;
        let key = key_with(state, &tenant, UserOrgPermissions::Admin).await;
        let own = place(state, &tenant).await;
        tenant.site = stored_site(state, tenant.org.id).await;
        let other = place(state, &tenant).await;
        Self {
            addr: serve(state).await,
            key,
            organization_id: tenant.org.id,
            own,
            other,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<&Value>) -> (u16, Value) {
        let path = format!("{CREDENTIALS}{path}");
        send(self.addr, method, &path, &self.key, body).await
    }

    async fn read(&self, id: Uuid) -> Value {
        let (status, mut body) = self.send(Method::GET, &format!("/{id}"), None).await;
        assert_eq!(status, 200, "{body}");
        body["data"].take()
    }

    async fn save(&self, credential: &Value) -> (u16, Value) {
        let id = credential["id"].as_str().unwrap();
        self.send(Method::PUT, &format!("/{id}"), Some(credential))
            .await
    }

    async fn count(&self, state: &AppState) -> usize {
        let filter = StorableFilter::<Credential>::new_from_org_id(&self.organization_id);
        let service = &state.services.credential_service;
        service.get_all(filter).await.unwrap().len()
    }
}

async fn place(state: &AppState, tenant: &Tenant) -> Place {
    Place {
        site_id: tenant.site.id,
        host_id: stored_daemon(state, tenant).await.base.host_id,
    }
}

fn whole_host(host_id: Uuid) -> CredentialHostAssignment {
    CredentialHostAssignment {
        host_id,
        ip_address_ids: None,
    }
}

async fn assign(state: &AppState, id: Uuid, sites: &[Uuid], hosts: &[Uuid]) {
    let service = &state.services.credential_service;
    let hosts: Vec<_> = hosts.iter().copied().map(whole_host).collect();
    service.set_credential_sites(&id, sites).await.unwrap();
    service
        .set_credential_host_assignments(&id, &hosts)
        .await
        .unwrap();
}

/// The assigned ids, in an order of their own.
fn assigned(credential: &Value) -> (Vec<Uuid>, Vec<Uuid>) {
    let credential: Credential = serde_json::from_value(credential.clone()).unwrap();
    let mut sites = credential.base.assigned_site_ids;
    let hosts = credential.base.host_assignments.into_iter();
    let mut hosts: Vec<Uuid> = hosts.map(|assignment| assignment.host_id).collect();
    sites.sort();
    hosts.sort();
    (sites, hosts)
}

#[tokio::test]
async fn a_save_keeps_the_assignments_it_does_not_change() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let (own, other) = (admin.own, admin.other);

    let stored = stored_credential(&state, admin.organization_id).await;
    let (sites, hosts) = ([own.site_id, other.site_id], [own.host_id, other.host_id]);
    assign(&state, stored.id, &sites, &hosts).await;
    let mut credential = admin.read(stored.id).await;
    let before = assigned(&credential);
    credential["name"] = json!("renamed");
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    let after = admin.read(stored.id).await;
    assert_eq!(after["name"], "renamed");
    assert_eq!(assigned(&after), before);

    // Their own site's assignments are theirs to remove.
    credential["assigned_site_ids"] = json!([other.site_id]);
    credential["host_assignments"] = json!([whole_host(other.host_id)]);
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    let after = admin.read(stored.id).await;
    assert_eq!(assigned(&after), (vec![other.site_id], vec![other.host_id]));
}

/// This type goes only on a host that runs a daemon, which the other site's host does.
#[tokio::test]
async fn a_credential_for_daemon_hosts_keeps_one_on_another_site() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let mut stored = stored_credential(&state, admin.organization_id).await;
    stored.base.credential_type = CredentialTypeDiscriminants::DockerSocket.to_credential_type();
    let mut credential = json!(stored);
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    assign(&state, stored.id, &[], &[admin.other.host_id]).await;

    credential = admin.read(stored.id).await;
    credential["name"] = json!("renamed");
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    let after = admin.read(stored.id).await;
    assert_eq!(assigned(&after), (vec![], vec![admin.other.host_id]));
}

#[tokio::test]
async fn a_refused_assignment_saves_nothing() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let (own, other) = (admin.own, admin.other);
    let on_both = stored_credential(&state, admin.organization_id).await.id;
    let (sites, hosts) = ([own.site_id, other.site_id], [own.host_id, other.host_id]);
    assign(&state, on_both, &sites, &hosts).await;
    let on_own = stored_credential(&state, admin.organization_id).await.id;
    assign(&state, on_own, &[own.site_id], &[own.host_id]).await;

    let one_address = json!([whole_host(own.host_id), { "host_id": other.host_id, "ip_address_ids": [Uuid::new_v4()] }]);
    for (id, field, value) in [
        (on_both, "assigned_site_ids", json!([own.site_id])),
        (
            on_both,
            "host_assignments",
            json!([whole_host(own.host_id)]),
        ),
        (on_both, "host_assignments", one_address),
        (on_own, "assigned_site_ids", json!(sites)),
        (on_own, "host_assignments", json!(hosts.map(whole_host))),
    ] {
        let before = admin.read(id).await;
        let mut credential = before.clone();
        credential["name"] = json!("not saved");
        credential[field] = value;
        let (status, body) = admin.save(&credential).await;
        assert_eq!(status, 403, "{field}: {body}");
        assert_eq!(admin.read(id).await, before, "{field}");
    }

    let mut new = json!(stored_credential(&state, admin.organization_id).await);
    new["id"] = json!(Uuid::nil());
    let before = admin.count(&state).await;
    for (field, value) in [
        ("assigned_site_ids", json!([other.site_id])),
        ("host_assignments", json!([whole_host(other.host_id)])),
    ] {
        let mut refused = new.clone();
        refused[field] = value;
        let (status, body) = admin.send(Method::POST, "", Some(&refused)).await;
        assert_eq!(status, 403, "{field}: {body}");
        let batch = json!([new, refused]);
        let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
        assert_eq!(status, 403, "{field}: {body}");
    }
    assert_eq!(admin.count(&state).await, before);
}

/// An id the caller can't use answers like one that doesn't exist, and nothing is created.
#[tokio::test]
async fn creating_several_answers_alike_for_a_missing_and_a_foreign_id() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let theirs = tenant(&state, "b@example.com").await;
    let their_credential = stored_credential(&state, theirs.org.id).await.id;
    let their_host = stored_daemon(&state, &theirs).await.base.host_id;
    let mut new = json!(stored_credential(&state, admin.organization_id).await);
    new["id"] = json!(Uuid::nil());
    let before = admin.count(&state).await;

    let site: fn(Uuid) -> Value = |id| json!([id]);
    let host: fn(Uuid) -> Value = |id| json!([whole_host(id)]);
    let login: fn(Uuid) -> Value = |id| json!(id);
    for (field, value, foreign, expected) in [
        ("assigned_site_ids", site, admin.other.site_id, 403),
        ("assigned_site_ids", site, theirs.site.id, 403),
        ("host_assignments", host, admin.other.host_id, 403),
        ("host_assignments", host, their_host, 403),
        ("login_credential_id", login, their_credential, 400),
    ] {
        let mut answers = Vec::new();
        for id in [foreign, Uuid::new_v4()] {
            let mut refused = new.clone();
            refused[field] = value(id);
            let batch = json!([new, refused]);
            let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
            assert_eq!(status, expected, "{field}: {body}");
            answers.push((status, body.to_string().replace(&id.to_string(), "{id}")));
        }
        assert_eq!(answers[0], answers[1], "{field}");
    }
    assert_eq!(admin.count(&state).await, before);
}

/// The path names the credential to save, so it never conflicts with itself, whatever id the body
/// holds, and still conflicts with any other.
#[tokio::test]
async fn a_host_takes_one_credential_of_an_integration_whatever_id_the_body_names() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let mut ids = Vec::new();
    for _ in 0..2 {
        let stored = stored_credential(&state, admin.organization_id).await;
        let mut credential = json!(stored);
        credential["credential_type"] =
            json!(CredentialTypeDiscriminants::DockerProxy.to_credential_type());
        let (status, body) = admin.save(&credential).await;
        assert_eq!(status, 200, "{body}");
        ids.push(stored.id);
    }
    let [on_host, off_host] = ids[..] else {
        panic!("two credentials");
    };
    assign(&state, on_host, &[], &[admin.own.host_id]).await;

    for (saved, body_id, expected) in [
        (on_host, Uuid::nil(), 200),
        (on_host, off_host, 200),
        (off_host, on_host, 400),
    ] {
        let mut credential = admin.read(saved).await;
        credential["host_assignments"] = json!([whole_host(admin.own.host_id)]);
        credential["id"] = json!(body_id);
        let path = format!("/{saved}");
        let (status, body) = admin.send(Method::PUT, &path, Some(&credential)).await;
        assert_eq!(status, expected, "{body}");
    }
}

/// One invalid member keeps the whole batch from being created.
#[tokio::test]
async fn an_invalid_credential_saves_nothing() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let own = admin.own;
    let stored = stored_credential(&state, admin.organization_id).await.id;
    let before = admin.read(stored).await;
    let created = admin.count(&state).await;
    for (field, value) in [
        ("assigned_site_ids", json!([own.site_id, own.site_id])),
        (
            "host_assignments",
            json!([own.host_id, own.host_id].map(whole_host)),
        ),
        ("name", json!("")),
    ] {
        let mut invalid = before.clone();
        invalid[field] = value;
        let (status, body) = admin.save(&invalid).await;
        assert_eq!(status, 400, "{field}: {body}");
        assert_eq!(admin.read(stored).await, before, "{field}");
        // New credentials: only the check up front keeps the valid one from being created.
        let mut batch = json!([before, invalid]);
        batch[0]["id"] = json!(Uuid::nil());
        batch[1]["id"] = json!(Uuid::nil());
        let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
        assert_eq!(status, 400, "{field}: {body}");
        assert_eq!(admin.count(&state).await, created, "{field}");
    }
}

/// A host takes one Docker credential, and the stored one is found before the batch is created.
#[tokio::test]
async fn a_batch_stops_before_a_conflict_with_a_stored_credential() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let mut docker = stored_credential(&state, admin.organization_id).await;
    docker.id = Uuid::nil();
    let valid = json!(docker);
    docker.base.credential_type = CredentialTypeDiscriminants::DockerProxy.to_credential_type();
    docker.base.host_assignments = vec![whole_host(admin.own.host_id)];
    let docker = json!(docker);
    let (status, body) = admin.send(Method::POST, "", Some(&docker)).await;
    assert_eq!(status, 200, "{body}");

    let before = admin.count(&state).await;
    let batch = json!([valid, docker]);
    let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(admin.count(&state).await, before);
}

#[tokio::test]
async fn a_batch_is_created_with_its_assignments_in_the_callers_organization() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let theirs = tenant(&state, "b@example.com").await;
    let mut on_site = stored_credential(&state, admin.organization_id).await;
    on_site.id = Uuid::nil();
    let mut on_host = on_site.clone();
    on_site.base.assigned_site_ids = vec![admin.own.site_id];
    on_host.base.host_assignments = vec![whole_host(admin.own.host_id)];
    on_host.base.organization_id = theirs.org.id;
    let batch = json!([on_site, on_host]);
    let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
    assert_eq!(status, 200, "{body}");

    let expected = [
        (vec![admin.own.site_id], vec![]),
        (vec![], vec![admin.own.host_id]),
    ];
    let created = body["data"].as_array().unwrap();
    assert_eq!(created.len(), expected.len());
    for (created, expected) in created.iter().zip(expected) {
        let id = serde_json::from_value(created["id"].clone()).unwrap();
        let stored = admin.read(id).await;
        assert_eq!(stored["organization_id"], json!(admin.organization_id));
        assert_eq!(assigned(&stored), expected);
    }
}

#[tokio::test]
async fn an_assignments_addresses_can_come_back_in_another_order() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let Place { site_id, host_id } = admin.other;
    let subnet_id = stored_subnet(&state, site_id).await;
    let mut addresses = Vec::new();
    for last in [5, 6] {
        let mut row = ip_address(&site_id, &subnet_id);
        row.base.host_id = host_id;
        row.base.ip_address = Ipv4Addr::new(192, 168, 1, last).into();
        let service = &state.services.ip_address_service;
        let stored = service.create(row, AuthenticatedEntity::System).await;
        addresses.push(stored.unwrap().id);
    }
    let stored = stored_credential(&state, admin.organization_id).await.id;
    let limited = CredentialHostAssignment {
        host_id,
        ip_address_ids: Some(addresses),
    };
    let service = &state.services.credential_service;
    service
        .set_credential_host_assignments(&stored, &[limited])
        .await
        .unwrap();

    let mut credential = admin.read(stored).await;
    let ids = &mut credential["host_assignments"][0]["ip_address_ids"];
    ids.as_array_mut().unwrap().reverse();
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
}

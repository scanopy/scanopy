//! Which of a credential's assignments a save may change, through the real router.

use std::net::SocketAddr;
use std::sync::Arc;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve};
use super::request_body_ids::key_with;
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{stored_credential, stored_daemon, stored_site, tenant};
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
    /// The Admin's own site and host.
    own: (Uuid, Uuid),
    other: (Uuid, Uuid),
}

impl Admin {
    async fn new(state: &Arc<AppState>) -> Self {
        let mut tenant = tenant(state, "a@example.com").await;
        let key = key_with(state, &tenant, UserOrgPermissions::Admin).await;
        let own = (tenant.site.id, stored_daemon(state, &tenant).await);
        tenant.site = stored_site(state, tenant.org.id).await;
        let other = (tenant.site.id, stored_daemon(state, &tenant).await);
        Self {
            addr: serve(state).await,
            key,
            organization_id: tenant.org.id,
            own: (own.0, own.1.base.host_id),
            other: (other.0, other.1.base.host_id),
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
    let ((own_site, own_host), (other_site, other_host)) = (admin.own, admin.other);

    let stored = stored_credential(&state, admin.organization_id).await;
    let (sites, hosts) = ([own_site, other_site], [own_host, other_host]);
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
    credential["assigned_site_ids"] = json!([other_site]);
    credential["host_assignments"] = json!([whole_host(other_host)]);
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    let after = admin.read(stored.id).await;
    assert_eq!(assigned(&after), (vec![other_site], vec![other_host]));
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
    assign(&state, stored.id, &[], &[admin.other.1]).await;

    credential = admin.read(stored.id).await;
    credential["name"] = json!("renamed");
    let (status, body) = admin.save(&credential).await;
    assert_eq!(status, 200, "{body}");
    let after = admin.read(stored.id).await;
    assert_eq!(assigned(&after), (vec![], vec![admin.other.1]));
}

#[tokio::test]
async fn a_refused_assignment_saves_nothing() {
    let (state, _container) = cloud_test_state().await;
    let admin = Admin::new(&state).await;
    let ((own_site, own_host), (other_site, other_host)) = (admin.own, admin.other);
    let on_both = stored_credential(&state, admin.organization_id).await.id;
    let (sites, hosts) = ([own_site, other_site], [own_host, other_host]);
    assign(&state, on_both, &sites, &hosts).await;
    let on_own = stored_credential(&state, admin.organization_id).await.id;
    assign(&state, on_own, &[own_site], &[own_host]).await;

    let one_address = json!([whole_host(own_host), { "host_id": other_host, "ip_address_ids": [Uuid::new_v4()] }]);
    for (id, field, value) in [
        (on_both, "assigned_site_ids", json!([own_site])),
        (on_both, "host_assignments", json!([whole_host(own_host)])),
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
    let service = &state.services.credential_service;
    let count = async || {
        let filter = StorableFilter::<Credential>::new_from_org_id(&admin.organization_id);
        service.get_all(filter).await.unwrap().len()
    };
    let before = count().await;
    for (field, value) in [
        ("assigned_site_ids", json!([other_site])),
        ("host_assignments", json!([whole_host(other_host)])),
    ] {
        let mut refused = new.clone();
        refused[field] = value;
        let (status, body) = admin.send(Method::POST, "", Some(&refused)).await;
        assert_eq!(status, 403, "{field}: {body}");
        let batch = json!([new, refused]);
        let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
        assert_eq!(status, 403, "{field}: {body}");
    }
    assert_eq!(count().await, before);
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
    let service = &state.services.credential_service;
    let count = async || {
        let filter = StorableFilter::<Credential>::new_from_org_id(&admin.organization_id);
        service.get_all(filter).await.unwrap().len()
    };
    let before = count().await;

    let site: fn(Uuid) -> Value = |id| json!([id]);
    let host: fn(Uuid) -> Value = |id| json!([whole_host(id)]);
    let login: fn(Uuid) -> Value = |id| json!(id);
    for (field, value, foreign) in [
        ("assigned_site_ids", site, admin.other.0),
        ("assigned_site_ids", site, theirs.site.id),
        ("host_assignments", host, admin.other.1),
        ("host_assignments", host, their_host),
        ("login_credential_id", login, their_credential),
    ] {
        let mut answers = Vec::new();
        for id in [foreign, Uuid::new_v4()] {
            let mut refused = new.clone();
            refused[field] = value(id);
            let batch = json!([new, refused]);
            let (status, body) = admin.send(Method::POST, "/bulk", Some(&batch)).await;
            assert!((400..500).contains(&status), "{field}: {body}");
            answers.push((status, body.to_string().replace(&id.to_string(), "{id}")));
        }
        assert_eq!(answers[0], answers[1], "{field}");
    }
    assert_eq!(count().await, before);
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
    let [on_host, other] = ids[..] else {
        panic!("two credentials");
    };
    assign(&state, on_host, &[], &[admin.own.1]).await;

    for (saved, body_id, expected) in [
        (on_host, Uuid::nil(), 200),
        (on_host, other, 200),
        (other, on_host, 400),
    ] {
        let mut credential = admin.read(saved).await;
        credential["host_assignments"] = json!([whole_host(admin.own.1)]);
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
    let (own_site, own_host) = admin.own;
    let stored = stored_credential(&state, admin.organization_id).await.id;
    let before = admin.read(stored).await;
    let service = &state.services.credential_service;
    let count = async || {
        let filter = StorableFilter::<Credential>::new_from_org_id(&admin.organization_id);
        service.get_all(filter).await.unwrap().len()
    };
    let created = count().await;
    for (field, value) in [
        ("assigned_site_ids", json!([own_site, own_site])),
        (
            "host_assignments",
            json!([own_host, own_host].map(whole_host)),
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
        assert_eq!(count().await, created, "{field}");
    }
}

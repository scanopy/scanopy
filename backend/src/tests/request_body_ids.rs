//! Requests whose body names a record, through the real router. A record the caller can't access
//! answers exactly as one that doesn't exist.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU8, Ordering};

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve, set_user_access, user_key_of};
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{
    Tenant, serve_as_daemon, stored_daemon, stored_site, stored_user, tenant,
};
use super::{host, ip_address, subnet};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::config::AppState;
use crate::server::credentials::r#impl::base::{Credential, CredentialBase};
use crate::server::credentials::r#impl::types::{
    CredentialHostAssignment, CredentialTypeDiscriminants,
};
use crate::server::shared::services::traits::CrudService;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const ROLES: [UserOrgPermissions; 3] = [
    UserOrgPermissions::Viewer,
    UserOrgPermissions::Member,
    UserOrgPermissions::Admin,
];

/// An answer with the id the request named taken out, so two answers compare equal when they
/// differ only in the id the caller sent.
fn without(id: Uuid, (status, body): (u16, Value)) -> (u16, String) {
    (status, body.to_string().replace(&id.to_string(), "{id}"))
}

/// An API key with `role` on the tenant's site, held by a user of its own.
async fn key_with(state: &AppState, tenant: &Tenant, role: UserOrgPermissions) -> String {
    let email = format!("{}@example.com", Uuid::new_v4());
    let holder = stored_user(state, tenant.org.id, &email).await;
    set_user_access(state, holder.id, UserOrgPermissions::Owner, &[]).await;
    let sites = Some(vec![tenant.site.id]);
    user_key_of(state, holder.id, tenant.org.id, role, sites)
        .await
        .1
}

/// The roles for which the two answers differ.
fn told_apart(answers: Vec<(UserOrgPermissions, (u16, String), (u16, String))>) -> Vec<String> {
    answers
        .into_iter()
        .filter(|(_, foreign, missing)| foreign != missing)
        .map(|(role, foreign, missing)| {
            format!("{role}:\n  foreign {foreign:?}\n  missing {missing:?}")
        })
        .collect()
}

async fn stored_subnet(state: &AppState, site_id: Uuid) -> Uuid {
    let service = &state.services.subnet_service;
    let row = subnet(&site_id);
    let created = service.create(row, AuthenticatedEntity::System).await;
    created.unwrap().id
}

#[tokio::test]
async fn a_new_host_on_a_subnet_out_of_reach_answers_like_a_missing_subnet() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let other = tenant(&state, "other@example.com").await;
    let sibling_site = stored_site(&state, own.org.id).await;
    let out_of_reach = [
        stored_subnet(&state, other.site.id).await,
        stored_subnet(&state, sibling_site.id).await,
    ];
    let own_subnet = stored_subnet(&state, own.site.id).await;
    let addr = serve(&state).await;

    let next_address = AtomicU8::new(20);
    let mut answers = Vec::new();
    for role in ROLES {
        let key = key_with(&state, &own, role).await;
        let create = async |subnet_id: Uuid| {
            let address = Ipv4Addr::new(192, 168, 1, next_address.fetch_add(1, Ordering::Relaxed));
            let body = json!({
                "name": "New host",
                "site_id": own.site.id,
                "tags": [],
                "ip_addresses": [{
                    "id": Uuid::new_v4(),
                    "subnet_id": subnet_id,
                    "ip_address": address,
                }],
            });
            send(addr, Method::POST, "/api/v1/hosts", &key, Some(&body)).await
        };
        for id in out_of_reach {
            let missing = Uuid::new_v4();
            let foreign = without(id, create(id).await);
            answers.push((role, foreign, without(missing, create(missing).await)));
        }
        if role != UserOrgPermissions::Viewer {
            for usable in [own_subnet, Uuid::nil()] {
                let (status, body) = create(usable).await;
                assert_eq!(status, 200, "{role} {usable}: {body}");
            }
        }
    }
    let told_apart = told_apart(answers);
    assert!(told_apart.is_empty(), "{}", told_apart.join("\n"));
}

#[tokio::test]
async fn a_daemons_new_host_lands_on_its_own_site_whatever_subnet_it_names() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let other = tenant(&state, "other@example.com").await;
    let own_subnet = stored_subnet(&state, own.site.id).await;
    let other_subnet = stored_subnet(&state, other.site.id).await;
    let daemon = stored_daemon(&state, &own).await;
    let addr = serve_as_daemon(&state, own.site.id, daemon.id).await;

    let body = json!({
        "name": "New host",
        "site_id": own.site.id,
        "tags": [],
        "ip_addresses": [{
            "id": Uuid::new_v4(),
            "subnet_id": other_subnet,
            "ip_address": "192.168.1.20",
        }],
    });
    let (status, body) = send(addr, Method::POST, "/api/v1/hosts", "daemon", Some(&body)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["site_id"], json!(own.site.id), "{body}");
    let address = &body["data"]["ip_addresses"][0];
    assert_eq!(address["subnet_id"], json!(own_subnet), "{body}");
    let answer = body.to_string();
    for other_id in [other_subnet, other.site.id] {
        assert!(!answer.contains(&other_id.to_string()), "{answer}");
    }
}

#[tokio::test]
async fn a_host_update_checks_only_the_subnets_its_addresses_are_not_already_on() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let sibling_site = stored_site(&state, own.org.id).await;
    let system = || AuthenticatedEntity::System;
    let services = &state.services;
    let row = host(&own.site.id);
    let stored = services.host_service.create(row, system()).await.unwrap();
    let held = stored_subnet(&state, sibling_site.id).await;
    let mut address = ip_address(&own.site.id, &held);
    address.base.host_id = stored.id;
    let address = services
        .ip_address_service
        .create(address, system())
        .await
        .unwrap();
    let addr = serve(&state).await;
    let key = key_with(&state, &own, UserOrgPermissions::Member).await;

    let save = async |subnet_id: Uuid| {
        let body = json!({
            "id": stored.id,
            "name": "renamed",
            "tags": [],
            "ip_addresses": [{
                "id": address.id,
                "subnet_id": subnet_id,
                "ip_address": address.base.ip_address,
            }],
        });
        let path = format!("/api/v1/hosts/{}", stored.id);
        send(addr, Method::PUT, &path, &key, Some(&body)).await
    };
    let (status, body) = save(held).await;
    assert_eq!(status, 200, "{body}");
    let out_of_reach = stored_subnet(&state, stored_site(&state, own.org.id).await.id).await;
    let missing = Uuid::new_v4();
    let refused = without(out_of_reach, save(out_of_reach).await);
    assert_eq!(refused.0, 403, "{}", refused.1);
    assert_eq!(refused, without(missing, save(missing).await));
}

#[tokio::test]
async fn a_credential_for_another_organization_answers_like_one_for_a_missing_organization() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let other = tenant(&state, "other@example.com").await;
    let services = &state.services;
    let foreign_host = services
        .host_service
        .create(host(&other.site.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let on_foreign_host = |organization_id: Uuid, name: &str| {
        Credential::new(CredentialBase {
            organization_id,
            name: name.to_string(),
            credential_type: CredentialTypeDiscriminants::DockerProxy.to_credential_type(),
            host_assignments: vec![CredentialHostAssignment {
                host_id: foreign_host.id,
                ip_address_ids: None,
            }],
            ..CredentialBase::default()
        })
    };
    let stored = services
        .credential_service
        .create(
            on_foreign_host(other.org.id, "Stored credential"),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    services
        .credential_service
        .set_credential_host_assignments(&stored.id, &stored.base.host_assignments)
        .await
        .unwrap();
    let addr = serve(&state).await;

    let mut answers = Vec::new();
    for role in ROLES {
        let key = key_with(&state, &own, role).await;
        let create = async |organization_id: Uuid| {
            let body = json!(on_foreign_host(organization_id, "New credential"));
            let path = "/api/v1/credentials";
            let answer = send(addr, Method::POST, path, &key, Some(&body)).await;
            without(organization_id, answer)
        };
        answers.push((
            role,
            create(other.org.id).await,
            create(Uuid::new_v4()).await,
        ));
    }
    let told_apart = told_apart(answers);
    assert!(told_apart.is_empty(), "{}", told_apart.join("\n"));
}

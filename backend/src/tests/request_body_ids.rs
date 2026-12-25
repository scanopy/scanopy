//! Requests whose body names a record, through the real router. A record the caller can't access
//! answers exactly as one that doesn't exist.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU8, Ordering};

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve, set_user_access, user_key_of};
use super::record_access::{ID, Record};
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{
    Tenant, serve_as_daemon, stored_daemon, stored_site, stored_user, tenant,
};
use super::{dependency, host, ip_address, port, service, subnet};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::bindings::r#impl::base::{Binding, BindingBase, BindingType};
use crate::server::config::AppState;
use crate::server::credentials::r#impl::base::{Credential, CredentialBase};
use crate::server::credentials::r#impl::types::{
    CredentialHostAssignment, CredentialTypeDiscriminants,
};
use crate::server::interfaces::r#impl::base::{Interface, InterfaceBase};
use crate::server::ports::r#impl::base::{Port, PortBase, PortType};
use crate::server::shared::clock;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Storable;
use crate::server::tags::r#impl::base::{Tag, TagBase};
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const ROLES: [UserOrgPermissions; 3] = [
    UserOrgPermissions::Viewer,
    UserOrgPermissions::Member,
    UserOrgPermissions::Admin,
];

/// A status with its body as text.
type Answer = (u16, String);

/// An answer with the id the request named taken out, so two answers compare equal when they
/// differ only in the id the caller sent.
fn without(id: Uuid, (status, body): (u16, Value)) -> Answer {
    (status, body.to_string().replace(&id.to_string(), ID))
}

/// An API key with `role` on the tenant's site, held by a user of its own.
pub(super) async fn key_with(
    state: &AppState,
    tenant: &Tenant,
    role: UserOrgPermissions,
) -> String {
    let email = format!("{}@example.com", Uuid::new_v4());
    let holder = stored_user(state, tenant.org.id, &email).await;
    set_user_access(state, holder.id, UserOrgPermissions::Owner, &[]).await;
    let sites = Some(vec![tenant.site.id]);
    user_key_of(state, holder.id, tenant.org.id, role, sites)
        .await
        .1
}

/// The roles for which the two answers differ.
fn told_apart(answers: Vec<(UserOrgPermissions, Answer, Answer)>) -> Vec<String> {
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
    // A snapshot's copy of a subnet isn't one an address can be on.
    let mut copy = subnet(&own.site.id);
    copy.valid_to = Some(clock::now());
    let copy = services.subnet_service.create(copy, system()).await;
    let copy = copy.unwrap().id;
    let stored_copy = services.subnet_service.get_by_id(&copy).await.unwrap();
    assert!(!stored_copy.unwrap().is_live_row());
    assert_eq!(refused, without(copy, save(copy).await));
    // Only a new host leaves the choice to the server. The refusal comes before anything is saved.
    let nil = Uuid::nil();
    assert_eq!(refused, without(nil, save(nil).await));
    let kept = services.ip_address_service.get_for_host(&stored.id).await;
    assert_eq!(kept.unwrap()[0].base.subnet_id, held);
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

/// Rows of one site.
async fn rows_on(state: &AppState, site_id: Uuid, organization_id: Uuid) -> HashMap<Record, Uuid> {
    let services = &state.services;
    let system = || AuthenticatedEntity::System;
    let owner = services
        .host_service
        .create(host(&site_id), system())
        .await
        .unwrap();
    let subnet_id = stored_subnet(state, site_id).await;
    let mut row = ip_address(&site_id, &subnet_id);
    row.base.host_id = owner.id;
    let address = services
        .ip_address_service
        .create(row, system())
        .await
        .unwrap();
    let stored_service = services
        .service_service
        .create(service(&site_id, &owner.id), system())
        .await
        .unwrap();
    let ip_address_id = address.id;
    let binding = services
        .binding_service
        .create(
            Binding::new(BindingBase::new(
                stored_service.id,
                site_id,
                BindingType::IPAddress { ip_address_id },
            )),
            system(),
        )
        .await
        .unwrap();
    let tag = services
        .tag_service
        .create(
            Tag::new(TagBase {
                name: format!("tag {site_id}"),
                organization_id,
                ..Default::default()
            }),
            system(),
        )
        .await
        .unwrap();
    HashMap::from([
        (Record::Host, owner.id),
        (Record::Subnet, subnet_id),
        (Record::IpAddress, ip_address_id),
        (Record::Service, stored_service.id),
        (Record::Binding, binding.id),
        (Record::Tag, tag.id),
    ])
}

#[tokio::test]
async fn an_id_out_of_reach_in_a_body_answers_like_a_missing_one() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let other = tenant(&state, "other@example.com").await;
    let sibling = stored_site(&state, own.org.id).await;
    let mine = rows_on(&state, own.site.id, own.org.id).await;
    let elsewhere = [
        (sibling.id, rows_on(&state, sibling.id, own.org.id).await),
        (
            other.site.id,
            rows_on(&state, other.site.id, other.org.id).await,
        ),
    ];
    let services = &state.services;
    let system = || AuthenticatedEntity::System;
    let (host_id, site_id) = (mine[&Record::Host], own.site.id);

    let saved_service = services
        .service_service
        .get_by_id(&mine[&Record::Service])
        .await;
    let mut saved_service = json!(saved_service.unwrap().unwrap());
    saved_service["host_id"] = json!(ID);
    let saved_address = services
        .ip_address_service
        .get_by_id(&mine[&Record::IpAddress])
        .await;
    let saved_address = json!(saved_address.unwrap().unwrap());
    let address = |key: &str, id: &str, ip: &str, position: i32| {
        let mut body = saved_address.clone();
        body[key] = json!(id);
        body["ip_address"] = json!(ip);
        body["position"] = json!(position);
        body
    };
    let new_address = |key: &str, ip: &str| {
        let mut body = address(key, ID, ip, 0);
        body["id"] = json!(Uuid::new_v4());
        body
    };
    let own_port = services
        .port_service
        .create(port(&site_id, &host_id), system())
        .await
        .unwrap();
    let mut saved_port = json!(own_port);
    saved_port["host_id"] = json!(ID);
    let mut new_port = json!(Port::new(PortBase::new(
        host_id,
        site_id,
        PortType::new_tcp(8443)
    )));
    new_port["host_id"] = json!(ID);
    let new_interface = |if_index: i32| {
        Interface::new(InterfaceBase {
            host_id,
            site_id,
            if_index: Some(if_index),
            ..Default::default()
        })
    };
    let own_interface = services
        .interface_service
        .create(new_interface(1), system())
        .await
        .unwrap();
    let own_dependency = services
        .dependency_service
        .create(dependency(&site_id), system())
        .await
        .unwrap();
    let members = |members: Value| {
        let mut body = json!(own_dependency);
        body["members"] = members;
        body
    };
    let of_services = members(json!({ "type": "Services", "service_ids": [ID] }));
    let of_bindings = members(json!({ "type": "Bindings", "binding_ids": [ID] }));

    let (post, put) = (Method::POST, Method::PUT);
    let path = |collection: &str, id: Uuid| format!("/api/v1/{collection}/{id}");
    let create = |collection: &str| format!("/api/v1/{collection}");
    let a_dependency = path("dependencies", own_dependency.id);
    let an_address = path("ip-addresses", mine[&Record::IpAddress]);
    let an_interface = path("interfaces", own_interface.id);
    let on_host =
        |if_index: i32| json!({ "host_id": ID, "site_id": site_id, "if_index": if_index });
    let on_address = |host_id: &str, if_index: i32| json!({ "host_id": host_id, "site_id": site_id, "if_index": if_index, "ip_address_id": ID });
    let own_host = host_id.to_string();
    let requests: Vec<(Record, Method, String, Value)> = vec![
        (
            Record::Service,
            post.clone(),
            create("dependencies"),
            of_services.clone(),
        ),
        (
            Record::Binding,
            post.clone(),
            create("dependencies"),
            of_bindings.clone(),
        ),
        (
            Record::Service,
            put.clone(),
            a_dependency.clone(),
            of_services,
        ),
        (Record::Binding, put.clone(), a_dependency, of_bindings),
        (
            Record::Host,
            put.clone(),
            path("services", mine[&Record::Service]),
            saved_service,
        ),
        (Record::Host, post.clone(), create("ports"), new_port),
        (
            Record::Host,
            put.clone(),
            path("ports", own_port.id),
            saved_port,
        ),
        (Record::Host, post.clone(), create("interfaces"), on_host(2)),
        (Record::Host, put.clone(), an_interface.clone(), on_host(1)),
        (
            Record::IpAddress,
            post.clone(),
            create("interfaces"),
            on_address(&own_host, 3),
        ),
        (
            Record::IpAddress,
            put.clone(),
            an_interface,
            on_address(&own_host, 1),
        ),
        (
            Record::Host,
            post.clone(),
            create("ip-addresses"),
            new_address("host_id", "192.168.1.151"),
        ),
        (
            Record::Subnet,
            post.clone(),
            create("ip-addresses"),
            new_address("subnet_id", "192.168.1.152"),
        ),
        (
            Record::Host,
            put.clone(),
            an_address.clone(),
            address("host_id", ID, "192.168.1.100", 0),
        ),
        (
            Record::Subnet,
            put.clone(),
            an_address.clone(),
            address("subnet_id", ID, "192.168.1.100", 0),
        ),
        (
            Record::Tag,
            post,
            create("tags/assign/bulk-add"),
            json!({ "entity_type": "Host", "entity_ids": [host_id], "tag_id": ID }),
        ),
        (
            Record::Tag,
            put.clone(),
            create("tags/assign"),
            json!({ "entity_type": "Host", "entity_id": host_id, "tag_ids": [ID] }),
        ),
    ];
    // Answered by a check on the named row's own values, once the row is known to be in reach.
    let mut refused = requests.clone();
    refused.push((
        Record::Subnet,
        put.clone(),
        an_address.clone(),
        address("subnet_id", ID, "10.0.0.9", 0),
    ));
    refused.push((
        Record::Host,
        put,
        an_address,
        address("host_id", ID, "192.168.1.100", 7),
    ));

    let addr = serve(&state).await;
    let key = key_with(&state, &own, UserOrgPermissions::Member).await;
    let ask = async |method: &Method, path: &str, body: &Value, id: Uuid, body_site: Uuid| {
        let mut body = body.clone();
        if body.get("site_id").is_some() {
            body["site_id"] = json!(body_site);
        }
        if *method == Method::POST && body.get("id").is_some() {
            body["id"] = json!(Uuid::new_v4());
        }
        let body = body.to_string().replace(ID, &id.to_string());
        let body: Value = serde_json::from_str(&body).unwrap();
        without(
            id,
            send(addr, method.clone(), path, &key, Some(&body)).await,
        )
    };

    let mut told_apart = Vec::new();
    for (row, method, path, body) in &refused {
        for (elsewhere_site, rows) in &elsewhere {
            // A tag belongs to the organization, so the other site's is in reach.
            if *row == Record::Tag && *elsewhere_site == sibling.id {
                continue;
            }
            for body_site in [site_id, *elsewhere_site] {
                let foreign = ask(method, path, body, rows[row], body_site).await;
                let missing = ask(method, path, body, Uuid::new_v4(), body_site).await;
                if foreign != missing || foreign.0 >= 500 || foreign.0 < 400 {
                    told_apart.push(format!(
                        "{method} {path} {row:?}:\n  foreign {foreign:?}\n  missing {missing:?}"
                    ));
                }
            }
        }
    }
    let mut unusable = Vec::new();
    for (row, method, path, body) in &requests {
        let (status, answer) = ask(method, path, body, mine[row], site_id).await;
        if status != 200 {
            unusable.push(format!("{method} {path} {row:?}: {status} {answer}"));
        }
    }
    assert!(told_apart.is_empty(), "{}", told_apart.join("\n"));
    assert!(
        unusable.is_empty(),
        "own rows refused:\n{}",
        unusable.join("\n")
    );
}

#[tokio::test]
async fn a_deleted_tag_stays_through_a_save_and_cannot_be_assigned() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let mine = rows_on(&state, own.site.id, own.org.id).await;
    let (host_id, service_id) = (mine[&Record::Host], mine[&Record::Service]);
    let tag_id = mine[&Record::Tag];
    let send = async |method: Method, path: &str, body: Value| {
        let path = format!("/api/v1/{path}");
        send(own.addr, method, &path, "session", Some(&body)).await
    };
    let assign = json!({ "entity_type": "Service", "entity_id": service_id, "tag_ids": [tag_id] });
    let (status, body) = send(Method::PUT, "tags/assign", assign).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = send(Method::DELETE, &format!("tags/{tag_id}"), Value::Null).await;
    assert_eq!(status, 200, "{body}");

    let unchanged = json!({
        "id": host_id,
        "name": "renamed",
        "tags": [],
        "services": [{ "id": service_id, "name": "Service", "tags": [tag_id] }],
    });
    let mut on_another = unchanged.clone();
    let host = format!("hosts/{host_id}");
    let (status, body) = send(Method::PUT, &host, unchanged).await;
    assert_eq!(status, 200, "{body}");
    let held = async || {
        let service = state.services.service_service.get_by_id(&service_id).await;
        service.unwrap().unwrap().base.tags
    };
    assert_eq!(held().await, [tag_id]);

    on_another["name"] = json!("not saved");
    let another = json!({ "id": Uuid::new_v4(), "name": "Another", "tags": [tag_id] });
    on_another["services"].as_array_mut().unwrap().push(another);
    let (status, body) = send(Method::PUT, &host, on_another).await;
    assert_eq!(status, 403, "{body}");
    let stored = state.services.host_service.get_by_id(&host_id).await;
    assert_eq!(stored.unwrap().unwrap().base.name.to_string(), "renamed");
    assert_eq!(held().await, [tag_id]);

    let add = async |tag_id: Uuid| {
        let body = json!({ "entity_type": "Host", "entity_ids": [host_id], "tag_id": tag_id });
        without(
            tag_id,
            send(Method::POST, "tags/assign/bulk-add", body).await,
        )
    };
    let set = async |tag_id: Uuid| {
        let body = json!({ "entity_type": "Host", "entity_id": host_id, "tag_ids": [tag_id] });
        without(tag_id, send(Method::PUT, "tags/assign", body).await)
    };
    let missing = Uuid::new_v4();
    assert_eq!(add(tag_id).await, add(missing).await);
    assert_eq!(set(tag_id).await, set(missing).await);
}

#[tokio::test]
async fn a_row_cannot_move_to_another_site_without_its_host() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let second = stored_site(&state, own.org.id).await;
    let mine = rows_on(&state, own.site.id, own.org.id).await;
    let row = port(&own.site.id, &mine[&Record::Host]);
    let service = &state.services.port_service;
    let stored = service.create(row, AuthenticatedEntity::System).await;
    let stored = stored.unwrap();
    let addr = serve(&state).await;
    let sites = Some(vec![own.site.id, second.id]);
    let role = UserOrgPermissions::Member;
    let holder = stored_user(&state, own.org.id, "second@example.com").await;
    set_user_access(&state, holder.id, UserOrgPermissions::Owner, &[]).await;
    let (_, key) = user_key_of(&state, holder.id, own.org.id, role, sites).await;

    let mut body = json!(stored);
    body["site_id"] = json!(second.id);
    let path = format!("/api/v1/ports/{}", stored.id);
    let (status, answer) = send(addr, Method::PUT, &path, &key, Some(&body)).await;
    assert_eq!(status, 400, "{answer}");
}

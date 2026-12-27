//! Saving an entity's tags checks only the tags it doesn't already hold against their group's
//! scope. An application tag left on a subnet from before the Application group was limited to
//! hosts and services stays through later saves, and can't be given to another subnet.

use reqwest::Method;
use serde_json::json;
use uuid::Uuid;

use super::api_key_site_access::{send, serve};
use super::request_body_ids::key_with;
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::tenant;
use super::{host, organization, site, subnet, test_services};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    credentials::r#impl::base::{Credential, CredentialBase},
    shared::{
        entities::EntityDiscriminants,
        services::traits::CrudService,
        storage::traits::{Storable, Storage},
    },
    tags::{
        entity_tags::{EntityTag, EntityTagBase},
        groups::base::{TagGroup, TagGroupBase, TagGroupType},
        r#impl::base::{Tag, TagBase},
    },
    users::r#impl::permissions::UserOrgPermissions,
};

#[tokio::test]
async fn a_held_out_of_scope_tag_survives_a_save_but_cannot_be_added() {
    let (storage, services, _container) = test_services().await;

    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = site(&org.id);
    storage.sites.create(&s).await.unwrap();
    let legacy = subnet(&s.id);
    storage.subnets.create(&legacy).await.unwrap();
    let fresh = subnet(&s.id);
    storage.subnets.create(&fresh).await.unwrap();

    let now = crate::server::shared::clock::now();
    let group = TagGroup {
        id: Uuid::new_v4(),
        created_at: now,
        updated_at: now,
        base: TagGroupBase::new(org.id, "Application".into(), TagGroupType::Application),
    };
    storage.tag_groups.create(&group).await.unwrap();
    let app_tag = Tag {
        id: Uuid::new_v4(),
        base: TagBase {
            name: "Monitoring".to_string(),
            organization_id: org.id,
            tag_group_id: Some(group.id),
            ..Default::default()
        },
        ..Default::default()
    };
    storage.tags.create(&app_tag).await.unwrap();

    // Written straight to storage, as the v0.18.0 migration left it.
    services
        .entity_tag_service
        .create_many(&[EntityTag::new(EntityTagBase::new(
            legacy.id,
            EntityDiscriminants::Subnet,
            app_tag.id,
        ))])
        .await
        .unwrap();

    services
        .entity_tag_service
        .set_tags(
            legacy.id,
            EntityDiscriminants::Subnet,
            vec![app_tag.id],
            org.id,
        )
        .await
        .expect("a tag the subnet already holds must not block saving it");

    let refused = services
        .entity_tag_service
        .set_tags(
            fresh.id,
            EntityDiscriminants::Subnet,
            vec![app_tag.id],
            org.id,
        )
        .await;
    assert!(
        refused.is_err(),
        "an application tag must not be newly applied to a subnet"
    );
}

/// A Client tag names the client a site serves, so a site takes it and a host doesn't.
#[tokio::test]
async fn a_client_tag_applies_to_a_site_and_not_a_host() {
    let (storage, services, _container) = test_services().await;

    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = site(&org.id);
    storage.sites.create(&s).await.unwrap();
    let h = host(&s.id);
    storage.hosts.create(&h).await.unwrap();

    let now = crate::server::shared::clock::now();
    let group = TagGroup {
        id: Uuid::new_v4(),
        created_at: now,
        updated_at: now,
        base: TagGroupBase::new(org.id, "Client".into(), TagGroupType::Client),
    };
    storage.tag_groups.create(&group).await.unwrap();
    let client = Tag {
        id: Uuid::new_v4(),
        base: TagBase {
            name: "Northwind Logistics".to_string(),
            organization_id: org.id,
            tag_group_id: Some(group.id),
            ..Default::default()
        },
        ..Default::default()
    };
    storage.tags.create(&client).await.unwrap();

    services
        .entity_tag_service
        .set_tags(s.id, EntityDiscriminants::Site, vec![client.id], org.id)
        .await
        .expect("a site takes a Client tag");
    let refused = services
        .entity_tag_service
        .set_tags(h.id, EntityDiscriminants::Host, vec![client.id], org.id)
        .await;
    assert!(
        refused.is_err(),
        "a Client tag must not be applied to a host"
    );
}

#[tokio::test]
async fn a_bulk_add_skips_a_host_that_already_has_the_tag() {
    let (storage, services, _container) = test_services().await;

    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = site(&org.id);
    storage.sites.create(&s).await.unwrap();
    let (tagged, untagged) = (host(&s.id), host(&s.id));
    storage.hosts.create(&tagged).await.unwrap();
    storage.hosts.create(&untagged).await.unwrap();
    let tag = Tag::new(TagBase {
        name: "Lab".to_string(),
        organization_id: org.id,
        ..Default::default()
    });
    storage.tags.create(&tag).await.unwrap();

    let tags = &services.entity_tag_service;
    tags.add_tag(tagged.id, EntityDiscriminants::Host, tag.id, org.id)
        .await
        .unwrap();
    let added = tags
        .bulk_add_tag(
            &[tagged.id, untagged.id],
            EntityDiscriminants::Host,
            tag.id,
            org.id,
        )
        .await
        .expect("the host that has the tag is skipped");
    assert_eq!(added, 1);

    for host_id in [tagged.id, untagged.id] {
        let held = tags
            .get_tags(&host_id, &EntityDiscriminants::Host)
            .await
            .unwrap();
        assert_eq!(held, vec![tag.id]);
    }
}

/// Over the API, because the credential is stored before its tags: a refusal would leave it behind.
#[tokio::test]
async fn a_tag_named_twice_is_held_once() {
    let (state, _container) = cloud_test_state().await;
    let tenant = tenant(&state, "a@example.com").await;
    let key = key_with(&state, &tenant, UserOrgPermissions::Admin).await;
    let addr = serve(&state).await;
    let tag = Tag::new(TagBase {
        name: "Lab".to_string(),
        organization_id: tenant.org.id,
        ..Default::default()
    });
    let tags = &state.services.tag_service;
    let tag = tags.create(tag, AuthenticatedEntity::System).await.unwrap();

    let credential = Credential::new(CredentialBase {
        organization_id: tenant.org.id,
        tags: vec![tag.id, tag.id],
        ..Default::default()
    });
    let body = serde_json::to_value(credential).unwrap();
    let path = "/api/v1/credentials";
    let (status, answer) = send(addr, Method::POST, path, &key, Some(&body)).await;
    assert_eq!(status, 200, "{answer}");

    let path = format!("{path}/{}", answer["data"]["id"].as_str().unwrap());
    let (_, stored) = send(addr, Method::GET, &path, &key, None).await;
    assert_eq!(stored["data"]["tags"], json!([tag.id]));
}

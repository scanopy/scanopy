//! Saving an entity's tags checks only the tags it doesn't already hold against their group's
//! scope. An application tag left on a subnet from before the Application group was limited to
//! hosts and services stays through later saves, and can't be given to another subnet.

use uuid::Uuid;

use super::{host, organization, site, subnet, test_services};
use crate::server::{
    shared::{entities::EntityDiscriminants, storage::traits::Storage},
    tags::{
        entity_tags::{EntityTag, EntityTagBase},
        groups::base::{TagGroup, TagGroupBase, TagGroupType},
        r#impl::base::{Tag, TagBase},
    },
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

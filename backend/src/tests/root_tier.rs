//! A Network Tier group's root tier stays on one of its live tags: the first tag of an empty
//! group takes it, deleting the root tag hands it to the group's first remaining tag, an empty
//! group has none, and a request can't point it at a tag outside the group.

use uuid::Uuid;

use super::{organization, test_services};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    shared::{
        events::types::{DeletionReason, UpdateReason},
        services::{factory::ServiceFactory, traits::CrudService},
        storage::traits::{Storable, Storage},
    },
    tags::{
        groups::base::{TagGroupType, TagGroupTypeDiscriminants},
        r#impl::base::{Tag, TagBase},
    },
};

async fn root_tier(services: &ServiceFactory, group_id: Uuid) -> Option<Uuid> {
    let group = services
        .tag_group_service
        .get_by_id(&group_id)
        .await
        .unwrap()
        .unwrap();
    match group.base.group_type {
        TagGroupType::NetworkTier { root_tier_tag_id } => root_tier_tag_id,
        _ => panic!("not a Network Tier group"),
    }
}

async fn add_tier(services: &ServiceFactory, org_id: Uuid, group_id: Uuid, name: &str) -> Uuid {
    services
        .tag_service
        .create(
            Tag::new(TagBase {
                name: name.to_string(),
                organization_id: org_id,
                tag_group_id: Some(group_id),
                ..Default::default()
            }),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn the_root_tier_follows_the_group_s_tags() {
    let (storage, services, _db) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    services
        .tag_group_service
        .seed_groups(org.id, &[], AuthenticatedEntity::System)
        .await
        .unwrap();
    let group = services
        .tag_group_service
        .system_group(&org.id, TagGroupTypeDiscriminants::NetworkTier)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, None);

    // The first tag of an empty group becomes its root; later ones don't take it.
    let wan = add_tier(&services, org.id, group.id, "WAN edge").await;
    let core = add_tier(&services, org.id, group.id, "Core").await;
    let access = add_tier(&services, org.id, group.id, "Access").await;
    assert_eq!(root_tier(&services, group.id).await, Some(wan));

    // A person moves it to Core; a tag outside the group is refused.
    let mut current = services
        .tag_group_service
        .get_by_id(&group.id)
        .await
        .unwrap()
        .unwrap();
    current.base.group_type = TagGroupType::NetworkTier {
        root_tier_tag_id: Some(Uuid::new_v4()),
    };
    assert!(
        services
            .tag_group_service
            .update(
                &mut current.clone(),
                AuthenticatedEntity::System,
                UpdateReason::EntityRequested
            )
            .await
            .is_err()
    );
    current.base.group_type = TagGroupType::NetworkTier {
        root_tier_tag_id: Some(core),
    };
    services
        .tag_group_service
        .update(
            &mut current.clone(),
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, Some(core));

    // An update that leaves the marker out keeps it.
    current.base.group_type = TagGroupType::NetworkTier {
        root_tier_tag_id: None,
    };
    current.base.description = Some("Edited".to_string());
    services
        .tag_group_service
        .update(
            &mut current,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, Some(core));

    // Deleting the root tag hands it to the first remaining tag.
    services
        .tag_service
        .delete(
            &core,
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, Some(wan));

    // Bulk delete removes the rows; the marker moves on, then clears with the last tag.
    services
        .tag_service
        .delete_many(
            &[wan],
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, Some(access));
    services
        .tag_service
        .delete_many(
            &[access],
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();
    assert_eq!(root_tier(&services, group.id).await, None);
}

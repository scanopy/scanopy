//! Free-text search of a site's topology. Matches the same searchable fields global search does
//! (`EntityField::searchable`), on the entity set the topology draws: the site's rows live or as of
//! a snapshot, and the organization's tags.

use anyhow::Error;
use uuid::Uuid;

use super::main::{TopologyService, apply_snapshot};
use crate::server::{
    shared::{
        entities::{ChangeTriggersTopologyStaleness, Entity as EntityEnum},
        services::traits::CrudService,
        storage::{
            filter::{RowScope, StorableFilter},
            traits::Entity,
        },
    },
    tags::r#impl::base::Tag,
    topology::types::api::{TopologySearchGroup, TopologySearchMatches},
};

impl TopologyService {
    /// The entities on `site_id`'s topology matching `query`, as of `snapshot_id` when set.
    pub async fn search(
        &self,
        site_id: Uuid,
        organization_id: Uuid,
        snapshot_id: Option<Uuid>,
        query: &str,
    ) -> Result<TopologySearchMatches, Error> {
        let mut groups = Vec::new();
        let site = &[site_id];

        push(
            &mut groups,
            site_matches(
                &*self.host_service,
                StorableFilter::new_from_site_ids(site),
                snapshot_id,
                query,
            )
            .await?,
        );
        push(
            &mut groups,
            site_matches(
                &*self.service_service,
                StorableFilter::new_from_site_ids(site),
                snapshot_id,
                query,
            )
            .await?,
        );
        push(
            &mut groups,
            site_matches(
                &*self.subnet_service,
                StorableFilter::new_from_site_ids(site),
                snapshot_id,
                query,
            )
            .await?,
        );
        push(
            &mut groups,
            site_matches(
                &*self.vlan_service,
                StorableFilter::new_from_uuid_column("site_id", &site_id),
                snapshot_id,
                query,
            )
            .await?,
        );
        push(
            &mut groups,
            site_matches(
                &*self.ip_address_service,
                StorableFilter::new_from_site_ids(site),
                snapshot_id,
                query,
            )
            .await?,
        );
        push(
            &mut groups,
            site_matches(
                &*self.interface_service,
                StorableFilter::new_from_site_ids(site),
                snapshot_id,
                query,
            )
            .await?,
        );

        // Tags are the organization's live definitions in a snapshot too (`get_entity_tags`).
        let tags = self
            .tag_service
            .get_all(
                StorableFilter::<Tag>::new_from_org_id(&organization_id)
                    .live()
                    .text_search(query),
            )
            .await?;
        push(&mut groups, group(tags));

        Ok(TopologySearchMatches { groups })
    }
}

/// `filter`'s rows matching `query`, live or as of `snapshot_id`.
async fn site_matches<T, S>(
    service: &S,
    filter: StorableFilter<T>,
    snapshot_id: Option<Uuid>,
    query: &str,
) -> Result<TopologySearchGroup, Error>
where
    T: Entity + Into<EntityEnum> + Default + std::fmt::Display + ChangeTriggersTopologyStaleness<T>,
    S: CrudService<T> + Sync + ?Sized,
{
    let scope = match snapshot_id {
        Some(_) => RowScope::Snapshot,
        None => RowScope::Live,
    };
    let rows = service
        .get_all(apply_snapshot(filter, snapshot_id).text_search_in(query, scope))
        .await?;
    Ok(group(rows))
}

fn group<T: Entity>(rows: Vec<T>) -> TopologySearchGroup {
    TopologySearchGroup {
        entity_type: T::ENTITY_TYPE,
        ids: rows.iter().map(Entity::id).collect(),
    }
}

fn push(groups: &mut Vec<TopologySearchGroup>, group: TopologySearchGroup) {
    if !group.ids.is_empty() {
        groups.push(group);
    }
}

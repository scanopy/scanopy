//! Each host's row in its site's tiered L2 map, for the host list and its CSV export.
//!
//! `topology::service::tiers::host_tiers` places only hosts with a neighbor link, from the links
//! themselves. So a site's tiers need its live neighbor rows, the interfaces those rows name and
//! those interfaces' hosts, read by id, not the whole site. A site with no neighbor rows costs one
//! read. The topology computes the same rows from its own filtered hosts; this is the unfiltered
//! site.
use super::*;
use crate::server::interface_neighbors::r#impl::base::Neighbor;
use crate::server::shared::services::traits::CrudService;
use crate::server::topology::{
    service::tiers::{TierInputs, host_tiers},
    types::{
        api::{TopologyHost, TopologyInterface},
        tiers::HostTier,
    },
};

impl HostService {
    /// Fill each response's `network_tier`, `upstream_host_id` and `root_bridge_host_id`. An as-of
    /// read gets none: its sites' links are read live.
    pub(crate) async fn place_in_tiers(
        &self,
        responses: &mut [HostResponse],
        at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        if at.is_some() {
            return Ok(());
        }
        let mut site_ids: Vec<Uuid> = responses.iter().map(|r| r.site_id).collect();
        site_ids.sort();
        site_ids.dedup();
        let tiers = self.site_tiers(&site_ids).await?;
        for response in responses.iter_mut() {
            let tier = tiers.get(&response.id);
            response.network_tier = tier.map(HostTier::network_tier);
            response.upstream_host_id = tier.and_then(|t| t.parent_host_id);
            response.root_bridge_host_id = tier.and_then(HostTier::root_bridge_host_id);
        }
        Ok(())
    }

    /// The tier of every linked host on `site_ids`, keyed by host id.
    pub(crate) async fn site_tiers(&self, site_ids: &[Uuid]) -> Result<HashMap<Uuid, HostTier>> {
        let mut tiers = HashMap::new();
        for site_id in site_ids {
            let neighbours = self
                .interface_neighbor_service
                .resolved_for_site(*site_id, None)
                .await?;
            if neighbours.is_empty() {
                continue;
            }

            let mut interface_ids: Vec<Uuid> = neighbours
                .iter()
                .flat_map(|n| [Some(n.interface_id), n.neighbor.interface_id()])
                .flatten()
                .collect();
            interface_ids.sort();
            interface_ids.dedup();
            let interfaces = self
                .interface_service
                .get_all(StorableFilter::<Interface>::new_from_entity_ids(&interface_ids).live())
                .await?;

            let mut host_ids: Vec<Uuid> = interfaces
                .iter()
                .map(|i| i.base.host_id)
                .chain(neighbours.iter().filter_map(|n| match n.neighbor {
                    Neighbor::Host(id) => Some(id),
                    Neighbor::Interface(_) => None,
                }))
                .collect();
            host_ids.sort();
            host_ids.dedup();
            let mut hosts = self
                .storage()
                .get_all(StorableFilter::<Host>::new_from_entity_ids(&host_ids).live())
                .await?;
            let tags = self
                .entity_tag_service
                .get_tags_map(&host_ids, EntityDiscriminants::Host, None)
                .await?;
            for host in &mut hosts {
                host.base.tags = tags.get(&host.id).cloned().unwrap_or_default();
            }

            let Some(site) = self.site_service.get_by_id(site_id).await? else {
                continue;
            };
            let (network_tier_group_id, tier_tags) = self
                .tag_service
                .network_tier_tags(&site.base.organization_id)
                .await?;

            let hosts = TopologyHost::wrap_all(hosts, &[], &[]);
            let interfaces: Vec<TopologyInterface> = interfaces
                .into_iter()
                .map(TopologyInterface::from)
                .collect();
            tiers.extend(host_tiers(&TierInputs {
                hosts: &hosts,
                interfaces: &interfaces,
                neighbours: &neighbours,
                tags: &tier_tags,
                network_tier_group_id,
            }));
        }
        Ok(tiers)
    }
}

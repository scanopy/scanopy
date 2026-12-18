//! Each host's row in its site's tiered L2 map, for the host list and its CSV export.
//!
//! `topology::service::tiers::host_tiers` places only hosts with a neighbor link, from the links
//! themselves. So the tiers need the sites' live neighbor rows, the interfaces those rows name and
//! those interfaces' hosts, read by id, not whole sites. Sites with no neighbor rows cost one
//! read between them. The topology computes the same rows from its own filtered hosts; this is
//! the unfiltered site.
use super::*;
use crate::server::interface_neighbors::r#impl::base::{InterfaceNeighborRow, Neighbor};
use crate::server::shared::services::traits::CrudService;
use crate::server::topology::{
    service::tiers::{TierInputs, host_tiers},
    types::{
        api::{TopologyHost, TopologyInterface},
        tiers::HostTier,
    },
};
use std::collections::BTreeSet;

/// The hosts at the far end of neighbor rows that name a device, not a port.
fn neighbor_hosts(rows: &[InterfaceNeighborRow]) -> impl Iterator<Item = Uuid> + '_ {
    rows.iter().filter_map(|n| match n.neighbor {
        Neighbor::Host(id) => Some(id),
        Neighbor::Interface(_) => None,
    })
}

/// Every interface neighbor rows name, at either end.
fn named_interfaces(rows: &[InterfaceNeighborRow]) -> BTreeSet<Uuid> {
    rows.iter()
        .flat_map(|n| [Some(n.interface_id), n.neighbor.interface_id()])
        .flatten()
        .collect()
}

impl HostService {
    /// Fill each response's `network_tier_tag_id`, `upstream_host_id` and `root_bridge_host_id`. An as-of
    /// read gets none: its sites' links are read live.
    pub(crate) async fn place_in_tiers(
        &self,
        responses: &mut [HostResponse],
        at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        if at.is_some() {
            return Ok(());
        }
        let tiers = self.site_tiers(responses.iter().map(|r| r.site_id)).await?;
        for response in responses.iter_mut() {
            let tier = tiers.get(&response.id);
            response.network_tier_tag_id = tier.and_then(|t| t.tag_id);
            response.upstream_host_id = tier.and_then(|t| t.parent_host_id);
            response.root_bridge_host_id = tier.and_then(HostTier::root_bridge_host_id);
        }
        Ok(())
    }

    /// The tier of every linked host on `site_ids`, keyed by host id. Each site is placed on its
    /// own, as its map is drawn.
    pub(crate) async fn site_tiers(
        &self,
        site_ids: impl IntoIterator<Item = Uuid>,
    ) -> Result<HashMap<Uuid, HostTier>> {
        let site_ids: Vec<Uuid> = site_ids
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let neighbours = self
            .interface_neighbor_service
            .resolved_for_sites(&site_ids, None)
            .await?;
        let Some(first_site) = site_ids.first().filter(|_| !neighbours.is_empty()) else {
            return Ok(HashMap::new());
        };

        let interface_ids: Vec<Uuid> = named_interfaces(&neighbours).into_iter().collect();
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_entity_ids(&interface_ids).live())
            .await?;
        let host_of: HashMap<Uuid, Uuid> =
            interfaces.iter().map(|i| (i.id, i.base.host_id)).collect();

        let host_ids: Vec<Uuid> = host_of
            .values()
            .copied()
            .chain(neighbor_hosts(&neighbours))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut hosts = self
            .storage()
            .get_all(StorableFilter::<Host>::new_from_entity_ids(&host_ids).live())
            .await?;
        self.bulk_hydrate_tags(&mut hosts, None).await?;

        // The sites share one organization, so one read of its tier tags serves them all.
        let Some(site) = self.site_service.get_by_id(first_site).await? else {
            return Ok(HashMap::new());
        };
        let (network_tier_group_id, tier_tags) = self
            .tag_service
            .network_tier_tags(&site.base.organization_id)
            .await?;

        // Each row belongs to its local interface's site.
        let site_of: HashMap<Uuid, Uuid> =
            interfaces.iter().map(|i| (i.id, i.base.site_id)).collect();
        let mut rows_by_site: HashMap<Uuid, Vec<InterfaceNeighborRow>> = HashMap::new();
        for row in neighbours {
            if let Some(site_id) = site_of.get(&row.interface_id) {
                rows_by_site.entry(*site_id).or_default().push(row);
            }
        }

        let hosts = TopologyHost::wrap_all(hosts, &[], &[]);
        let interfaces: Vec<TopologyInterface> = interfaces
            .into_iter()
            .map(TopologyInterface::from)
            .collect();
        let mut tiers = HashMap::new();
        for rows in rows_by_site.values() {
            let named = named_interfaces(rows);
            let site_interfaces: Vec<TopologyInterface> = interfaces
                .iter()
                .filter(|i| named.contains(&i.interface.id))
                .cloned()
                .collect();
            let site_host_ids: BTreeSet<Uuid> = named
                .iter()
                .filter_map(|id| host_of.get(id).copied())
                .chain(neighbor_hosts(rows))
                .collect();
            let site_hosts: Vec<TopologyHost> = hosts
                .iter()
                .filter(|h| site_host_ids.contains(&h.host.id))
                .cloned()
                .collect();
            tiers.extend(host_tiers(&TierInputs {
                hosts: &site_hosts,
                interfaces: &site_interfaces,
                neighbours: rows,
                tags: &tier_tags,
                network_tier_group_id,
            }));
        }
        Ok(tiers)
    }
}

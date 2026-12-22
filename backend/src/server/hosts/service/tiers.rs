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
use crate::server::tags::groups::base::TagGroupType;
use crate::server::tags::r#impl::base::Tag;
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
        let mut neighbours = self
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
        let mut host_of: HashMap<Uuid, Uuid> =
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
            .get_all(
                StorableFilter::<Host>::new_from_entity_ids(&host_ids)
                    .live()
                    .not_dismissed(),
            )
            .await?;
        // A dismissed host leaves the lists and the map, and its links with it.
        let shown: BTreeSet<Uuid> = hosts.iter().map(|h| h.id).collect();
        host_of.retain(|_, host_id| shown.contains(host_id));
        neighbours.retain(|row| {
            let far = match row.neighbor {
                Neighbor::Host(id) => shown.contains(&id),
                Neighbor::Interface(id) => host_of.contains_key(&id),
            };
            far && host_of.contains_key(&row.interface_id)
        });
        self.bulk_hydrate_tags(&mut hosts, None).await?;

        // The sites share one organization, so one read of its tier tags serves them all.
        let Some(site) = self.site_service.get_by_id(first_site).await? else {
            return Ok(HashMap::new());
        };
        let (network_tier_group_id, tier_tags) = self
            .tag_service
            .system_group_tags(&site.base.organization_id, TagGroupType::NetworkTier)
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

/// The hosts a search or filter finds by network tier, as [`HostService::site_tiers`] places
/// them.
#[derive(Debug, Default)]
pub struct TierMatches {
    /// Hosts whose tier's name contains the search text.
    pub named: Vec<Uuid>,
    /// Hosts in each tier asked for by tag, keyed by the tier's tag.
    pub by_tag: HashMap<Uuid, Vec<Uuid>>,
}

impl TierMatches {
    /// The hosts in the tier `tag_id` names. Empty for a tag that names no tier.
    pub fn in_tier(&self, tag_id: &Uuid) -> &[Uuid] {
        self.by_tag.get(tag_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The hosts in any of the tiers asked for by tag.
    pub fn in_any_tier(&self) -> Vec<Uuid> {
        self.by_tag
            .values()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

/// Of the organization's `tier_tags`, those whose name contains `text` (case-insensitive, as a
/// search's `ILIKE` reads), and those among `tag_ids`. Both empty means the search names no tier,
/// so nothing needs placing.
fn asked_tiers(
    tier_tags: &[Tag],
    text: &str,
    tag_ids: &[Uuid],
) -> (BTreeSet<Uuid>, BTreeSet<Uuid>) {
    let text = text.trim().to_lowercase();
    let named = tier_tags
        .iter()
        .filter(|t| !text.is_empty() && t.base.name.to_lowercase().contains(&text))
        .map(|t| t.id)
        .collect();
    let asked = tier_tags
        .iter()
        .filter(|t| tag_ids.contains(&t.id))
        .map(|t| t.id)
        .collect();
    (named, asked)
}

impl HostService {
    /// The hosts on `site_ids` whose tier `text` names, and those in each tier `tag_ids` names.
    /// Places the sites' hosts only when the search names a tier.
    pub(crate) async fn tier_matches(
        &self,
        organization_id: &Uuid,
        site_ids: &[Uuid],
        text: &str,
        tag_ids: &[Uuid],
    ) -> Result<TierMatches> {
        let (_, tier_tags) = self
            .tag_service
            .system_group_tags(organization_id, TagGroupType::NetworkTier)
            .await?;
        let (named, asked) = asked_tiers(&tier_tags, text, tag_ids);
        if named.is_empty() && asked.is_empty() {
            return Ok(TierMatches::default());
        }
        let mut matches = TierMatches::default();
        for (host_id, tier) in self.site_tiers(site_ids.iter().copied()).await? {
            let Some(tag_id) = tier.tag_id else {
                continue;
            };
            if named.contains(&tag_id) {
                matches.named.push(host_id);
            }
            if asked.contains(&tag_id) {
                matches.by_tag.entry(tag_id).or_default().push(host_id);
            }
        }
        Ok(matches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tags::r#impl::base::TagBase;

    fn tier(name: &str) -> Tag {
        Tag::new(TagBase {
            name: name.to_string(),
            ..Default::default()
        })
    }

    #[test]
    fn only_a_search_naming_a_tier_places_hosts() {
        let tags = [tier("Core"), tier("Distribution"), tier("Access")];
        let unrelated = Uuid::new_v4();

        // Nothing to place: `tier_matches` returns before reading the sites' links.
        for (text, tag_ids) in [("lisbon", vec![]), ("", vec![unrelated]), ("  ", vec![])] {
            let (named, asked) = asked_tiers(&tags, text, &tag_ids);
            assert!(
                named.is_empty() && asked.is_empty(),
                "{text:?} names no tier"
            );
        }

        let (named, asked) = asked_tiers(&tags, " CORE ", &[tags[2].id, unrelated]);
        assert_eq!(named, BTreeSet::from([tags[0].id]));
        assert_eq!(asked, BTreeSet::from([tags[2].id]));
        // A substring names every tier that contains it, as text search does.
        let (named, _) = asked_tiers(&tags, "c", &[]);
        assert_eq!(named, BTreeSet::from([tags[0].id, tags[2].id]));
    }
}

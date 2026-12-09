//! Rows for the tiered L2 map: which hosts are core, distribution and access.
//!
//! Row N is the Network Tier group's tag at index N. One tag of the group is the root tier: the
//! row automatic placement counts from. Rows above it hold only hosts tagged into them. Three
//! rules, each placing only the hosts the earlier ones left:
//!
//! 1. **Tag.** A host holding a tag of the organization's Network Tier group takes the tag's
//!    position in the group as its row.
//! 2. **Spanning tree.** Each switch follows its root port to the switch on the far end, up to the
//!    root bridge. The root takes the root tier's row, with the secondary root (the one non-root
//!    switch whose configured priority is below every other's), and every other switch sits one
//!    row below the switch its root port faces.
//! 3. **Link distance.** Every other linked host sits one row below the nearest placed neighbor,
//!    and no higher than the root tier. A linked group with nothing placed starts from its middle
//!    host, in the root tier's row.
//!
//! Worked out each time the topology is built, from the hosts, interfaces and neighbor rows it
//! carries, as `Host::device_type` is: nothing here is stored.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use uuid::Uuid;

use crate::server::{
    hosts::r#impl::spanning_tree::{DEFAULT_BRIDGE_PRIORITY, SpanningTreeInstance},
    interface_neighbors::r#impl::base::{InterfaceNeighborRow, Neighbor},
    lldp::canonical_mac,
    tags::r#impl::base::Tag,
    topology::types::{
        api::{TopologyHost, TopologyInterface},
        tiers::{HostTier, TierSource},
    },
};

/// What [`host_tiers`] reads from a topology bundle.
pub struct TierInputs<'a> {
    pub hosts: &'a [TopologyHost],
    pub interfaces: &'a [TopologyInterface],
    pub neighbours: &'a [InterfaceNeighborRow],
    pub tags: &'a [Tag],
    /// The organization's Network Tier tag group.
    pub network_tier_group_id: Option<Uuid>,
    /// The group's root tier tag. `None`, or a tag not in the group, counts from row 0.
    pub root_tier_tag_id: Option<Uuid>,
}

/// The row of every host with at least one neighbor link, keyed by host id. Hosts with no link
/// have no place in a hierarchy and are absent.
pub fn host_tiers(inputs: &TierInputs) -> HashMap<Uuid, HostTier> {
    let links = Links::new(inputs);
    let tier_tags = tier_tags(inputs);
    let root_rank = inputs
        .root_tier_tag_id
        .and_then(|id| tier_tags.rank_of.get(&id).copied())
        .unwrap_or(0);

    // Rule 1: tags.
    let mut placed: BTreeMap<Uuid, HostTier> = BTreeMap::new();
    for host in inputs.hosts {
        if !links.adjacent.contains_key(&host.host.id) {
            continue;
        }
        let tagged = host
            .host
            .base
            .tags
            .iter()
            .filter_map(|tag_id| tier_tags.rank_of.get(tag_id).map(|rank| (*rank, *tag_id)))
            .min();
        if let Some((rank, tag_id)) = tagged {
            placed.insert(
                host.host.id,
                HostTier {
                    rank,
                    parent_host_id: None,
                    source: TierSource::Tag {
                        spanning_tree_rank: None,
                        spanning_tree_tag_id: None,
                    },
                    tag_id: Some(tag_id),
                },
            );
        }
    }

    // Rule 2: spanning tree.
    for (host_id, tier) in spanning_tree_tiers(inputs, &links, &placed, root_rank) {
        match placed.get_mut(&host_id) {
            Some(tagged) => {
                tagged.parent_host_id = tier.parent_host_id;
                if tier.rank != tagged.rank {
                    tagged.source = TierSource::Tag {
                        spanning_tree_rank: Some(tier.rank),
                        spanning_tree_tag_id: tier_tags.by_rank.get(tier.rank as usize).copied(),
                    };
                }
            }
            None => {
                placed.insert(host_id, tier);
            }
        }
    }

    // Rule 3: link distance.
    link_distance_tiers(&links, &mut placed, root_rank);

    // A tag places a host without naming what it hangs under. Hang it under the neighbor in the
    // nearest row above it, so it is drawn with the block it links to.
    let orphans: Vec<(Uuid, u32)> = placed
        .iter()
        .filter(|(_, tier)| tier.parent_host_id.is_none() && tier.rank > 0)
        .map(|(id, tier)| (*id, tier.rank))
        .collect();
    for (host_id, rank) in orphans {
        let parent = links
            .adjacent
            .get(&host_id)
            .into_iter()
            .flatten()
            .filter_map(|neighbor| placed.get(neighbor).map(|tier| (tier.rank, *neighbor)))
            .filter(|(neighbor_rank, _)| *neighbor_rank < rank)
            .max_by_key(|(neighbor_rank, neighbor)| (*neighbor_rank, std::cmp::Reverse(*neighbor)))
            .map(|(_, neighbor)| neighbor);
        if let Some(tier) = placed.get_mut(&host_id) {
            tier.parent_host_id = parent;
        }
    }

    placed
        .into_iter()
        .map(|(host_id, mut tier)| {
            if tier.tag_id.is_none() {
                tier.tag_id = tier_tags.by_rank.get(tier.rank as usize).copied();
            }
            (host_id, tier)
        })
        .collect()
}

/// The Network Tier group's tags in group order: a tag's index is its row.
struct TierTags {
    rank_of: HashMap<Uuid, u32>,
    by_rank: Vec<Uuid>,
}

fn tier_tags(inputs: &TierInputs) -> TierTags {
    let mut tags: Vec<&Tag> = inputs
        .tags
        .iter()
        .filter(|t| t.in_group(inputs.network_tier_group_id))
        .collect();
    tags.sort_by_key(|t| {
        (
            t.base.position.unwrap_or(i32::MAX),
            t.base.name.clone(),
            t.id,
        )
    });
    let by_rank: Vec<Uuid> = tags.iter().map(|t| t.id).collect();
    let rank_of = by_rank
        .iter()
        .enumerate()
        .map(|(rank, id)| (*id, rank as u32))
        .collect();
    TierTags { rank_of, by_rank }
}

/// Which hosts are linked, and which hosts each port faces.
struct Links {
    /// Host to the hosts it shares a neighbor link with. Ordered, so every walk below is
    /// deterministic.
    adjacent: BTreeMap<Uuid, BTreeSet<Uuid>>,
    /// (host, ifIndex) to the hosts on the far end of that port.
    port_peers: HashMap<(Uuid, i32), BTreeSet<Uuid>>,
}

impl Links {
    fn new(inputs: &TierInputs) -> Self {
        let interfaces: HashMap<Uuid, (Uuid, Option<i32>)> = inputs
            .interfaces
            .iter()
            .map(|i| {
                (
                    i.interface.id,
                    (i.interface.base.host_id, i.interface.base.if_index),
                )
            })
            .collect();
        let mut adjacent: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
        let mut port_peers: HashMap<(Uuid, i32), BTreeSet<Uuid>> = HashMap::new();
        for row in inputs.neighbours {
            let Some(&(local_host, local_if_index)) = interfaces.get(&row.interface_id) else {
                continue;
            };
            let (remote_host, remote_if_index) = match row.neighbor {
                Neighbor::Interface(id) => match interfaces.get(&id) {
                    Some(&(host, if_index)) => (host, if_index),
                    None => continue,
                },
                Neighbor::Host(id) => (id, None),
            };
            if remote_host == local_host {
                continue;
            }
            adjacent.entry(local_host).or_default().insert(remote_host);
            adjacent.entry(remote_host).or_default().insert(local_host);
            if let Some(if_index) = local_if_index {
                port_peers
                    .entry((local_host, if_index))
                    .or_default()
                    .insert(remote_host);
            }
            if let Some(if_index) = remote_if_index {
                port_peers
                    .entry((remote_host, if_index))
                    .or_default()
                    .insert(local_host);
            }
        }
        Self {
            adjacent,
            port_peers,
        }
    }
}

/// The tree that sets rows on a site whose switches report one tree per VLAN: among the VLANs
/// whose root has a configured priority, the one most switches report, ties to the lowest VLAN.
/// With no configured root anywhere, VLAN 1, which is also the tree a single-tree switch reports
/// to a per-VLAN one. A switch reporting one tree reports it as VLAN 1.
fn tree_vlan(
    trees: &[(
        Uuid,
        &crate::server::hosts::r#impl::spanning_tree::SpanningTree,
    )],
) -> u16 {
    let mut configured: BTreeMap<u16, usize> = BTreeMap::new();
    for (_, tree) in trees {
        for instance in &tree.instances {
            if instance.designated_root.priority < DEFAULT_BRIDGE_PRIORITY {
                *configured.entry(instance.vlan.unwrap_or(1)).or_default() += 1;
            }
        }
    }
    configured
        .into_iter()
        .max_by(|(vlan_a, count_a), (vlan_b, count_b)| {
            count_a.cmp(count_b).then(vlan_b.cmp(vlan_a))
        })
        .map_or(1, |(vlan, _)| vlan)
}

fn spanning_tree_tiers(
    inputs: &TierInputs,
    links: &Links,
    tagged: &BTreeMap<Uuid, HostTier>,
    root_rank: u32,
) -> BTreeMap<Uuid, HostTier> {
    let trees: Vec<(
        Uuid,
        &crate::server::hosts::r#impl::spanning_tree::SpanningTree,
    )> = inputs
        .hosts
        .iter()
        .filter(|h| links.adjacent.contains_key(&h.host.id))
        .filter_map(|h| {
            h.host
                .base
                .spanning_tree
                .as_ref()
                .map(|tree| (h.host.id, &tree.value().0))
        })
        .collect();
    if trees.is_empty() {
        return BTreeMap::new();
    }
    let vlan = tree_vlan(&trees);
    let reported_per_vlan = trees
        .iter()
        .any(|(_, tree)| tree.instances.iter().any(|i| i.vlan.is_some()));

    // Each switch's view of the chosen tree.
    let instances: BTreeMap<Uuid, &SpanningTreeInstance> = trees
        .iter()
        .filter_map(|(host_id, tree)| {
            tree.instances
                .iter()
                .find(|i| i.vlan.unwrap_or(1) == vlan)
                .map(|instance| (*host_id, instance))
        })
        .collect();

    // A bridge address or chassis MAC to the host that owns it, for finding each tree's root.
    let mut by_mac: HashMap<String, Uuid> = HashMap::new();
    for host in inputs.hosts {
        if let Some(chassis) = host
            .host
            .base
            .chassis_id
            .as_ref()
            .and_then(|c| canonical_mac(&c.value().0))
        {
            by_mac.entry(chassis).or_insert(host.host.id);
        }
    }
    for (host_id, tree) in &trees {
        if let Some(mac) = canonical_mac(&tree.bridge_address) {
            by_mac.insert(mac, *host_id);
        }
    }

    // One domain per root bridge.
    let mut domains: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
    for (host_id, instance) in &instances {
        let root = canonical_mac(&instance.designated_root.address)
            .unwrap_or_else(|| instance.designated_root.address.clone());
        domains.entry(root).or_default().push(*host_id);
    }

    let mut tiers = BTreeMap::new();
    for (root_mac, members) in domains {
        let root_host_id = by_mac.get(&root_mac).copied();
        let source = TierSource::SpanningTree {
            root_host_id,
            vlan: reported_per_vlan.then_some(vlan),
        };

        // The root tier's row: the root, and the secondary root. When the root itself wasn't discovered, the
        // members nearest it by root path cost stand in for it.
        let mut top: BTreeSet<Uuid> = BTreeSet::new();
        match root_host_id {
            Some(root) => {
                top.insert(root);
            }
            None => {
                let nearest = members.iter().map(|m| instances[m].root_cost).min();
                top.extend(
                    members
                        .iter()
                        .filter(|m| Some(instances[*m].root_cost) == nearest),
                );
            }
        }
        let others: Vec<(Uuid, u16)> = members
            .iter()
            .filter(|m| !top.contains(*m))
            .map(|m| (*m, instances[m].priority))
            .collect();
        if let Some(lowest) = others.iter().map(|(_, p)| *p).min() {
            let at_lowest: Vec<Uuid> = others
                .iter()
                .filter(|(_, p)| *p == lowest)
                .map(|(m, _)| *m)
                .collect();
            if lowest < DEFAULT_BRIDGE_PRIORITY && at_lowest.len() == 1 {
                top.insert(at_lowest[0]);
            }
        }

        // Every other member hangs under the host its root port faces.
        let parent_of = |host_id: Uuid| -> Option<Uuid> {
            let port = instances.get(&host_id)?.root_port_if_index?;
            let peers = links.port_peers.get(&(host_id, port))?;
            // Prefer a peer in the same tree; a port facing an unmanaged switch may name both.
            peers
                .iter()
                .find(|p| instances.contains_key(*p))
                .or_else(|| peers.iter().next())
                .copied()
        };

        let mut ranks: HashMap<Uuid, u32> = top.iter().map(|t| (*t, root_rank)).collect();
        for host_id in &top {
            tiers.insert(
                *host_id,
                HostTier {
                    rank: root_rank,
                    parent_host_id: None,
                    source: source.clone(),
                    tag_id: None,
                },
            );
        }
        for &member in &members {
            if ranks.contains_key(&member) {
                continue;
            }
            // Walk up the root ports to a host with a row, then come back down.
            let mut chain = vec![member];
            let mut current = member;
            let base = loop {
                if let Some(rank) = ranks.get(&current) {
                    break Some(*rank);
                }
                match parent_of(current) {
                    Some(parent) if chain.contains(&parent) => break None,
                    Some(parent) if instances.contains_key(&parent) => {
                        chain.push(parent);
                        current = parent;
                    }
                    // The far end runs no spanning tree that was read, or the root port faces
                    // nothing discovered: a tag on it still counts, otherwise link distance
                    // places this switch.
                    Some(parent) => break tagged.get(&parent).map(|t| t.rank),
                    None => break None,
                }
            };
            let Some(mut rank) = base else {
                continue;
            };
            // `chain` runs from `member` up to (but not including) the host that had a row, once
            // a placed host closed it; a chain that ended on a tagged non-STP host includes the
            // last STP switch, which hangs under that host.
            for host_id in chain.into_iter().rev() {
                if ranks.contains_key(&host_id) {
                    continue;
                }
                // A chain hanging off a host tagged above the root tier stays at or below it.
                rank = (rank + 1).max(root_rank);
                ranks.insert(host_id, rank);
                tiers.insert(
                    host_id,
                    HostTier {
                        rank,
                        parent_host_id: parent_of(host_id),
                        source: source.clone(),
                        tag_id: None,
                    },
                );
            }
        }
    }
    tiers
}

/// Rule 3: place every linked host not yet placed, one row below the neighbor it was reached
/// from and no higher than `root_rank`. A linked group with nothing placed starts from its middle,
/// in `root_rank`.
fn link_distance_tiers(links: &Links, placed: &mut BTreeMap<Uuid, HostTier>, root_rank: u32) {
    let mut queue: VecDeque<Uuid> = VecDeque::new();
    let mut seeds: Vec<(u32, Uuid)> = placed.iter().map(|(id, t)| (t.rank, *id)).collect();
    seeds.sort();
    queue.extend(seeds.into_iter().map(|(_, id)| id));
    spread(links, placed, &mut queue, root_rank);

    // Groups with nothing placed.
    let unplaced: Vec<Uuid> = links
        .adjacent
        .keys()
        .filter(|id| !placed.contains_key(*id))
        .copied()
        .collect();
    for start in unplaced {
        if placed.contains_key(&start) {
            continue;
        }
        let center = middle_of_group(links, start);
        placed.insert(
            center,
            HostTier {
                rank: root_rank,
                parent_host_id: None,
                source: TierSource::LinkDistance,
                tag_id: None,
            },
        );
        queue.push_back(center);
        spread(links, placed, &mut queue, root_rank);
    }
}

/// Breadth-first from the queued hosts, placing each unplaced neighbor one row down, and no higher
/// than `root_rank`.
fn spread(
    links: &Links,
    placed: &mut BTreeMap<Uuid, HostTier>,
    queue: &mut VecDeque<Uuid>,
    root_rank: u32,
) {
    while let Some(host_id) = queue.pop_front() {
        let rank = placed[&host_id].rank;
        for neighbor in links.adjacent.get(&host_id).into_iter().flatten() {
            if placed.contains_key(neighbor) {
                continue;
            }
            placed.insert(
                *neighbor,
                HostTier {
                    rank: (rank + 1).max(root_rank),
                    parent_host_id: Some(host_id),
                    source: TierSource::LinkDistance,
                    tag_id: None,
                },
            );
            queue.push_back(*neighbor);
        }
    }
}

/// The middle of the linked group holding `start`: the midpoint of a longest path found by two
/// breadth-first sweeps, each starting from the best-linked host. Exact on a tree, and close on a
/// meshed group, in time linear in the group.
fn middle_of_group(links: &Links, start: Uuid) -> Uuid {
    let degree = |id: &Uuid| links.adjacent.get(id).map_or(0, BTreeSet::len);
    let (members, _) = sweep(links, start);
    let hub = members
        .iter()
        .max_by(|a, b| degree(a).cmp(&degree(b)).then(b.cmp(a)))
        .copied()
        .unwrap_or(start);
    // A sweep's path runs from the farthest host back to where it started.
    let (_, from_hub) = sweep(links, hub);
    let (_, path) = sweep(links, from_hub[0]);
    path[path.len() / 2]
}

/// Breadth-first from `from`: every host reached, and the path from `from` to the farthest one
/// (ties to the best-linked host).
fn sweep(links: &Links, from: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
    let mut previous: HashMap<Uuid, Option<Uuid>> = HashMap::from([(from, None)]);
    let mut order = vec![from];
    let mut queue = VecDeque::from([(from, 0u32)]);
    let mut farthest = (from, 0u32);
    let degree = |id: &Uuid| links.adjacent.get(id).map_or(0, BTreeSet::len);
    while let Some((host_id, depth)) = queue.pop_front() {
        if depth > farthest.1 || (depth == farthest.1 && degree(&host_id) > degree(&farthest.0)) {
            farthest = (host_id, depth);
        }
        for neighbor in links.adjacent.get(&host_id).into_iter().flatten() {
            if previous.contains_key(neighbor) {
                continue;
            }
            previous.insert(*neighbor, Some(host_id));
            order.push(*neighbor);
            queue.push_back((*neighbor, depth + 1));
        }
    }
    let mut path = vec![farthest.0];
    while let Some(Some(prev)) = previous.get(path.last().unwrap()) {
        path.push(*prev);
    }
    (order, path)
}

#[cfg(test)]
mod tests;

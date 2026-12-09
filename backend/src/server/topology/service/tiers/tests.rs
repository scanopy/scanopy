use std::collections::HashMap;

use uuid::Uuid;

use super::{TierInputs, host_tiers};
use crate::server::{
    hosts::r#impl::{
        attributes::HostSpanningTreeValue,
        base::{Host, HostBase},
        spanning_tree::{BridgeId, SpanningTree, SpanningTreeInstance},
    },
    interface_neighbors::r#impl::base::{InterfaceNeighborRow, Neighbor},
    interfaces::r#impl::base::{Interface, InterfaceBase},
    shared::{
        attribution::{AttributeSource, Attributed},
        storage::traits::Storable,
    },
    tags::r#impl::base::{Tag, TagBase},
    topology::types::{
        api::{TopologyHost, TopologyInterface},
        tiers::{HostTier, TierSource},
    },
};

/// A site built link by link.
#[derive(Default)]
struct Site {
    hosts: Vec<Host>,
    interfaces: Vec<Interface>,
    neighbours: Vec<InterfaceNeighborRow>,
    tags: Vec<Tag>,
    group: Option<Uuid>,
    root: Option<Uuid>,
}

impl Site {
    fn host(&mut self) -> Uuid {
        let host = Host {
            id: Uuid::new_v4(),
            base: HostBase::default(),
            ..Default::default()
        };
        let id = host.id;
        self.hosts.push(host);
        id
    }

    fn port(&mut self, host_id: Uuid, if_index: i32) -> Uuid {
        let interface = Interface::new(InterfaceBase {
            host_id,
            if_index: Some(if_index),
            ..Default::default()
        });
        let id = interface.id;
        self.interfaces.push(interface);
        id
    }

    /// Cable `a`'s port `a_port` to `b`'s port `b_port`.
    fn cable(&mut self, a: Uuid, a_port: i32, b: Uuid, b_port: i32) {
        let local = self.port(a, a_port);
        let far = self.port(b, b_port);
        self.neighbours.push(InterfaceNeighborRow {
            id: Uuid::new_v4(),
            interface_id: local,
            neighbor: Neighbor::Interface(far),
            neighbor_seen_at: None,
            source: AttributeSource::Unspecified,
        });
    }

    /// Give `host` a spanning tree: its own MAC, priority and root, root port `root_port`.
    fn stp(
        &mut self,
        host: Uuid,
        mac: &str,
        priority: u16,
        root: (u16, &str),
        root_port: Option<i32>,
        vlan: Option<u16>,
    ) {
        let host = self.hosts.iter_mut().find(|h| h.id == host).unwrap();
        let instance = SpanningTreeInstance {
            vlan,
            priority,
            designated_root: BridgeId {
                priority: root.0,
                address: root.1.to_string(),
            },
            root_cost: if root_port.is_some() { 4 } else { 0 },
            root_port_if_index: root_port,
            ports: vec![],
        };
        let tree = host.base.spanning_tree.take().map_or_else(
            || SpanningTree {
                bridge_address: mac.to_string(),
                instances: vec![],
            },
            |a| a.value().0.clone(),
        );
        let mut tree = tree;
        tree.instances.push(instance);
        host.base.spanning_tree = Some(Attributed::new(
            HostSpanningTreeValue(tree),
            AttributeSource::Unspecified,
        ));
    }

    /// The Network Tier group with Core, Distribution and Access, in that order.
    fn tier_tags(&mut self) -> [Uuid; 3] {
        let ids = self.tier_tags_named(&["Core", "Distribution", "Access"]);
        [ids[0], ids[1], ids[2]]
    }

    /// The Network Tier group with `names` as its tags, in that order.
    fn tier_tags_named(&mut self, names: &[&str]) -> Vec<Uuid> {
        let group = Uuid::new_v4();
        self.group = Some(group);
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let tag = Tag::new(TagBase {
                    name: name.to_string(),
                    tag_group_id: Some(group),
                    position: Some(i as i32 + 1),
                    ..Default::default()
                });
                let id = tag.id;
                self.tags.push(tag);
                id
            })
            .collect()
    }

    fn tag(&mut self, host: Uuid, tag: Uuid) {
        self.hosts
            .iter_mut()
            .find(|h| h.id == host)
            .unwrap()
            .base
            .tags
            .push(tag);
    }

    fn tiers(&self) -> HashMap<Uuid, HostTier> {
        let hosts = TopologyHost::wrap_all(self.hosts.clone(), &[], &[]);
        let interfaces: Vec<TopologyInterface> =
            self.interfaces.iter().cloned().map(Into::into).collect();
        host_tiers(&TierInputs {
            hosts: &hosts,
            interfaces: &interfaces,
            neighbours: &self.neighbours,
            tags: &self.tags,
            network_tier_group_id: self.group,
            root_tier_tag_id: self.root,
        })
    }
}

fn rank(tiers: &HashMap<Uuid, HostTier>, host: Uuid) -> u32 {
    tiers[&host].rank
}

/// Two cores, two distribution switches each dual-homed to both cores, an access switch under
/// each distribution switch. Spanning tree alone gives three rows, and each distribution switch
/// hangs under the core its root port faces, not the one its blocked uplink faces.
#[test]
fn spanning_tree_gives_core_distribution_and_access() {
    let mut site = Site::default();
    let [core1, core2, dist1, dist2, access1, access2] = [(); 6].map(|_| site.host());
    site.cable(dist1, 1, core1, 1);
    site.cable(dist1, 2, core2, 1);
    site.cable(dist2, 1, core1, 2);
    site.cable(dist2, 2, core2, 2);
    site.cable(core1, 9, core2, 9);
    site.cable(access1, 1, dist1, 3);
    site.cable(access2, 1, dist2, 3);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core1, "00:00:00:00:00:01", 4096, root, None, None);
    site.stp(core2, "00:00:00:00:00:02", 8192, root, Some(9), None);
    site.stp(dist1, "00:00:00:00:00:03", 32768, root, Some(1), None);
    site.stp(dist2, "00:00:00:00:00:04", 32768, root, Some(1), None);
    site.stp(access1, "00:00:00:00:00:05", 32768, root, Some(1), None);
    site.stp(access2, "00:00:00:00:00:06", 32768, root, Some(1), None);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, core1), 0);
    assert_eq!(
        rank(&tiers, core2),
        0,
        "the secondary root shares the top row"
    );
    assert_eq!(rank(&tiers, dist1), 1);
    assert_eq!(rank(&tiers, dist2), 1);
    assert_eq!(rank(&tiers, access1), 2);
    assert_eq!(rank(&tiers, access2), 2);
    assert_eq!(tiers[&dist2].parent_host_id, Some(core1));
    assert_eq!(tiers[&access1].parent_host_id, Some(dist1));
    assert!(matches!(
        tiers[&dist1].source,
        TierSource::SpanningTree {
            root_host_id: Some(r),
            vlan: None
        } if r == core1
    ));
}

/// A tag moves a switch to its row whatever spanning tree says, keeps the row spanning tree
/// would have given it, and names the rows of untagged hosts by position.
#[test]
fn a_tag_overrides_spanning_tree_and_names_the_rows() {
    let mut site = Site::default();
    let [core, dist, access] = [(); 3].map(|_| site.host());
    site.cable(dist, 1, core, 1);
    site.cable(access, 1, dist, 2);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core, "00:00:00:00:00:01", 4096, root, None, None);
    site.stp(dist, "00:00:00:00:00:02", 32768, root, Some(1), None);
    site.stp(access, "00:00:00:00:00:03", 32768, root, Some(1), None);
    let [core_tag, distribution_tag, access_tag] = site.tier_tags();
    // Spanning tree puts it in row 2; the person says it's in row 1.
    site.tag(access, distribution_tag);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, access), 1);
    assert_eq!(tiers[&access].tag_id, Some(distribution_tag));
    assert_eq!(
        tiers[&access].source,
        TierSource::Tag {
            spanning_tree_rank: Some(2),
            spanning_tree_tag_id: Some(access_tag),
        }
    );
    assert_eq!(tiers[&core].tag_id, Some(core_tag));
    assert_eq!(tiers[&dist].tag_id, Some(distribution_tag));
    assert_ne!(tiers[&dist].tag_id, Some(access_tag));
}

/// A switch placed by its tag alone, with no spanning tree data, hangs under the neighbor in the
/// nearest row above it, so it is drawn in that neighbor's block.
#[test]
fn a_tagged_switch_without_spanning_tree_hangs_under_its_uplink() {
    let mut site = Site::default();
    let [core, quiet, access] = [(); 3].map(|_| site.host());
    site.cable(quiet, 1, core, 1);
    site.cable(access, 1, quiet, 2);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core, "00:00:00:00:00:01", 4096, root, None, None);
    let [_, distribution_tag, _] = site.tier_tags();
    site.tag(quiet, distribution_tag);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, quiet), 1);
    assert_eq!(tiers[&quiet].parent_host_id, Some(core));
    assert_eq!(tiers[&access].parent_host_id, Some(quiet));
}

/// No spanning tree and no tags, the GH #865 shape: a firewall above a core switch with access
/// points and servers on it. The core switch, the middle of the group, is the top row.
#[test]
fn link_distance_starts_from_the_middle_of_the_group() {
    let mut site = Site::default();
    let core = site.host();
    let firewall = site.host();
    site.cable(firewall, 1, core, 1);
    let leaves: Vec<Uuid> = (0..6)
        .map(|i| {
            let leaf = site.host();
            site.cable(leaf, 1, core, i + 2);
            leaf
        })
        .collect();

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, core), 0);
    assert_eq!(rank(&tiers, firewall), 1);
    for leaf in leaves {
        assert_eq!(rank(&tiers, leaf), 1);
        assert_eq!(tiers[&leaf].parent_host_id, Some(core));
        assert_eq!(tiers[&leaf].source, TierSource::LinkDistance);
    }
}

/// A switch whose spanning tree wasn't read sits one row below the placed switch it links to,
/// and the hosts under it one row further.
#[test]
fn link_distance_extends_below_spanning_tree() {
    let mut site = Site::default();
    let [core, dist, quiet, server] = [(); 4].map(|_| site.host());
    site.cable(dist, 1, core, 1);
    site.cable(quiet, 1, dist, 2);
    site.cable(server, 1, quiet, 2);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core, "00:00:00:00:00:01", 4096, root, None, None);
    site.stp(dist, "00:00:00:00:00:02", 32768, root, Some(1), None);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, quiet), 2);
    assert_eq!(tiers[&quiet].parent_host_id, Some(dist));
    assert_eq!(rank(&tiers, server), 3);
}

/// PVST+: VLAN 1's root is an access switch nobody configured, elected by lowest MAC; VLAN 10's
/// root is configured. VLAN 10's tree sets the rows.
#[test]
fn the_configured_vlan_tree_wins_over_vlan_1() {
    let mut site = Site::default();
    let [core, access] = [(); 2].map(|_| site.host());
    site.cable(access, 1, core, 1);
    let vlan1_root = (32768, "00:00:00:00:00:01");
    let vlan10_root = (4106, "00:00:00:00:00:02");
    site.stp(
        access,
        "00:00:00:00:00:01",
        32768,
        vlan1_root,
        None,
        Some(1),
    );
    site.stp(
        core,
        "00:00:00:00:00:02",
        32768,
        vlan1_root,
        Some(1),
        Some(1),
    );
    site.stp(
        access,
        "00:00:00:00:00:01",
        32778,
        vlan10_root,
        Some(1),
        Some(10),
    );
    site.stp(core, "00:00:00:00:00:02", 4106, vlan10_root, None, Some(10));

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, core), 0);
    assert_eq!(rank(&tiers, access), 1);
    assert!(matches!(
        tiers[&core].source,
        TierSource::SpanningTree { vlan: Some(10), .. }
    ));
}

/// A host with no link has no row.
#[test]
fn an_unlinked_host_has_no_tier() {
    let mut site = Site::default();
    let [a, b, alone] = [(); 3].map(|_| site.host());
    site.cable(a, 1, b, 1);
    let tiers = site.tiers();
    assert!(!tiers.contains_key(&alone));
    assert_eq!(tiers.len(), 2);
}

/// Tiers "WAN edge, Core, Distribution, Access" with Core as the root tier: the root bridge sits
/// in the Core row with the Core tag, the switches under it in the rows below, and the firewall
/// tagged WAN edge above it. The firewall's untagged neighbors never land above the Core row.
#[test]
fn spanning_tree_counts_from_the_root_tier() {
    let mut site = Site::default();
    let [firewall, core, dist, access, modem] = [(); 5].map(|_| site.host());
    site.cable(core, 1, firewall, 1);
    site.cable(modem, 1, firewall, 2);
    site.cable(dist, 1, core, 2);
    site.cable(access, 1, dist, 2);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core, "00:00:00:00:00:01", 4096, root, None, None);
    site.stp(dist, "00:00:00:00:00:02", 32768, root, Some(1), None);
    site.stp(access, "00:00:00:00:00:03", 32768, root, Some(1), None);
    let tags = site.tier_tags_named(&["WAN edge", "Core", "Distribution", "Access"]);
    site.root = Some(tags[1]);
    site.tag(firewall, tags[0]);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, firewall), 0);
    assert_eq!(tiers[&firewall].tag_id, Some(tags[0]));
    assert_eq!(rank(&tiers, core), 1);
    assert_eq!(tiers[&core].tag_id, Some(tags[1]));
    assert_eq!(tiers[&core].parent_host_id, Some(firewall));
    assert_eq!(rank(&tiers, dist), 2);
    assert_eq!(tiers[&dist].tag_id, Some(tags[2]));
    assert_eq!(rank(&tiers, access), 3);
    assert_eq!(tiers[&access].tag_id, Some(tags[3]));
    // One row below the firewall would be the Core row anyway; with the root tier lower it is
    // clamped to it, never placed in a row above the root.
    assert_eq!(rank(&tiers, modem), 1);
    assert_eq!(tiers[&modem].source, TierSource::LinkDistance);
}

/// A root tier further down than one row below a tagged host: the untagged host linked to the
/// tagged one is clamped to the root tier's row, not placed in the empty row between.
#[test]
fn rows_above_the_root_tier_hold_only_tagged_hosts() {
    let mut site = Site::default();
    let [edge, server] = [(); 2].map(|_| site.host());
    site.cable(server, 1, edge, 1);
    let tags = site.tier_tags_named(&["WAN edge", "DMZ", "Core"]);
    site.root = Some(tags[2]);
    site.tag(edge, tags[0]);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, edge), 0);
    assert_eq!(rank(&tiers, server), 2);
    assert_eq!(tiers[&server].tag_id, Some(tags[2]));
    assert_eq!(tiers[&server].parent_host_id, Some(edge));
}

/// Placement past the group's last tag keeps counting rows, with no tag to name them.
#[test]
fn rows_past_the_last_tag_have_no_tag() {
    let mut site = Site::default();
    let [core, dist, access] = [(); 3].map(|_| site.host());
    site.cable(dist, 1, core, 1);
    site.cable(access, 1, dist, 2);
    let root = (4096, "00:00:00:00:00:01");
    site.stp(core, "00:00:00:00:00:01", 4096, root, None, None);
    site.stp(dist, "00:00:00:00:00:02", 32768, root, Some(1), None);
    site.stp(access, "00:00:00:00:00:03", 32768, root, Some(1), None);
    let tags = site.tier_tags_named(&["WAN edge", "Core"]);
    site.root = Some(tags[1]);

    let tiers = site.tiers();
    assert_eq!(rank(&tiers, core), 1);
    assert_eq!(tiers[&core].tag_id, Some(tags[1]));
    assert_eq!(rank(&tiers, dist), 2);
    assert_eq!(tiers[&dist].tag_id, None);
    assert_eq!(rank(&tiers, access), 3);
    assert_eq!(tiers[&access].tag_id, None);
}

/// A linked group with nothing placed starts its middle host in the root tier's row. With no
/// marker, or a marker naming a tag outside the group, it starts in row 0.
#[test]
fn an_unplaced_group_starts_in_the_root_tier_row() {
    let mut site = Site::default();
    let [hub, a, b] = [(); 3].map(|_| site.host());
    site.cable(a, 1, hub, 1);
    site.cable(b, 1, hub, 2);
    let tags = site.tier_tags_named(&["WAN edge", "Core", "Access"]);

    assert_eq!(rank(&site.tiers(), hub), 0);

    site.root = Some(Uuid::new_v4());
    assert_eq!(rank(&site.tiers(), hub), 0);

    site.root = Some(tags[1]);
    let tiers = site.tiers();
    assert_eq!(rank(&tiers, hub), 1);
    assert_eq!(tiers[&hub].tag_id, Some(tags[1]));
    assert_eq!(rank(&tiers, a), 2);
    assert_eq!(tiers[&a].tag_id, Some(tags[2]));
}

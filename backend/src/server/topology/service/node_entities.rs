//! The entities each node stands for beyond its own `entity_id`, for the topology search.
//!
//! A search match is an entity; the map draws nodes. Most entities are a node's own `entity_id`,
//! but some are drawn inside another node or not drawn at all in a view: a device L2 draws no
//! node for is a fact of the port it is reached through (its addresses are not: the port holds
//! none of them), a service bound to all of a host's addresses sits on each of
//! its IP cards, a guest's member services are rows on its card. Computed once, generically by node
//! shape rather than per view, so the frontend selects nodes by id and decides nothing itself.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::server::{
    interface_neighbors::r#impl::base::Neighbor,
    topology::{
        service::fdb,
        types::{
            api::TopologyData,
            nodes::{ContainerType, ElementEntityType, Node, NodeType},
        },
    },
};

/// For every node with associations, the entity ids it also stands for.
pub fn node_entities(nodes: &[Node], data: &TopologyData) -> HashMap<Uuid, Vec<Uuid>> {
    let mut ips_of_host: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for ip in &data.ip_addresses {
        ips_of_host.entry(ip.base.host_id).or_default().push(ip.id);
    }
    let host_of_interface: HashMap<Uuid, Uuid> = data
        .interfaces
        .iter()
        .map(|i| (i.interface.id, i.interface.base.host_id))
        .collect();
    let ip_of_interface: HashMap<Uuid, Uuid> = data
        .interfaces
        .iter()
        .filter_map(|i| Some((i.interface.id, i.interface.base.ip_address_id?)))
        .collect();
    // The far host each port's neighbour rows name.
    let mut neighbour_hosts: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for row in &data.neighbours {
        let host = match row.neighbor {
            Neighbor::Host(host_id) => Some(host_id),
            Neighbor::Interface(id) => host_of_interface.get(&id).copied(),
        };
        neighbour_hosts
            .entry(row.interface_id)
            .or_default()
            .extend(host);
    }
    // Devices the view draws as nodes of their own (a card, or a box with their ports): a search
    // finds them there, so the ports facing them don't stand for them as well.
    let drawn_hosts: HashSet<Uuid> = nodes
        .iter()
        .filter_map(|node| match &node.node_type {
            NodeType::Element { host_id, .. } => Some(*host_id),
            NodeType::Container {
                container_type: ContainerType::Host,
                entity_id,
                ..
            } => *entity_id,
            NodeType::Container { .. } => None,
        })
        .collect();
    // Every device a port reached, including those behind its link partner: a port stands for
    // all of them. A partner's Wi-Fi interface stands for the devices drawn on it.
    let learned = fdb::learned_hosts(
        data.interfaces.iter().map(|i| &i.interface),
        &data.ip_addresses,
    );
    let placed = fdb::learned_placement(
        data.interfaces.iter().map(|i| &i.interface),
        &data.ip_addresses,
        &data.neighbours,
    );
    // Services bound to every address of their host: a port binding with no address.
    let mut all_address_services: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let host_of_service: HashMap<Uuid, Uuid> = data
        .services
        .iter()
        .map(|s| (s.service.id, s.service.base.host_id))
        .collect();
    for binding in &data.bindings {
        if binding.ip_address_id().is_none()
            && let Some(host) = host_of_service.get(&binding.base.service_id)
        {
            let services = all_address_services.entry(*host).or_default();
            if !services.contains(&binding.base.service_id) {
                services.push(binding.base.service_id);
            }
        }
    }

    let mut out = HashMap::new();
    for node in nodes {
        let mut related: Vec<Uuid> = Vec::new();
        match &node.node_type {
            NodeType::Element {
                host_id,
                element,
                inline_groups,
                ..
            } => {
                match element {
                    // A port stands for the address it holds, and for the devices reached through
                    // it that the view draws nowhere else: those its forwarding table learned and
                    // those its neighbour rows name. Not for their addresses, which it doesn't hold:
                    // an address search lights the interface holding it, wherever that is drawn.
                    ElementEntityType::Interface { interface_id } => {
                        related.extend(ip_of_interface.get(interface_id));
                        let reached = learned
                            .get(interface_id)
                            .or_else(|| placed.by_port.get(interface_id));
                        for host in reached.into_iter().flatten() {
                            if drawn_hosts.contains(&host.host_id) {
                                continue;
                            }
                            related.push(host.host_id);
                        }
                        related.extend(
                            neighbour_hosts
                                .get(interface_id)
                                .into_iter()
                                .flatten()
                                .filter(|host| !drawn_hosts.contains(host)),
                        );
                    }
                    ElementEntityType::IPAddress { .. } => {
                        related.extend(all_address_services.get(host_id).into_iter().flatten());
                    }
                    ElementEntityType::Service {} => related.push(*host_id),
                    ElementEntityType::Host {} => {}
                }
                related.extend(inline_groups.iter().map(|g| g.entity_id));
            }
            // A device's box stands for its addresses, which L2 draws nowhere else.
            NodeType::Container {
                container_type: ContainerType::Host,
                entity_id: Some(host_id),
                ..
            } => related.extend(ips_of_host.get(host_id).into_iter().flatten()),
            NodeType::Container { .. } => {}
        }
        if !related.is_empty() {
            let mut seen = HashSet::new();
            related.retain(|id| seen.insert(*id));
            out.insert(node.id, related);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        interface_neighbors::r#impl::base::InterfaceNeighborRow,
        interfaces::r#impl::base::{Interface, InterfaceBase},
        ip_addresses::r#impl::base::{IPAddress, IPAddressBase},
        topology::types::api::TopologyInterface,
    };

    const SWITCH: Uuid = Uuid::from_u128(1);
    const NAS: Uuid = Uuid::from_u128(2);

    fn interface(host_id: Uuid, ip_address_id: Option<Uuid>) -> Interface {
        Interface::new(InterfaceBase {
            host_id,
            ip_address_id,
            ..Default::default()
        })
    }

    fn cable(local: &Interface, far: &Interface) -> InterfaceNeighborRow {
        InterfaceNeighborRow {
            id: Uuid::new_v4(),
            interface_id: local.id,
            neighbor: Neighbor::Interface(far.id),
            neighbor_seen_at: None,
            source: crate::server::shared::attribution::AttributeSource::Unspecified,
        }
    }

    /// A NAS with a storage bond and a management port, each cabled to its own switch port. An
    /// address search lights only the interface holding it: a switch port facing the NAS holds
    /// none of its addresses. Drawn without its interfaces, the NAS itself is a fact of the ports
    /// facing it, so a search for the NAS still finds where it is cabled.
    #[test]
    fn an_address_lights_only_the_interface_holding_it() {
        let storage = IPAddress::new(IPAddressBase {
            host_id: NAS,
            ..Default::default()
        });
        let management = IPAddress::new(IPAddressBase {
            host_id: NAS,
            ..Default::default()
        });
        let bond = interface(NAS, Some(storage.id));
        let mgmt = interface(NAS, Some(management.id));
        let port_2 = interface(SWITCH, None);
        let port_7 = interface(SWITCH, None);
        let data = TopologyData {
            ip_addresses: vec![storage.clone(), management.clone()],
            neighbours: vec![cable(&port_2, &bond), cable(&port_7, &mgmt)],
            interfaces: [&bond, &mgmt, &port_2, &port_7]
                .into_iter()
                .map(|i| TopologyInterface {
                    interface: i.clone(),
                    filter_values: Default::default(),
                    neighbor_interface_ids: Vec::new(),
                    neighbor_host_ids: Vec::new(),
                })
                .collect(),
            ..Default::default()
        };
        let element = |i: &Interface| {
            Node::element(
                i.id,
                Uuid::nil(),
                i.base.host_id,
                ElementEntityType::Interface { interface_id: i.id },
            )
        };
        let nodes: Vec<Node> = [&bond, &mgmt, &port_2, &port_7]
            .into_iter()
            .map(element)
            .collect();

        let lit = |nodes: &[Node], address: &IPAddress| -> HashSet<Uuid> {
            node_entities(nodes, &data)
                .into_iter()
                .filter(|(_, ids)| ids.contains(&address.id))
                .map(|(node, _)| node)
                .collect()
        };
        assert_eq!(lit(&nodes, &storage), HashSet::from([bond.id]));
        assert_eq!(lit(&nodes, &management), HashSet::from([mgmt.id]));

        let switch_only: Vec<Node> = [&port_2, &port_7].into_iter().map(element).collect();
        assert!(lit(&switch_only, &storage).is_empty());
        assert!(lit(&switch_only, &management).is_empty());
        let facing_nas: HashSet<Uuid> = node_entities(&switch_only, &data)
            .into_iter()
            .filter(|(_, ids)| ids.contains(&NAS))
            .map(|(node, _)| node)
            .collect();
        assert_eq!(facing_nas, HashSet::from([port_2.id, port_7.id]));
    }
}

//! The entities each node stands for beyond its own `entity_id`, for the topology search.
//!
//! A search match is an entity; the map draws nodes. Most entities are a node's own `entity_id`,
//! but some are drawn on another node: an IP card names its host and carries its services as
//! badges, a guest's member services are rows on its card, a device's box holds its addresses. A
//! node stands only for what it draws, never for an entity it merely reaches (the device behind a
//! switch port, the host of a service card that has a card of its own). Computed once, by node
//! shape rather than per view, so the frontend selects nodes by id and decides nothing itself.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::server::topology::types::{
    api::TopologyData,
    nodes::{ContainerType, ElementEntityType, Node, NodeType},
};

/// For every node with associations, the entity ids it also stands for.
pub fn node_entities(nodes: &[Node], data: &TopologyData) -> HashMap<Uuid, Vec<Uuid>> {
    let mut ips_of_host: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for ip in &data.ip_addresses {
        ips_of_host.entry(ip.base.host_id).or_default().push(ip.id);
    }
    let ip_of_interface: HashMap<Uuid, Uuid> = data
        .interfaces
        .iter()
        .filter_map(|i| Some((i.interface.id, i.interface.base.ip_address_id?)))
        .collect();
    // The services an IP card draws as badges: those bound to its address, and those bound to
    // every address of its host (a port binding with no address).
    let mut services_of_ip: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut all_address_services: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let host_of_service: HashMap<Uuid, Uuid> = data
        .services
        .iter()
        .map(|s| (s.service.id, s.service.base.host_id))
        .collect();
    for binding in &data.bindings {
        let services = match binding.ip_address_id() {
            Some(ip) => services_of_ip.entry(ip).or_default(),
            None => match host_of_service.get(&binding.base.service_id) {
                Some(host) => all_address_services.entry(*host).or_default(),
                None => continue,
            },
        };
        if !services.contains(&binding.base.service_id) {
            services.push(binding.base.service_id);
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
                    // A port stands for the address it holds. The device cabled to it is a separate
                    // entity the port only reaches.
                    ElementEntityType::Interface { interface_id } => {
                        related.extend(ip_of_interface.get(interface_id));
                    }
                    // An IP card names its host and draws its services as badges.
                    ElementEntityType::IPAddress { ip_address_id, .. } => {
                        related.push(*host_id);
                        related.extend(
                            ip_address_id
                                .and_then(|ip| services_of_ip.get(&ip))
                                .into_iter()
                                .flatten(),
                        );
                        related.extend(all_address_services.get(host_id).into_iter().flatten());
                    }
                    // A service card draws its service only: its host has a card of its own.
                    ElementEntityType::Service {} => {}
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
        interface_neighbors::r#impl::base::{InterfaceNeighborRow, Neighbor},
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
    /// address search lights only the interface holding it. Drawn without the NAS, the switch ports
    /// cabled to it stand for none of the NAS: neither its addresses nor the NAS itself.
    #[test]
    fn a_port_stands_only_for_what_it_holds() {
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
        assert!(node_entities(&switch_only, &data).is_empty());
    }

    /// A host matched on one of its services names that service, so the cards of its other
    /// services, drawn beside the host's own card, don't stand for the host.
    #[test]
    fn a_service_card_stands_for_its_service_only() {
        let card = Node::element(
            Uuid::new_v4(),
            Uuid::nil(),
            NAS,
            ElementEntityType::Service {},
        );
        assert!(node_entities(&[card], &TopologyData::default()).is_empty());
    }
}

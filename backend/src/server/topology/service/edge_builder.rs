use itertools::Itertools;
use petgraph::{Graph, graph::NodeIndex};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use uuid::Uuid;

use crate::server::{
    dependencies::r#impl::{base::Dependency, types::DependencyType},
    interfaces::r#impl::base::{Interface, Neighbor, if_type},
    services::r#impl::{
        base::Service,
        definitions::{ServiceDefinitionExt, VirtualizationRole},
    },
    topology::{
        service::{context::TopologyContext, fdb::LearnedHost},
        types::{
            edges::{DiscoveryProtocol, Edge, EdgeHandle, EdgeType, EdgeViewConfig},
            grouping::GroupingConfig,
            nodes::Node,
        },
    },
};

pub struct EdgeBuilder;

impl EdgeBuilder {
    /// Create dependency edges (connecting services in a dependency's service chain)
    pub fn create_dependency_edges(ctx: &TopologyContext) -> Vec<Edge> {
        ctx.dependencies
            .iter()
            .flat_map(|dependency| {
                let binding_ids = dependency.binding_ids();
                match &dependency.base.dependency_type {
                    DependencyType::RequestPath => binding_ids
                        .windows(2)
                        .filter_map(|window| {
                            EdgeBuilder::edge_from_service_bindings(
                                ctx, window[0], window[1], dependency,
                            )
                        })
                        .collect::<Vec<Edge>>(),
                    DependencyType::HubAndSpoke => {
                        let mut binding_ids = binding_ids.clone();
                        binding_ids.reverse();
                        if let Some(hub_binding_id) = binding_ids.pop() {
                            return binding_ids
                                .iter()
                                .filter_map(|spoke_binding| {
                                    EdgeBuilder::edge_from_service_bindings(
                                        ctx,
                                        hub_binding_id,
                                        *spoke_binding,
                                        dependency,
                                    )
                                })
                                .collect::<Vec<Edge>>();
                        }
                        Vec::new()
                    }
                }
            })
            .collect()
    }

    /// Create edges to connect a host that virtualizes containers via Docker
    /// to the containerized services on Docker bridge subnets.
    ///
    /// Each edge names the containerized services it stands for, so the inspector lists
    /// exactly that set rather than re-deriving it from an endpoint the frontend may have
    /// elevated onto a subnet box.
    pub fn create_containerized_service_edges(
        ctx: &TopologyContext,
        grouping: &GroupingConfig,
    ) -> Vec<Edge> {
        let mut docker_service_to_containerized_service_ids: HashMap<Uuid, Vec<Uuid>> =
            HashMap::new();

        ctx.services.iter().for_each(|s| {
            // Any container-runtime manager (Docker, Podman, …), read off the column rather
            // than a variant.
            if let Some(runtime_service_id) = s.base.virtualization_service_id {
                let entry = docker_service_to_containerized_service_ids
                    .entry(runtime_service_id)
                    .or_default();
                if !entry.contains(&s.id) {
                    entry.push(s.id);
                }
            }
        });

        ctx.services
            .iter()
            .filter(|s| {
                docker_service_to_containerized_service_ids
                    .keys()
                    .contains(&s.id)
            })
            .filter_map(|s| {
                let host = ctx.get_host_by_id(s.base.host_id)?;
                let origin_ip_address =
                    ctx.get_first_non_container_bridge_ip_address_for_host(host.id)?;
                Some((s, host, origin_ip_address))
            })
            .flat_map(|(s, host, origin_ip_address)| {
                // Bridge-subnet IP addresses on this host, with the subnet each sits in.
                let bridge_ips: HashMap<Uuid, (Uuid, IpAddr)> = ctx
                    .get_ip_addresses_for_host(host.id)
                    .iter()
                    .filter_map(|i| {
                        let subnet = ctx.get_subnet_by_id(i.base.subnet_id)?;
                        subnet
                            .base
                            .subnet_type()
                            .is_container_bridge()
                            .then_some((i.id, (subnet.id, i.base.ip_address)))
                    })
                    .collect();

                // One edge per bridge subnet the runtime's containers actually sit in, rather
                // than one per container. A container attached to several subnets would
                // otherwise anchor to whichever of its bindings came first, leaving every other
                // subnet it belongs to with no connection to its host. Edge count now scales
                // with subnets-per-host instead of containers-per-host, and each edge elevates
                // onto the subnet container (which accepts edges) rather than an element card.
                // The lowest address in each subnet is the representative, so the target is
                // stable across renders instead of following binding order.
                let mut target_by_subnet: BTreeMap<Uuid, (IpAddr, Uuid)> = BTreeMap::new();
                // The containers reachable on each of those subnets — what the edge represents.
                let mut containers_by_subnet: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
                // Every (bridge subnet, address) a container is actually attached at, keyed so
                // iteration is deterministic. Needed for the views where subnets are not
                // containers and each attachment has to carry its own edge.
                let mut containers_by_attachment: BTreeMap<(Uuid, Uuid), Vec<Uuid>> =
                    BTreeMap::new();
                for containerized_id in docker_service_to_containerized_service_ids
                    .get(&s.id)
                    .unwrap_or(&Vec::new())
                {
                    let Some(containerized) = ctx.get_service_by_id(*containerized_id) else {
                        continue;
                    };
                    for ip_address_id in containerized
                        .base
                        .bindings
                        .iter()
                        .filter_map(|b| b.ip_address_id())
                    {
                        let Some((subnet_id, address)) = bridge_ips.get(&ip_address_id) else {
                            continue;
                        };
                        let candidate = (*address, ip_address_id);
                        target_by_subnet
                            .entry(*subnet_id)
                            .and_modify(|current| {
                                if candidate < *current {
                                    *current = candidate;
                                }
                            })
                            .or_insert(candidate);
                        let containers = containers_by_subnet.entry(*subnet_id).or_default();
                        if !containers.contains(containerized_id) {
                            containers.push(*containerized_id);
                        }
                        let at_address = containers_by_attachment
                            .entry((*subnet_id, ip_address_id))
                            .or_default();
                        if !at_address.contains(containerized_id) {
                            at_address.push(*containerized_id);
                        }
                    }
                }

                // With bridges merged, every one of this runtime's subnets renders as a single
                // box, so the per-subnet edges would stack into identical overlapping lines on
                // it. Collapse them into the one edge the user actually sees, carrying the
                // union of what those subnets hold.
                let per_edge: Vec<(Uuid, Vec<Uuid>, Vec<Uuid>)> =
                    if grouping.should_group_container_bridges() {
                        let Some((_, target)) = target_by_subnet.values().min().copied() else {
                            return Vec::new();
                        };
                        let mut containers: Vec<Uuid> = Vec::new();
                        for subnet_containers in containers_by_subnet.values() {
                            for id in subnet_containers {
                                if !containers.contains(id) {
                                    containers.push(*id);
                                }
                            }
                        }
                        vec![(
                            target,
                            target_by_subnet.keys().copied().collect(),
                            containers,
                        )]
                    } else if grouping.subnets_are_containers() {
                        target_by_subnet
                            .iter()
                            .map(|(subnet_id, (_, target))| {
                                (
                                    *target,
                                    vec![*subnet_id],
                                    containers_by_subnet
                                        .get(subnet_id)
                                        .cloned()
                                        .unwrap_or_default(),
                                )
                            })
                            .collect()
                    } else {
                        // Subnets are not containers here, so there is no shared box for one
                        // representative address to stand for the rest — each attachment needs
                        // its own edge, or every container that is not the representative
                        // renders unconnected to the runtime that owns it.
                        containers_by_attachment
                            .iter()
                            .map(|((subnet_id, ip_address_id), containers)| {
                                (*ip_address_id, vec![*subnet_id], containers.clone())
                            })
                            .collect()
                    };

                per_edge
                    .into_iter()
                    .map(|(target, subnet_ids, containerized_service_ids)| {
                        let is_multi_hop = ctx.edge_is_multi_hop(&origin_ip_address.id, &target);

                        Edge {
                            id: Uuid::new_v4(),
                            source: origin_ip_address.id,
                            target,
                            edge_type: EdgeType::ContainerRuntime {
                                service_id: s.id,
                                host_id: host.id,
                                subnet_ids,
                                containerized_service_ids,
                            },
                            label: Some(format!(
                                "{} on {}",
                                s.base.name,
                                ctx.host_container_header(host).unwrap_or_default()
                            )),
                            source_handle: EdgeHandle::Bottom,
                            target_handle: EdgeHandle::Top,
                            is_multi_hop,
                            view_config: EdgeViewConfig::default(),
                            endpoint_labels: None,
                            relation_key: None,
                        }
                    })
                    .collect::<Vec<Edge>>()
            })
            .collect()
    }

    /// Tie together the addresses of a container that sits on several of its host's
    /// container-bridge subnets, so a multi-attached container reads as one thing rather than as
    /// unrelated cards in separate subnet boxes.
    ///
    /// Hub-and-spoke from the container's lowest address rather than a mesh: a container on N
    /// subnets produces N-1 edges instead of N(N-1)/2, and anchoring on the lowest address keeps
    /// the shape stable across renders.
    pub fn create_same_container_edges(ctx: &TopologyContext) -> Vec<Edge> {
        ctx.services
            .iter()
            .filter(|s| s.base.virtualization_metadata.is_some())
            .flat_map(|containerized| {
                // Addresses of this container that sit on one of its host's bridge subnets.
                let mut bridge_addresses: Vec<(IpAddr, Uuid)> = containerized
                    .base
                    .bindings
                    .iter()
                    .filter_map(|b| b.ip_address_id())
                    .unique()
                    .filter_map(|ip_address_id| {
                        let ip_address = ctx.get_ip_address_by_id(Some(ip_address_id))?;
                        let subnet = ctx.get_subnet_by_id(ip_address.base.subnet_id)?;
                        subnet
                            .base
                            .subnet_type()
                            .is_container_bridge()
                            .then_some((ip_address.base.ip_address, ip_address_id))
                    })
                    .collect();

                // Nothing to tie together unless it spans more than one.
                if bridge_addresses.len() < 2 {
                    return Vec::new();
                }
                bridge_addresses.sort();

                let (_, anchor) = bridge_addresses[0];
                bridge_addresses[1..]
                    .iter()
                    .map(|(_, target)| Edge {
                        id: Uuid::new_v4(),
                        source: anchor,
                        target: *target,
                        edge_type: EdgeType::SameContainer {
                            service_id: containerized.id,
                        },
                        label: Some(containerized.base.name.clone()),
                        source_handle: EdgeHandle::Bottom,
                        target_handle: EdgeHandle::Top,
                        is_multi_hop: ctx.edge_is_multi_hop(&anchor, target),
                        view_config: EdgeViewConfig::default(),
                        endpoint_labels: None,
                        relation_key: None,
                    })
                    .collect::<Vec<Edge>>()
            })
            .collect()
    }

    /// The edge type joining a guest host to the service that virtualizes it, by that service's
    /// role: a hypervisor's VM or LXC guest gets a Hypervisor edge, a container runtime's
    /// container host a ContainerRuntime edge, a guest's network identity a NetworkIdentity edge.
    /// A container host is not a containerized service, so the runtime edge to one names no
    /// `containerized_service_ids`.
    fn guest_edge_type(manager: &Service, subnet_ids: Vec<Uuid>) -> EdgeType {
        match manager.base.service_definition.virtualization_role() {
            Some(VirtualizationRole::ContainerRuntime { .. }) => EdgeType::ContainerRuntime {
                host_id: manager.base.host_id,
                service_id: manager.id,
                subnet_ids,
                containerized_service_ids: Vec::new(),
            },
            Some(VirtualizationRole::IdentityHost { .. }) => EdgeType::NetworkIdentity {
                identities_service_id: manager.id,
            },
            Some(VirtualizationRole::Hypervisor { .. }) | None => EdgeType::Hypervisor {
                hypervisor_service_id: manager.id,
            },
        }
    }

    /// The addresses a manager's guest edges start from: those its service binds, or for a
    /// Network Identities service, which binds nothing and stands for its whole host, the host's
    /// own addresses. An identity's edge then runs from the guest's address on each subnet the
    /// two share.
    fn guest_edge_hub_addresses(ctx: &TopologyContext, manager: &Service) -> Vec<Uuid> {
        match manager.base.service_definition.virtualization_role() {
            Some(VirtualizationRole::IdentityHost { .. }) => ctx
                .get_ip_addresses_for_host(manager.base.host_id)
                .into_iter()
                .map(|i| i.id)
                .collect(),
            _ => manager
                .base
                .bindings
                .iter()
                .filter_map(|b| b.ip_address_id())
                .collect(),
        }
    }

    // Create edges to connect a host that virtualizes other hosts as guests (VMs, LXC
    // containers, container hosts, network identities)
    pub fn create_vm_host_edges(ctx: &TopologyContext) -> Vec<Edge> {
        // Proxmox service interface binding that is present for a given subnet.
        // There could be multiple host ip_addresses with a given subnet, we arbitrarily choose the first one so there's
        // one clustering hub rather than multiple hubs
        // (subnet_id, proxmox_service_id) : (ip_address_id)
        let mut subnet_to_promxox_host_ip_address_id: HashMap<(Uuid, Uuid), Uuid> = HashMap::new();

        // Hosts VMs managed by a given proxmox service
        let mut vm_host_id_to_proxmox_service: HashMap<Uuid, Uuid> = HashMap::new();

        ctx.hosts.iter().for_each(|h| {
            // Any host-level virtualization manager (Proxmox, vCenter, ESXi, …), read off the
            // column rather than a variant.
            if let Some(vm_manager_service_id) = h.base.virtualization_service_id {
                // Create mapping between subnet and hypervisor interface(s) on that subnet
                if let Some(promxox_service) = ctx.get_service_by_id(vm_manager_service_id) {
                    Self::guest_edge_hub_addresses(ctx, promxox_service)
                        .into_iter()
                        .for_each(|i| {
                            if let Some(subnet) = ctx.get_subnet_from_ip_address_id(i)
                                && !subnet_to_promxox_host_ip_address_id
                                    .contains_key(&(subnet.id, promxox_service.id))
                            {
                                subnet_to_promxox_host_ip_address_id
                                    .entry((subnet.id, promxox_service.id))
                                    .insert_entry(i);
                            }
                        });
                }

                vm_host_id_to_proxmox_service.insert(h.id, vm_manager_service_id);
            }
        });

        // Creates edges between interface that proxmox service has on a given subnet with ip_addresses that the virtualized host has on the subnet
        ctx.hosts
            .iter()
            .flat_map(|h| {
                if let Some(proxmox_service_id) = vm_host_id_to_proxmox_service.get(&h.id) {
                    let host_interfaces = ctx.get_ip_addresses_for_host(h.id);
                    return host_interfaces
                        .into_iter()
                        .filter_map(|i| {
                            if let Some(proxmox_service_ip_address_id) =
                                subnet_to_promxox_host_ip_address_id
                                    .get(&(i.base.subnet_id, *proxmox_service_id))
                            {
                                let is_multi_hop =
                                    ctx.edge_is_multi_hop(proxmox_service_ip_address_id, &i.id);

                                return Some(Edge {
                                    id: Uuid::new_v4(),
                                    source: *proxmox_service_ip_address_id,
                                    target: i.id,
                                    edge_type: Self::guest_edge_type(
                                        ctx.get_service_by_id(*proxmox_service_id)?,
                                        vec![i.base.subnet_id],
                                    ),
                                    label: None,
                                    source_handle: EdgeHandle::Bottom,
                                    target_handle: EdgeHandle::Top,
                                    is_multi_hop,
                                    view_config: EdgeViewConfig::default(),
                                    endpoint_labels: None,
                                    relation_key: None,
                                });
                            }
                            None
                        })
                        .collect();
                }
                Vec::new()
            })
            .collect()
    }

    /// Create host-level guest edges (hypervisor host → VM host, runtime host → container host).
    /// Unlike `create_vm_host_edges` which uses interface IDs, this uses host IDs
    /// as source/target for views where elements are hosts (e.g. Infrastructure).
    pub fn create_vm_host_edges_by_host(ctx: &TopologyContext) -> Vec<Edge> {
        ctx.hosts
            .iter()
            .filter_map(|h| {
                let vm_manager_service_id = h.base.virtualization_service_id?;
                let proxmox_service = ctx.get_service_by_id(vm_manager_service_id)?;
                Some(Edge {
                    id: Uuid::new_v4(),
                    source: proxmox_service.base.host_id,
                    target: h.id,
                    edge_type: Self::guest_edge_type(proxmox_service, Vec::new()),
                    label: None,
                    source_handle: EdgeHandle::Bottom,
                    target_handle: EdgeHandle::Top,
                    is_multi_hop: false,
                    view_config: EdgeViewConfig::default(),
                    endpoint_labels: None,
                    relation_key: None,
                })
            })
            .collect()
    }

    /// Create interface edges (connecting multiple ip_addresses on the same host)
    ///
    /// A network-identity host gets none: each of its addresses already has a NetworkIdentity
    /// edge to the guest's address on the same subnet, and the guest's own SameHost edges join
    /// those. Drawing them as well gives one line per identity between the same two subnets.
    pub fn create_interface_edges(ctx: &TopologyContext) -> Vec<Edge> {
        ctx.hosts
            .iter()
            .filter(|host| {
                !host
                    .base
                    .virtualization_service_id
                    .and_then(|id| ctx.get_service_by_id(id))
                    .is_some_and(|manager| {
                        matches!(
                            manager.base.service_definition.virtualization_role(),
                            Some(VirtualizationRole::IdentityHost { .. })
                        )
                    })
            })
            .flat_map(|host| {
                let host_interfaces = ctx.get_ip_addresses_for_host(host.id);

                // Use the first non-container-bridge interface as the origin
                // This ensures we don't try to create edges FROM a container-bridge interface
                if let Some(origin_ip_address) =
                    ctx.get_first_non_container_bridge_ip_address_for_host(host.id)
                {
                    host_interfaces
                        .iter()
                        .filter(|ip_address| ip_address.id != origin_ip_address.id)
                        .filter_map(|ip_address| {
                            let source_subnet =
                                ctx.get_subnet_by_id(origin_ip_address.base.subnet_id);
                            let target_subnet = ctx.get_subnet_by_id(ip_address.base.subnet_id);

                            if let Some(source_subnet) = source_subnet
                                && source_subnet.base.subnet_type().is_container_bridge()
                            {
                                return None;
                            }

                            if let Some(target_subnet) = target_subnet
                                && target_subnet.base.subnet_type().is_container_bridge()
                            {
                                return None;
                            }

                            let is_multi_hop =
                                ctx.edge_is_multi_hop(&origin_ip_address.id, &ip_address.id);

                            // Hide label if both ip_addresses are on the same subnet
                            let label =
                                if origin_ip_address.base.subnet_id == ip_address.base.subnet_id {
                                    None
                                } else {
                                    ctx.host_container_header(host)
                                };

                            Some(Edge {
                                id: Uuid::new_v4(),
                                source: origin_ip_address.id,
                                target: ip_address.id,
                                edge_type: EdgeType::SameHost { host_id: host.id },
                                label,
                                source_handle: EdgeHandle::Bottom,
                                target_handle: EdgeHandle::Top,
                                is_multi_hop,
                                view_config: EdgeViewConfig::default(),
                                endpoint_labels: None,
                                relation_key: None,
                            })
                        })
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                }
            })
            .collect()
    }

    /// Create physical link edges from LLDP/CDP neighbor discovery
    /// Only creates edges when both endpoints have associated ip_addresses (nodes)
    ///
    /// Two dedup passes, not one. The first collapses two reports of the same *interface* pair
    /// (A→B and B→A). The second collapses onto the resolved *ip_address* pair: GH #701 lets a
    /// port anchor several adjacencies, so two distinct interface pairs between the same host
    /// pair can now both survive the first dedup and then resolve onto the same ip pair via
    /// `resolve_ip_address_for_interface`'s single-IP-host fallback — previously impossible, since
    /// a port could anchor at most one edge.
    pub fn create_physical_link_edges(ctx: &TopologyContext) -> Vec<Edge> {
        // Track processed pairs to avoid duplicate edges (A→B and B→A)
        let mut processed_interface_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();
        let mut processed_ip_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();

        ctx.get_interfaces_with_neighbor()
            .into_iter()
            .filter_map(|row| {
                let source_id = row.interface_id;
                // Get the target Interface ID from resolved neighbor
                let target_interface_id = match row.neighbor {
                    Neighbor::Interface(id) => id,
                    Neighbor::Host(_) => return None, // Already filtered by get_interfaces_with_neighbor
                };

                // Skip if we've already processed this pair (in either direction)
                let pair_key = if source_id < target_interface_id {
                    (source_id, target_interface_id)
                } else {
                    (target_interface_id, source_id)
                };

                if !processed_interface_pairs.insert(pair_key) {
                    return None;
                }

                let source_entry = ctx.get_interface_by_id(source_id)?;
                // Resolve interface IDs with single-interface host fallback
                let source_ip_address_id = ctx.resolve_ip_address_for_interface(source_entry)?;
                let target_entry = ctx.get_interface_by_id(target_interface_id)?;
                let target_ip_address_id = ctx.resolve_ip_address_for_interface(target_entry)?;

                let ip_pair_key = if source_ip_address_id < target_ip_address_id {
                    (source_ip_address_id, target_ip_address_id)
                } else {
                    (target_ip_address_id, source_ip_address_id)
                };
                if !processed_ip_pairs.insert(ip_pair_key) {
                    return None;
                }

                let is_multi_hop =
                    ctx.edge_is_multi_hop(&source_ip_address_id, &target_ip_address_id);

                // Build label from port descriptions: "Gi0/1 ↔ Gi0/2"
                let label = Some(format!(
                    "{} ↔ {}",
                    source_entry.display_name(),
                    target_entry.display_name()
                ));

                let protocol = ctx.neighbor_row_protocol(row);

                Some(Edge {
                    id: Uuid::new_v4(),
                    source: source_ip_address_id,
                    target: target_ip_address_id,
                    edge_type: EdgeType::PhysicalLink {
                        source_entity_id: source_entry.id,
                        target_entity_id: target_entry.id,
                        protocol,
                        speed_bps: Vec::new(),
                        neighbor_seen_at: None,
                    },
                    label,
                    source_handle: EdgeHandle::Bottom,
                    target_handle: EdgeHandle::Top,
                    is_multi_hop,
                    view_config: EdgeViewConfig::default(),
                    endpoint_labels: None,
                    relation_key: None,
                })
            })
            .collect()
    }

    /// Order-independent key for a pair of hosts, so an adjacency reported from either end
    /// collapses to one entry.
    pub(crate) fn host_pair_key(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
        if a < b { (a, b) } else { (b, a) }
    }

    /// The host pairs `edges` already joins with a port-precise `PhysicalLink`. Pass to
    /// `create_neighbor_link_edges` so the approximate edge is not drawn over the exact one.
    pub fn physical_link_host_pairs(
        ctx: &TopologyContext,
        edges: &[Edge],
    ) -> HashSet<(Uuid, Uuid)> {
        edges
            .iter()
            .filter_map(|edge| match &edge.edge_type {
                EdgeType::PhysicalLink {
                    source_entity_id,
                    target_entity_id,
                    ..
                } => {
                    let source = ctx.get_interface_by_id(*source_entity_id)?;
                    let target = ctx.get_interface_by_id(*target_entity_id)?;
                    Some(Self::host_pair_key(
                        source.base.host_id,
                        target.base.host_id,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    /// Create port-to-device adjacency edges for neighbours that resolved to a host but not to
    /// one of its ports. Without these the neighbour contributes nothing to the graph at all and
    /// the device it identifies never appears (GH #649).
    ///
    /// `node_for_port` maps the local port to the node the calling view anchors the edge on (the
    /// port itself where the view draws ports, its device's node where it does not), and
    /// `node_for_host` the far device to its node. Each view renders against its own node-id
    /// space, so the caller owns both mappings. One edge per pair of nodes: in a view that draws
    /// ports, each port linked to the device draws its own, and in one that draws only devices
    /// they share one. Two devices whose host-level rows name each other describe one cable seen
    /// from both ends, so the second direction draws nothing. `linked_host_pairs` are pairs
    /// already joined by a `PhysicalLink`: the precise edge supersedes the approximate one, so
    /// those are skipped rather than drawn on top of it.
    pub fn create_neighbor_link_edges(
        ctx: &TopologyContext,
        node_for_port: impl Fn(&Interface) -> Uuid,
        node_for_host: impl Fn(Uuid) -> Uuid,
        linked_host_pairs: &HashSet<(Uuid, Uuid)>,
    ) -> Vec<Edge> {
        let mut drawn_nodes: HashSet<(Uuid, Uuid)> = HashSet::new();
        let mut drawn_directions: HashSet<(Uuid, Uuid)> = HashSet::new();

        let mut rows = ctx.get_interfaces_with_host_neighbor();
        rows.sort_by_key(|row| (row.interface_id, row.id));
        rows.into_iter()
            .filter_map(|row| {
                let target_host_id = match row.neighbor {
                    Neighbor::Host(id) => id,
                    Neighbor::Interface(_) => return None, // Already filtered by get_interfaces_with_host_neighbor
                };
                let source_entry = ctx.get_interface_by_id(row.interface_id)?;
                let source_host_id = source_entry.base.host_id;
                if source_host_id == target_host_id {
                    return None;
                }

                // Both ends must be in this topology, or the edge dangles.
                ctx.get_host_by_id(source_host_id)?;
                let target_host = ctx.get_host_by_id(target_host_id)?;

                if linked_host_pairs.contains(&Self::host_pair_key(source_host_id, target_host_id))
                    || drawn_directions.contains(&(target_host_id, source_host_id))
                {
                    return None;
                }
                let source = node_for_port(source_entry);
                let target = node_for_host(target_host_id);
                if !drawn_nodes.insert(Self::host_pair_key(source, target)) {
                    return None;
                }
                drawn_directions.insert((source_host_id, target_host_id));

                let protocol = ctx.neighbor_row_protocol(row);

                let endpoint_labels = [
                    source_entry.display_name(),
                    ctx.host_container_header(target_host).unwrap_or_default(),
                ];
                Some(Edge {
                    id: Uuid::new_v4(),
                    source,
                    target,
                    edge_type: EdgeType::NeighborLink {
                        source_host_id,
                        source_interface_id: source_entry.id,
                        target_host_id,
                        protocol,
                    },
                    label: Some(endpoint_labels.join(" ↔ ")),
                    endpoint_labels: Some(endpoint_labels),
                    source_handle: EdgeHandle::Bottom,
                    target_handle: EdgeHandle::Top,
                    is_multi_hop: false,
                    view_config: EdgeViewConfig::default(),
                    relation_key: None,
                })
            })
            .collect()
    }

    /// Links a switch's forwarding table learned: a port that learned a known device's MAC, to the
    /// device's port. Drawn as the same `PhysicalLink` LLDP/CDP links use, carrying
    /// `ForwardingTable` as the evidence, since the device may sit further behind the port than a
    /// cable away.
    ///
    /// The device's port is the interface carrying the MAC or holding the address that does. A
    /// device with neither gets one minted by the forwarding-table pass, so until that pass runs it
    /// has no link here. `joined_host_pairs` are pairs already linked port to port by LLDP/CDP, and
    /// `joined_port_hosts` (port, device) pairs a host-level adjacency already draws on that port:
    /// that evidence is stronger, so those are skipped.
    pub fn create_forwarding_table_edges(
        ctx: &TopologyContext,
        joined_host_pairs: &HashSet<(Uuid, Uuid)>,
        joined_port_hosts: &HashSet<(Uuid, Uuid)>,
    ) -> Vec<Edge> {
        let mut processed_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();
        let mut ports: Vec<(&Uuid, &Vec<LearnedHost>)> = ctx.learned_by_port.iter().collect();
        ports.sort_by_key(|(port_id, _)| **port_id);

        let mut edges = Vec::new();
        for (port_id, learned) in ports {
            let Some(port) = ctx.get_interface_by_id(*port_id) else {
                continue;
            };
            for device in learned {
                let Some(target_port) = device
                    .interface_ids
                    .iter()
                    .find_map(|id| ctx.get_interface_by_id(*id))
                else {
                    continue;
                };
                let pair_key = Self::host_pair_key(port.base.host_id, device.host_id);
                if joined_host_pairs.contains(&pair_key)
                    || joined_port_hosts.contains(&(port.id, device.host_id))
                    || !processed_pairs.insert(pair_key)
                {
                    continue;
                }
                let endpoint_labels = [port.display_name(), target_port.display_name()];
                // A link partner's radio, listed here for the devices reached through the
                // partner, is associated to them rather than cabled.
                let edge_type = if port.base.if_type == Some(if_type::IEEE80211) {
                    EdgeType::WirelessLink {
                        source_entity_id: port.id,
                        target_entity_id: target_port.id,
                    }
                } else {
                    EdgeType::PhysicalLink {
                        source_entity_id: port.id,
                        target_entity_id: target_port.id,
                        protocol: DiscoveryProtocol::ForwardingTable,
                        speed_bps: Vec::new(),
                        neighbor_seen_at: None,
                    }
                };
                edges.push(Edge {
                    id: Uuid::new_v4(),
                    source: port.id,
                    target: target_port.id,
                    edge_type,
                    label: Some(endpoint_labels.join(" ↔ ")),
                    endpoint_labels: Some(endpoint_labels),
                    source_handle: EdgeHandle::Bottom,
                    target_handle: EdgeHandle::Top,
                    is_multi_hop: false,
                    view_config: EdgeViewConfig::default(),
                    relation_key: None,
                });
            }
        }
        edges
    }

    /// Devices a port learned behind its link partner, when the partner has no Wi-Fi interface to
    /// draw them from: one edge from the partner's node to each device's port. See
    /// `fdb::learned_placement`. `joined_host_pairs` are pairs already linked by stronger evidence,
    /// skipped as in [`Self::create_forwarding_table_edges`].
    pub fn create_reached_through_edges(
        ctx: &TopologyContext,
        node_for_host: impl Fn(Uuid) -> Uuid,
        joined_host_pairs: &HashSet<(Uuid, Uuid)>,
    ) -> Vec<Edge> {
        let mut processed_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();
        let mut partners: Vec<(&Uuid, &Vec<LearnedHost>)> =
            ctx.learned_through_host.iter().collect();
        partners.sort_by_key(|(host_id, _)| **host_id);

        let mut edges = Vec::new();
        for (via_host_id, learned) in partners {
            let Some(via_host) = ctx.get_host_by_id(*via_host_id) else {
                continue;
            };
            for device in learned {
                let Some(target_port) = device
                    .interface_ids
                    .iter()
                    .find_map(|id| ctx.get_interface_by_id(*id))
                else {
                    continue;
                };
                let pair_key = Self::host_pair_key(*via_host_id, device.host_id);
                if joined_host_pairs.contains(&pair_key) || !processed_pairs.insert(pair_key) {
                    continue;
                }
                let endpoint_labels = [
                    ctx.host_container_header(via_host).unwrap_or_default(),
                    target_port.display_name(),
                ];
                edges.push(Edge {
                    id: Uuid::new_v4(),
                    source: node_for_host(*via_host_id),
                    target: target_port.id,
                    edge_type: EdgeType::ReachedThrough {
                        via_host_id: *via_host_id,
                        target_entity_id: target_port.id,
                    },
                    label: Some(endpoint_labels.join(" ↔ ")),
                    endpoint_labels: Some(endpoint_labels),
                    source_handle: EdgeHandle::Bottom,
                    target_handle: EdgeHandle::Top,
                    is_multi_hop: false,
                    view_config: EdgeViewConfig::default(),
                    relation_key: None,
                });
            }
        }
        edges
    }

    /// Add edges to a petgraph Graph
    pub fn add_edges_to_graph(
        graph: &mut Graph<Node, Edge>,
        node_indices: &HashMap<Uuid, NodeIndex>,
        edges: Vec<Edge>,
    ) {
        for edge in edges {
            if let (Some(&src_idx), Some(&tgt_idx)) = (
                node_indices.get(&edge.source),
                node_indices.get(&edge.target),
            ) {
                graph.add_edge(src_idx, tgt_idx, edge);
            }
        }
    }

    pub fn edge_from_service_bindings(
        ctx: &TopologyContext,
        source_id: Uuid,
        target_id: Uuid,
        dependency: &Dependency,
    ) -> Option<Edge> {
        let source_ip_address = ctx.services.iter().find_map(|s| {
            if let Some(source_binding) = s.get_binding(source_id) {
                return Some(source_binding.ip_address_id());
            }
            None
        });

        let target_ip_address = ctx.services.iter().find_map(|s| {
            if let Some(target_binding) = s.get_binding(target_id) {
                return Some(target_binding.ip_address_id());
            }
            None
        });

        let (Some(Some(source_ip_address)), Some(Some(target_ip_address))) =
            (source_ip_address, target_ip_address)
        else {
            return None;
        };

        let is_multi_hop = ctx.edge_is_multi_hop(&source_ip_address, &target_ip_address);

        // If edge is intra-subnet, don't label - gets too messy
        let label = if ctx
            .get_subnet_from_ip_address_id(source_ip_address)
            .map(|s| s.id)
            == ctx
                .get_subnet_from_ip_address_id(target_ip_address)
                .map(|s| s.id)
        {
            None
        } else {
            Some(dependency.base.name.to_string())
        };

        Some(Edge {
            id: Uuid::new_v4(),
            source: source_ip_address,
            target: target_ip_address,
            edge_type: match dependency.base.dependency_type {
                DependencyType::HubAndSpoke => EdgeType::HubAndSpoke {
                    source_id,
                    target_id,
                    dependency_id: dependency.id,
                },
                DependencyType::RequestPath => EdgeType::RequestPath {
                    source_id,
                    target_id,
                    dependency_id: dependency.id,
                },
            },
            label,
            source_handle: EdgeHandle::Bottom,
            target_handle: EdgeHandle::Top,
            is_multi_hop,
            view_config: EdgeViewConfig::default(),
            endpoint_labels: None,
            relation_key: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::bindings::r#impl::base::Binding;
    use crate::server::hosts::r#impl::base::{Host, HostBase};
    use crate::server::hosts::r#impl::name::{HostName, HostNameSources};
    use crate::server::ip_addresses::r#impl::base::{IPAddress, IPAddressBase};
    use crate::server::services::r#impl::base::{Service, ServiceBase};
    use crate::server::services::r#impl::virtualization::{
        DockerVirtualization, ServiceVirtualization,
    };
    use crate::server::shared::attribution::AttributeSource;
    use crate::server::subnets::r#impl::base::{Subnet, SubnetBase};
    use crate::server::subnets::r#impl::base::{SubnetCidr, SubnetCidrValue};
    use crate::server::subnets::r#impl::base::{SubnetName, SubnetTypeAttributed};
    use crate::server::subnets::r#impl::types::SubnetType;
    use crate::server::topology::service::context::TopologyContext;
    use crate::server::topology::types::base::TopologyOptions;
    use crate::server::topology::types::grouping::{ContainerRule, IdentifiedRule};
    use crate::server::topology::types::views::TopologyView;
    use cidr::{IpCidr, Ipv4Cidr};
    use std::net::Ipv4Addr;

    /// Bridges rendered as their own boxes — one runtime edge per bridge subnet.
    ///
    /// `BySubnet` is what makes a subnet a container, and so what makes one representative
    /// address able to stand for every other member of it. The fixture used to leave
    /// `container_rules` empty, which described no view at all: nothing rendered subnets as
    /// boxes, yet the assertions expected the per-subnet collapsing that only a box justifies.
    fn ungrouped() -> GroupingConfig {
        GroupingConfig {
            container_rules: vec![IdentifiedRule::new(ContainerRule::BySubnet)],
            element_rules: vec![],
            element_sort: Default::default(),
        }
    }

    /// Elements grouped by application, as in the Application view — subnets are not containers,
    /// so there is no shared box and every attachment carries its own edge.
    fn by_application() -> GroupingConfig {
        GroupingConfig {
            container_rules: vec![IdentifiedRule::new(ContainerRule::ByApplication {
                tag_ids: vec![],
            })],
            element_rules: vec![],
            element_sort: Default::default(),
        }
    }

    /// Bridges merged into one box — one runtime edge for the box. Carries `BySubnet` too,
    /// because `MergeContainerBridges` only ever applies in the view that has it.
    fn merged() -> GroupingConfig {
        GroupingConfig {
            container_rules: vec![
                IdentifiedRule::new(ContainerRule::BySubnet),
                IdentifiedRule::new(ContainerRule::MergeContainerBridges),
            ],
            element_rules: vec![],
            element_sort: Default::default(),
        }
    }

    /// The containerized services an edge says it stands for.
    fn containerized_ids(edge: &Edge) -> Vec<Uuid> {
        match &edge.edge_type {
            EdgeType::ContainerRuntime {
                containerized_service_ids,
                ..
            } => containerized_service_ids.clone(),
            other => panic!("expected a ContainerRuntime edge, got {other:?}"),
        }
    }

    /// The bridge subnets an edge says it reaches.
    fn subnet_ids(edge: &Edge) -> Vec<Uuid> {
        match &edge.edge_type {
            EdgeType::ContainerRuntime { subnet_ids, .. } => subnet_ids.clone(),
            other => panic!("expected a ContainerRuntime edge, got {other:?}"),
        }
    }

    fn subnet(site_id: Uuid, name: &str, third_octet: u8, subnet_type: SubnetType) -> Subnet {
        Subnet {
            id: Uuid::new_v4(),
            base: SubnetBase {
                cidr: SubnetCidr::new(
                    SubnetCidrValue(IpCidr::V4(
                        Ipv4Cidr::new(Ipv4Addr::new(172, third_octet, 0, 0), 16).unwrap(),
                    )),
                    AttributeSource::DaemonSelfReport,
                ),
                site_id,
                name: SubnetName::unattributed(name.to_string()),
                subnet_type: SubnetTypeAttributed::unattributed(subnet_type),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn ip(site_id: Uuid, host_id: Uuid, subnet_id: Uuid, addr: Ipv4Addr) -> IPAddress {
        IPAddress {
            id: Uuid::new_v4(),
            base: IPAddressBase {
                site_id,
                host_id,
                subnet_id,
                ip_address: std::net::IpAddr::V4(addr),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// A container attached to several bridge subnets must connect its runtime to EVERY subnet it
    /// sits in. Anchoring one edge to the container's first binding left the other subnets with
    /// members but no link to their host — the box looked orphaned in the L3 view.
    #[test]
    fn runtime_edges_reach_every_bridge_subnet_a_container_sits_in() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let db_net = subnet(site_id, "db-net", 20, SubnetType::DockerBridge);
        let mgmt_net = subnet(site_id, "mgmt-net", 21, SubnetType::DockerBridge);

        let host_ip = ip(site_id, host_id, lan.id, Ipv4Addr::new(172, 30, 0, 5));
        let db_ip = ip(site_id, host_id, db_net.id, Ipv4Addr::new(172, 20, 0, 2));
        let mgmt_ip = ip(site_id, host_id, mgmt_net.id, Ipv4Addr::new(172, 21, 0, 2));

        let host = Host {
            id: host_id,
            base: HostBase {
                name: HostName::manual("docker-host".to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };

        let runtime = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "Docker".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };

        // One container, attached to both bridge subnets.
        let container = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "multi-attached".to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_name: Some("multi-attached".to_string()),
                        container_id: Some("abc123".to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(runtime.id),
                bindings: vec![
                    Binding::new_ip_address_serviceless(db_ip.id),
                    Binding::new_ip_address_serviceless(mgmt_ip.id),
                ],
                ..Default::default()
            },
            ..Default::default()
        };

        let container_id = container.id;
        let hosts = vec![host];
        let ip_addresses = vec![host_ip.clone(), db_ip.clone(), mgmt_ip.clone()];
        let subnets = vec![lan, db_net.clone(), mgmt_net.clone()];
        let services = vec![runtime, container];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let edges = EdgeBuilder::create_containerized_service_edges(&ctx, &ungrouped());

        let targets: HashSet<Uuid> = edges.iter().map(|e| e.target).collect();
        assert_eq!(
            targets,
            HashSet::from([db_ip.id, mgmt_ip.id]),
            "each bridge subnet the container sits in needs its own runtime edge"
        );
        assert!(
            edges.iter().all(|e| e.source == host_ip.id),
            "edges originate from the host's non-bridge address"
        );
        assert!(
            edges
                .iter()
                .all(|e| containerized_ids(e) == vec![container_id]),
            "the container sits in both subnets, so both edges stand for it"
        );

        // Merging the bridges into one box leaves one edge for it, standing for the same set.
        let merged_edges = EdgeBuilder::create_containerized_service_edges(&ctx, &merged());
        assert_eq!(
            merged_edges.len(),
            1,
            "merged bridges render as one box, so they get one edge"
        );
        assert_eq!(containerized_ids(&merged_edges[0]), vec![container_id]);
    }

    /// A container on several bridge subnets gets its addresses tied together, hub-and-spoke from
    /// the lowest — N-1 edges, not a mesh — so the same container reads as one thing across boxes.
    #[test]
    fn same_container_ties_a_containers_addresses_together() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let db_net = subnet(site_id, "db-net", 20, SubnetType::DockerBridge);
        let mgmt_net = subnet(site_id, "mgmt-net", 21, SubnetType::DockerBridge);
        let proxy_net = subnet(site_id, "proxy-net", 19, SubnetType::DockerBridge);

        // Lowest address is on proxy-net (172.19.x), so that is the anchor.
        let proxy_ip = ip(site_id, host_id, proxy_net.id, Ipv4Addr::new(172, 19, 0, 3));
        let db_ip = ip(site_id, host_id, db_net.id, Ipv4Addr::new(172, 20, 0, 3));
        let mgmt_ip = ip(site_id, host_id, mgmt_net.id, Ipv4Addr::new(172, 21, 0, 2));
        // A non-bridge address on the same host must not be tied in.
        let host_ip = ip(site_id, host_id, lan.id, Ipv4Addr::new(172, 30, 0, 5));

        let host = Host {
            id: host_id,
            base: HostBase {
                name: HostName::manual("docker-host".to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };
        let runtime_id = Uuid::new_v4();
        let container = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "multi-attached".to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_name: Some("multi-attached".to_string()),
                        container_id: Some("abc123".to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(runtime_id),
                bindings: vec![
                    Binding::new_ip_address_serviceless(db_ip.id),
                    Binding::new_ip_address_serviceless(mgmt_ip.id),
                    Binding::new_ip_address_serviceless(proxy_ip.id),
                    Binding::new_ip_address_serviceless(host_ip.id),
                ],
                ..Default::default()
            },
            ..Default::default()
        };

        let hosts = vec![host];
        let ip_addresses = vec![
            host_ip.clone(),
            proxy_ip.clone(),
            db_ip.clone(),
            mgmt_ip.clone(),
        ];
        let subnets = vec![lan, db_net, mgmt_net, proxy_net];
        let services = vec![container];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let edges = EdgeBuilder::create_same_container_edges(&ctx);

        assert_eq!(edges.len(), 2, "three subnets means two edges, not a mesh");
        assert!(
            edges.iter().all(|e| e.source == proxy_ip.id),
            "all edges anchor on the container's lowest address"
        );
        assert_eq!(
            edges.iter().map(|e| e.target).collect::<HashSet<_>>(),
            HashSet::from([db_ip.id, mgmt_ip.id])
        );
        assert!(
            !edges
                .iter()
                .any(|e| e.target == host_ip.id || e.source == host_ip.id),
            "the host's own non-bridge address is not part of the container"
        );
    }

    /// A container on a single bridge subnet has nothing to tie together.
    #[test]
    fn same_container_needs_more_than_one_subnet() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        let only = subnet(site_id, "only", 20, SubnetType::DockerBridge);
        let only_ip = ip(site_id, host_id, only.id, Ipv4Addr::new(172, 20, 0, 2));

        let host = Host {
            id: host_id,
            base: HostBase {
                name: HostName::manual("docker-host".to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };
        let container = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "single".to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_name: Some("single".to_string()),
                        container_id: Some("def456".to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(Uuid::new_v4()),
                bindings: vec![Binding::new_ip_address_serviceless(only_ip.id)],
                ..Default::default()
            },
            ..Default::default()
        };

        let hosts = vec![host];
        let ip_addresses = vec![only_ip];
        let subnets = vec![only];
        let services = vec![container];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        assert!(EdgeBuilder::create_same_container_edges(&ctx).is_empty());
    }

    /// Several containers sharing a subnet collapse to a single edge for it, so edge count tracks
    /// subnets on the host rather than containers on it.
    #[test]
    fn containers_sharing_a_subnet_produce_one_edge() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let shared = subnet(site_id, "shared", 20, SubnetType::DockerBridge);

        let host_ip = ip(site_id, host_id, lan.id, Ipv4Addr::new(172, 30, 0, 5));
        let first = ip(site_id, host_id, shared.id, Ipv4Addr::new(172, 20, 0, 2));
        let second = ip(site_id, host_id, shared.id, Ipv4Addr::new(172, 20, 0, 3));

        let host = Host {
            id: host_id,
            base: HostBase {
                name: HostName::manual("docker-host".to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };
        let runtime = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "Docker".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let runtime_id = runtime.id;
        let containerized = |name: &str, ip_id: Uuid| Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: name.to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_name: Some(name.to_string()),
                        container_id: Some(name.to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(runtime_id),
                bindings: vec![Binding::new_ip_address_serviceless(ip_id)],
                ..Default::default()
            },
            ..Default::default()
        };

        let hosts = vec![host];
        let ip_addresses = vec![host_ip.clone(), first.clone(), second.clone()];
        let subnets = vec![lan, shared];
        let services = vec![
            runtime,
            containerized("one", first.id),
            containerized("two", second.id),
        ];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let edges = EdgeBuilder::create_containerized_service_edges(&ctx, &ungrouped());
        assert_eq!(edges.len(), 1, "one edge per subnet, not per container");
        // Lowest address in the subnet is the stable representative.
        assert_eq!(edges[0].target, first.id);
        assert_eq!(
            containerized_ids(&edges[0]).len(),
            2,
            "the subnet's edge stands for both containers on it"
        );
    }

    /// Reported against the Application view: a Docker host drew a runtime edge to every
    /// container except one. Both sat on the same bridge; the lower-addressed one won the single
    /// per-subnet edge, and because neither carried a compose project they grouped separately, so
    /// nothing reached the other. Collapsing to one representative is only sound where the subnet
    /// is itself a box every member elevates onto.
    #[test]
    fn every_container_gets_an_edge_where_subnets_are_not_containers() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();
        let runtime_id = Uuid::new_v4();

        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let shared = subnet(site_id, "bridge", 17, SubnetType::DockerBridge);

        let host_ip = ip(site_id, host_id, lan.id, Ipv4Addr::new(172, 30, 0, 1));
        // Deliberately in the order the reported data had them: the lower address is the one
        // that used to win, and the higher one is the container that vanished.
        let lower = ip(site_id, host_id, shared.id, Ipv4Addr::new(172, 17, 0, 2));
        let higher = ip(site_id, host_id, shared.id, Ipv4Addr::new(172, 17, 0, 3));

        let host = Host {
            id: host_id,
            base: HostBase {
                site_id,
                name: HostName::manual("docker-host".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };

        let runtime = Service {
            id: runtime_id,
            base: ServiceBase {
                site_id,
                host_id,
                name: "Docker".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };

        let containerized = |name: &str, ip_id: Uuid| Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                site_id,
                host_id,
                name: name.to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_id: Some(name.to_string()),
                        container_name: Some(name.to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(runtime_id),
                bindings: vec![Binding::new_ip_address_serviceless(ip_id)],
                ..Default::default()
            },
            ..Default::default()
        };

        let hosts = vec![host];
        let ip_addresses = vec![host_ip.clone(), lower.clone(), higher.clone()];
        let subnets = vec![lan, shared];
        let services = vec![
            runtime,
            containerized("buildkit", lower.id),
            containerized("postgres", higher.id),
        ];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::Application,
        );

        let edges = EdgeBuilder::create_containerized_service_edges(&ctx, &by_application());

        let mut targets: Vec<Uuid> = edges.iter().map(|e| e.target).collect();
        targets.sort();
        let mut expected = vec![lower.id, higher.id];
        expected.sort();
        assert_eq!(
            targets, expected,
            "both containers need their own edge when no subnet box can stand for them"
        );

        // Where the subnet *is* a box, the collapsing still holds — one edge, lowest address.
        let collapsed = EdgeBuilder::create_containerized_service_edges(&ctx, &ungrouped());
        assert_eq!(collapsed.len(), 1);
        assert_eq!(collapsed[0].target, lower.id);
    }

    /// The set an edge stands for is scoped to the bridge subnet it reaches, not to everything
    /// the runtime hosts. Clicking the edge into one bridge box listed the whole host's
    /// containers, so a box holding one container claimed to hold all of them.
    #[test]
    fn each_edge_names_only_the_containers_on_its_own_subnet() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let db_net = subnet(site_id, "db-net", 20, SubnetType::DockerBridge);
        let web_net = subnet(site_id, "web-net", 21, SubnetType::DockerBridge);
        let db_net_id = db_net.id;
        let web_net_id = web_net.id;

        let host_ip = ip(site_id, host_id, lan.id, Ipv4Addr::new(172, 30, 0, 5));
        let db_ip = ip(site_id, host_id, db_net.id, Ipv4Addr::new(172, 20, 0, 2));
        let web_ip = ip(site_id, host_id, web_net.id, Ipv4Addr::new(172, 21, 0, 2));

        let host = Host {
            id: host_id,
            base: HostBase {
                name: HostName::manual("docker-host".to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };
        let runtime = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: "Docker".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let runtime_id = runtime.id;
        let container = |name: &str, ip_id: Uuid| Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: name.to_string(),
                virtualization_metadata: Some(ServiceVirtualization::Docker(
                    DockerVirtualization {
                        state: Default::default(),
                        container_name: Some(name.to_string()),
                        container_id: Some(name.to_string()),
                        orchestration: None,
                        image: None,
                    },
                )),
                virtualization_service_id: Some(runtime_id),
                bindings: vec![Binding::new_ip_address_serviceless(ip_id)],
                ..Default::default()
            },
            ..Default::default()
        };
        let postgres = container("postgres", db_ip.id);
        let nginx = container("nginx", web_ip.id);
        let postgres_id = postgres.id;
        let nginx_id = nginx.id;

        let hosts = vec![host];
        let ip_addresses = vec![host_ip.clone(), db_ip.clone(), web_ip.clone()];
        let subnets = vec![lan, db_net, web_net];
        let services = vec![runtime, postgres, nginx];
        let options = TopologyOptions::default();

        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let edges = EdgeBuilder::create_containerized_service_edges(&ctx, &ungrouped());
        let by_target: HashMap<Uuid, (Vec<Uuid>, Vec<Uuid>)> = edges
            .iter()
            .map(|e| (e.target, (subnet_ids(e), containerized_ids(e))))
            .collect();
        assert_eq!(
            by_target.get(&db_ip.id),
            Some(&(vec![db_net_id], vec![postgres_id]))
        );
        assert_eq!(
            by_target.get(&web_ip.id),
            Some(&(vec![web_net_id], vec![nginx_id]))
        );

        // Merged, the two boxes become one and its edge stands for everything inside it.
        let merged_edges = EdgeBuilder::create_containerized_service_edges(&ctx, &merged());
        assert_eq!(merged_edges.len(), 1);
        let sorted = |mut ids: Vec<Uuid>| {
            ids.sort();
            ids
        };
        assert_eq!(
            sorted(containerized_ids(&merged_edges[0])),
            sorted(vec![postgres_id, nginx_id])
        );
        assert_eq!(
            sorted(subnet_ids(&merged_edges[0])),
            sorted(vec![db_net_id, web_net_id]),
            "the merged edge reaches every bridge in the box"
        );
    }

    /// A guest's edge to the service that virtualizes it takes its type from that service's role:
    /// a Proxmox VM gets a Hypervisor edge, a macvlan container host a ContainerRuntime edge
    /// naming the runtime and its host. Both the address-level and the host-level edges.
    #[test]
    fn guest_edges_take_their_type_from_the_virtualizer_role() {
        use crate::server::hosts::r#impl::virtualization::{
            ContainerHostVirtualization, ContainerNetworkType, HostVirtualization,
            ProxmoxGuestType, ProxmoxVirtualization,
        };
        use crate::server::services::definitions::ServiceDefinitionRegistry;

        let site_id = Uuid::new_v4();
        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let host = |name: &str| Host {
            id: Uuid::new_v4(),
            base: HostBase {
                name: HostName::manual(name.to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };
        let manager = |host_id: Uuid, definition: &str, ip_id: Uuid| Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id,
                site_id,
                name: definition.to_string(),
                service_definition: ServiceDefinitionRegistry::find_by_id(definition)
                    .expect("registered"),
                bindings: vec![Binding::new_ip_address_serviceless(ip_id)],
                ..Default::default()
            },
            ..Default::default()
        };

        let node = host("pve");
        let node_ip = ip(site_id, node.id, lan.id, Ipv4Addr::new(172, 30, 0, 2));
        let proxmox = manager(node.id, "Proxmox VE", node_ip.id);
        let docker_host = host("docker-prod01");
        let docker_host_ip = ip(
            site_id,
            docker_host.id,
            lan.id,
            Ipv4Addr::new(172, 30, 0, 3),
        );
        let docker = manager(docker_host.id, "Docker", docker_host_ip.id);

        let mut vm = host("gitlab");
        vm.base.virtualization_service_id = Some(proxmox.id);
        vm.base.virtualization_metadata =
            Some(HostVirtualization::Proxmox(ProxmoxVirtualization {
                state: Default::default(),
                vm_name: Some("gitlab".to_string()),
                vm_id: Some("100".to_string()),
                guest_type: Some(ProxmoxGuestType::Qemu),
            }));
        let vm_ip = ip(site_id, vm.id, lan.id, Ipv4Addr::new(172, 30, 0, 10));

        let mut pihole = host("pihole");
        pihole.base.virtualization_service_id = Some(docker.id);
        pihole.base.virtualization_metadata =
            Some(HostVirtualization::Docker(ContainerHostVirtualization {
                state: Default::default(),
                container_name: Some("pihole".to_string()),
                container_id: Some("4f1c2a".to_string()),
                orchestration: None,
                image: None,
                network_type: ContainerNetworkType::MacVlan,
            }));
        let pihole_ip = ip(site_id, pihole.id, lan.id, Ipv4Addr::new(172, 30, 0, 11));

        let (vm_id, pihole_id) = (vm.id, pihole.id);
        let (proxmox_id, docker_id, docker_host_id) = (proxmox.id, docker.id, docker_host.id);
        let hosts = vec![node, docker_host, vm, pihole];
        let ip_addresses = vec![node_ip, docker_host_ip, vm_ip.clone(), pihole_ip.clone()];
        let subnets = vec![lan.clone()];
        let services = vec![proxmox, docker];
        let options = TopologyOptions::default();
        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let is_hypervisor_edge = |edge: &Edge| {
            matches!(edge.edge_type, EdgeType::Hypervisor { hypervisor_service_id }
                if hypervisor_service_id == proxmox_id)
        };
        let is_runtime_edge = |edge: &Edge, expected_subnets: &[Uuid]| {
            matches!(&edge.edge_type, EdgeType::ContainerRuntime {
                    host_id, service_id, subnet_ids, containerized_service_ids,
                } if *host_id == docker_host_id
                    && *service_id == docker_id
                    && subnet_ids == expected_subnets
                    && containerized_service_ids.is_empty())
        };

        let by_address = EdgeBuilder::create_vm_host_edges(&ctx);
        assert_eq!(by_address.len(), 2);
        let to = |target: Uuid| by_address.iter().find(|e| e.target == target).unwrap();
        assert!(is_hypervisor_edge(to(vm_ip.id)));
        assert!(is_runtime_edge(to(pihole_ip.id), &[lan.id]));

        let by_host = EdgeBuilder::create_vm_host_edges_by_host(&ctx);
        assert_eq!(by_host.len(), 2);
        let to = |target: Uuid| by_host.iter().find(|e| e.target == target).unwrap();
        assert!(is_hypervisor_edge(to(vm_id)));
        assert!(is_runtime_edge(to(pihole_id), &[]));
    }

    /// A guest's network identity is drawn from the guest's own address to each identity address
    /// on a subnet the two share, and not at all on a subnet the guest has no address in. The
    /// Network Identities service binds nothing, so the guest's addresses are the hub.
    #[test]
    fn identity_edges_join_the_guest_to_its_identities_on_shared_subnets() {
        use crate::server::hosts::r#impl::virtualization::{
            HostVirtualization, NetworkIdentityVirtualization,
        };
        use crate::server::services::definitions::network_identities::NetworkIdentities;

        let site_id = Uuid::new_v4();
        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let other = subnet(site_id, "other", 40, SubnetType::Lan);
        let host = |name: &str| Host {
            id: Uuid::new_v4(),
            base: HostBase {
                name: HostName::manual(name.to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };

        let guest = host("snmp-lab");
        let guest_ip = ip(site_id, guest.id, lan.id, Ipv4Addr::new(172, 30, 0, 10));
        let identities = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id: guest.id,
                site_id,
                name: "Network Identities".to_string(),
                service_definition: Box::new(NetworkIdentities),
                ..Default::default()
            },
            ..Default::default()
        };
        let identity = |interface: &str| {
            let mut h = host(interface);
            h.base.virtualization_service_id = Some(identities.id);
            h.base.virtualization_metadata = Some(HostVirtualization::NetworkIdentity(
                NetworkIdentityVirtualization {},
            ));
            h
        };
        let on_lan = identity("mv-snmp1");
        let on_lan_ip = ip(site_id, on_lan.id, lan.id, Ipv4Addr::new(172, 30, 0, 21));
        let elsewhere = identity("mv-snmp2");
        let elsewhere_ip = ip(
            site_id,
            elsewhere.id,
            other.id,
            Ipv4Addr::new(172, 40, 0, 22),
        );

        let identities_id = identities.id;
        let hosts = vec![guest, on_lan, elsewhere];
        let ip_addresses = vec![guest_ip.clone(), on_lan_ip.clone(), elsewhere_ip];
        let subnets = vec![lan, other];
        let services = vec![identities];
        let options = TopologyOptions::default();
        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let edges = EdgeBuilder::create_vm_host_edges(&ctx);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].source, guest_ip.id);
        assert_eq!(edges[0].target, on_lan_ip.id);
        assert_eq!(
            edges[0].edge_type,
            EdgeType::NetworkIdentity {
                identities_service_id: identities_id,
            }
        );
    }

    /// A guest whose identities each hold an address on the same two subnets as the guest: the
    /// guest keeps its SameHost edge, the identities get none, and every identity address still
    /// has its NetworkIdentity edge to the guest.
    #[test]
    fn identity_hosts_get_no_same_host_edges() {
        use crate::server::hosts::r#impl::virtualization::{
            HostVirtualization, NetworkIdentityVirtualization,
        };
        use crate::server::services::definitions::network_identities::NetworkIdentities;

        let site_id = Uuid::new_v4();
        let lan = subnet(site_id, "lan", 30, SubnetType::Lan);
        let mgmt = subnet(site_id, "mgmt", 40, SubnetType::Lan);
        let host = |name: &str| Host {
            id: Uuid::new_v4(),
            base: HostBase {
                name: HostName::manual(name.to_string()),
                site_id,
                ..Default::default()
            },
            ..Default::default()
        };

        let guest = host("snmp-lab");
        let identities = Service {
            id: Uuid::new_v4(),
            base: ServiceBase {
                host_id: guest.id,
                site_id,
                name: "Network Identities".to_string(),
                service_definition: Box::new(NetworkIdentities),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ip_addresses = vec![
            ip(site_id, guest.id, lan.id, Ipv4Addr::new(172, 30, 0, 10)),
            ip(site_id, guest.id, mgmt.id, Ipv4Addr::new(172, 40, 0, 10)),
        ];
        let mut hosts = vec![guest.clone()];
        for n in 1..=3u8 {
            let mut h = host(&format!("mv-snmp{n}"));
            h.base.virtualization_service_id = Some(identities.id);
            h.base.virtualization_metadata = Some(HostVirtualization::NetworkIdentity(
                NetworkIdentityVirtualization {},
            ));
            ip_addresses.push(ip(site_id, h.id, lan.id, Ipv4Addr::new(172, 30, 0, 20 + n)));
            ip_addresses.push(ip(
                site_id,
                h.id,
                mgmt.id,
                Ipv4Addr::new(172, 40, 0, 20 + n),
            ));
            hosts.push(h);
        }

        let subnets = vec![lan, mgmt];
        let services = vec![identities];
        let options = TopologyOptions::default();
        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &subnets,
            &services,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &options,
            TopologyView::L3Logical,
        );

        let same_host = EdgeBuilder::create_interface_edges(&ctx);
        assert_eq!(same_host.len(), 1);
        assert_eq!(
            same_host[0].edge_type,
            EdgeType::SameHost { host_id: guest.id }
        );

        let identity_targets: HashSet<Uuid> = EdgeBuilder::create_vm_host_edges(&ctx)
            .into_iter()
            .filter(|e| matches!(e.edge_type, EdgeType::NetworkIdentity { .. }))
            .map(|e| e.target)
            .collect();
        let identity_addresses: HashSet<Uuid> = ip_addresses
            .iter()
            .filter(|i| i.base.host_id != guest.id)
            .map(|i| i.id)
            .collect();
        assert_eq!(identity_targets, identity_addresses);
    }
}

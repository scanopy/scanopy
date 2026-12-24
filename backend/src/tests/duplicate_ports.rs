//! One port is one interface row, whichever source reported it first.
//!
//! A switch's forwarding table and an LLDP neighbour can both name a device's port by its MAC and
//! nothing else. Driven through `resolve_lldp_links` and `resolve_fdb_links` in the order session
//! completion runs them, because each reads what the other wrote.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    daemons::r#impl::api::ScannedEntityIds,
    hosts::{
        r#impl::{
            attributes::HostChassisIdValue,
            base::Host,
            name::{HostName, HostNameSources},
        },
        service::LldpResolutionOutcome,
    },
    interface_neighbors::{
        r#impl::base::{InterfaceNeighborEvidence, InterfaceNeighborRow, Neighbor},
        service::DesiredNeighbor,
    },
    interfaces::r#impl::base::{
        FdbMacs, FdbMacsValue, IfOperStatus, Interface, InterfaceBase, InterfaceDataComplete,
        if_type,
    },
    ip_addresses::r#impl::base::{IPAddress, IPAddressBase, MacEvidence, MacEvidenceValue},
    lldp::{LldpChassisId, LldpPortId},
    services::r#impl::patterns::ClientProbe,
    shared::{
        attribution::{AttributeSource, Attributed},
        services::{factory::ServiceFactory, traits::CrudService},
        storage::{factory::StorageFactory, filter::StorableFilter, traits::Storage},
    },
    snapshots::types::base::Snapshot,
    topology::{
        service::{context::TopologyContext, l2_builder::L2Builder, view::ViewBuilder},
        types::{base::TopologyOptions, grouping::GroupingConfig, views::TopologyView},
    },
};

use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{post, tenant};
use super::{host, organization, site, subnet, test_services};

const SNMP: AttributeSource = AttributeSource::Probe(ClientProbe::Snmp);
const CHASSIS: &str = "far-end";
const MAC: &str = "f8:bc:12:dc:20:01";

struct Lab {
    services: ServiceFactory,
    storage: StorageFactory,
    site_id: Uuid,
    subnet_id: Uuid,
    _container: super::TestDb,
}

impl Lab {
    async fn new() -> Self {
        let (storage, services, _container) = test_services().await;
        let org = organization();
        storage.organizations.create(&org).await.unwrap();
        let site = site(&org.id);
        storage.sites.create(&site).await.unwrap();
        let subnet = subnet(&site.id);
        storage.subnets.create(&subnet).await.unwrap();
        Self {
            services,
            storage,
            site_id: site.id,
            subnet_id: subnet.id,
            _container,
        }
    }

    async fn host(&self, name: &str) -> Host {
        let mut h = host(&self.site_id);
        h.base.name = HostName::manual(name.to_string());
        h.base.chassis_id = Some(Attributed::new(HostChassisIdValue(name.to_string()), SNMP));
        self.storage.hosts.create(&h).await.unwrap();
        h
    }

    async fn address(&self, host_id: Uuid) -> IPAddress {
        let address = IPAddress::new(IPAddressBase {
            host_id,
            site_id: self.site_id,
            subnet_id: self.subnet_id,
            mac_address: Some(mac(AttributeSource::ArpReply)),
            ..Default::default()
        });
        self.storage.ip_addresses.create(&address).await.unwrap();
        address
    }

    async fn store(&self, base: InterfaceBase) -> Interface {
        let interface = Interface::new(InterfaceBase {
            site_id: self.site_id,
            ..base
        });
        self.storage.interfaces.create(&interface).await.unwrap()
    }

    /// A switch port whose forwarding table holds [`MAC`].
    async fn learning_port(&self) -> Interface {
        self.port_that_learned(&[MAC]).await
    }

    async fn port_that_learned(&self, macs: &[&str]) -> Interface {
        let macs = macs.iter().map(|m| m.to_string()).collect();
        let switch = self.host("learning-switch").await;
        self.store(InterfaceBase {
            fdb_macs: Some(FdbMacs::new(FdbMacsValue(macs), SNMP)),
            ..walked(switch.id, 5, "Gi0/5", None)
        })
        .await
    }

    /// A switch port whose LLDP neighbour is [`CHASSIS`], naming its port by [`MAC`].
    async fn advertised_to(&self, name: &str) -> Interface {
        let switch = self.host(name).await;
        let port = self.store(walked(switch.id, 7, "Gi0/7", None)).await;
        self.services
            .interface_neighbor_service
            .replace_candidates_from_discovery(
                self.site_id,
                port.id,
                vec![far_end_evidence()],
                InterfaceDataComplete::default(),
            )
            .await
            .unwrap();
        port
    }

    /// Both link passes, in the order session completion runs them.
    async fn resolve(&self, run: &ScannedEntityIds) -> LldpResolutionOutcome {
        let scan_time = crate::server::shared::clock::now();
        let hosts = &self.services.host_service;
        let outcome = hosts
            .resolve_lldp_links(self.site_id, scan_time, run)
            .await
            .unwrap();
        hosts
            .resolve_fdb_links(self.site_id, scan_time)
            .await
            .unwrap();
        outcome
    }

    async fn ports(&self, host_id: Uuid) -> Vec<Interface> {
        self.storage
            .interfaces
            .get_all(StorableFilter::<Interface>::new_from_host_ids(&[host_id]).live())
            .await
            .unwrap()
    }

    async fn links(&self, interface_id: Uuid) -> Vec<InterfaceNeighborRow> {
        self.services
            .interface_neighbor_service
            .resolved_for_interface(&interface_id)
            .await
            .unwrap()
    }

    async fn link(&self, interface_id: Uuid, neighbor: Neighbor, source: AttributeSource) {
        let mut desired: Vec<DesiredNeighbor> = self
            .links(interface_id)
            .await
            .into_iter()
            .map(|row| DesiredNeighbor {
                neighbor: row.neighbor,
                seen_at: row.neighbor_seen_at,
                source: row.source,
            })
            .collect();
        let now = crate::server::shared::clock::now();
        desired.push(DesiredNeighbor {
            neighbor,
            seen_at: Some(now),
            source,
        });
        self.services
            .interface_neighbor_service
            .reconcile_interface_neighbors(self.site_id, interface_id, &desired, now, None)
            .await
            .unwrap();
    }

    async fn port_ids(&self, host_id: Uuid) -> HashSet<Uuid> {
        self.ports(host_id)
            .await
            .into_iter()
            .map(|p| p.id)
            .collect()
    }

    /// The interfaces of `host_id` the L2 map links to this switch port.
    async fn drawn_between(&self, port_id: Uuid, host_id: Uuid) -> Vec<Uuid> {
        let site = [self.site_id];
        let hosts = StorableFilter::<Host>::new_from_site_ids(&site).live();
        let hosts = self.storage.hosts.get_all(hosts).await.unwrap();
        let addresses = StorableFilter::<IPAddress>::new_from_site_ids(&site).live();
        let addresses = self.storage.ip_addresses.get_all(addresses).await.unwrap();
        let interfaces = StorableFilter::<Interface>::new_from_site_ids(&site).live();
        let interfaces = self.storage.interfaces.get_all(interfaces).await.unwrap();
        let rows = self
            .services
            .interface_neighbor_service
            .resolved_for_site(self.site_id, None)
            .await
            .unwrap();
        let options = TopologyOptions::default();
        let context = TopologyContext::new(
            &hosts,
            &addresses,
            &[],
            &[],
            &[],
            &[],
            &[],
            &interfaces,
            &[],
            &[],
            &options,
            TopologyView::L2Physical,
        )
        .with_neighbours(&rows);
        let grouping = GroupingConfig {
            container_rules: vec![],
            element_rules: vec![],
            element_sort: Default::default(),
        };
        let (nodes, edges) = L2Builder.build(&context, &grouping);
        edges
            .into_iter()
            .filter(|edge| edge.source == port_id)
            .map(|edge| edge.target)
            .inspect(|end| assert!(nodes.iter().any(|node| node.id == *end)))
            .filter(|end| {
                interfaces
                    .iter()
                    .any(|i| i.id == *end && i.base.host_id == host_id)
            })
            .collect()
    }

    /// Submit `ports` as `device`'s whole ifTable, the way a daemon does.
    async fn walk(&self, device: &Host, ports: Vec<InterfaceBase>) {
        self.submit(device, ports, true).await
    }

    /// Submit `ports` without claiming they are all the device has.
    async fn report(&self, device: &Host, ports: Vec<InterfaceBase>) {
        self.submit(device, ports, false).await
    }

    async fn submit(&self, device: &Host, ports: Vec<InterfaceBase>, whole_table: bool) {
        let interfaces = ports
            .into_iter()
            .map(|base| {
                Interface::new(InterfaceBase {
                    site_id: self.site_id,
                    ..base
                })
            })
            .collect();
        self.services
            .host_service
            .discover_host(
                device.clone(),
                vec![],
                vec![],
                vec![],
                interfaces,
                vec![],
                whole_table,
                InterfaceDataComplete::default(),
                &crate::server::ports::r#impl::coverage::PortCoverage::default(),
                None,
                AuthenticatedEntity::System,
                None,
            )
            .await
            .unwrap();
    }

    /// The two rows production holds for one port: the neighbour's, then the forwarding table's.
    async fn pair(&self, host_id: Uuid, address_id: Uuid) -> (Interface, Interface) {
        let advertised = self.store(mac_only(host_id, SNMP, None)).await;
        let learned = self
            .store(mac_only(
                host_id,
                AttributeSource::ForwardingTable,
                Some(address_id),
            ))
            .await;
        (advertised, learned)
    }
}

fn mac(source: AttributeSource) -> MacEvidence {
    MacEvidence::new(MacEvidenceValue(MAC.parse().unwrap()), source)
}

/// A port known only by its MAC.
fn mac_only(host_id: Uuid, source: AttributeSource, ip_address_id: Option<Uuid>) -> InterfaceBase {
    InterfaceBase {
        host_id,
        if_descr: Some(MAC.parse::<mac_address::MacAddress>().unwrap().to_string()),
        mac_address: Some(mac(match source {
            AttributeSource::ForwardingTable => AttributeSource::ForwardingTable,
            _ => AttributeSource::LldpChassisId,
        })),
        interface_source: source,
        ip_address_id,
        ..Default::default()
    }
}

/// A port the device's own ifTable lists.
fn walked(
    host_id: Uuid,
    if_index: i32,
    name: &str,
    mac_address: Option<MacEvidence>,
) -> InterfaceBase {
    InterfaceBase {
        host_id,
        if_index: Some(if_index),
        if_descr: Some(name.to_string()),
        if_name: Some(name.to_string()),
        if_type: Some(if_type::ETHERNET_CSMA_CD),
        mac_address,
        interface_source: SNMP,
        ..Default::default()
    }
}

fn far_end_evidence() -> InterfaceNeighborEvidence {
    InterfaceNeighborEvidence {
        lldp_chassis_id: Some(LldpChassisId::LocallyAssigned(CHASSIS.into())),
        lldp_port_id: Some(LldpPortId::MacAddress(MAC.into())),
        evidence_source: SNMP,
        ..Default::default()
    }
}

/// What a port row says, without the times and discoveries each scan moves.
fn content(mut ports: Vec<Interface>) -> Vec<(Uuid, DateTime<Utc>, InterfaceBase)> {
    ports.sort_by_key(|p| p.id);
    ports
        .into_iter()
        .map(|p| (p.id, p.created_at, p.base))
        .collect()
}

fn ambiguous_ports(outcome: &LldpResolutionOutcome) -> usize {
    outcome
        .warnings
        .iter()
        .filter(|w| matches!(w, DiscoveryWarning::LldpPortAmbiguous(_)))
        .count()
}

/// A neighbour names the port, and a later scan's ARP reply puts the same MAC on the device's
/// address. The forwarding table then describes the port already recorded, so it adds the address
/// to that row. Both switches link to it, and a repeated scan changes nothing.
#[tokio::test]
async fn a_port_a_neighbour_named_takes_the_address_the_forwarding_table_reaches() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let uplink = lab.advertised_to("lldp-switch").await;
    lab.resolve(&ScannedEntityIds::default()).await;
    let address = lab.address(device.id).await;
    let access = lab.learning_port().await;

    lab.resolve(&ScannedEntityIds::default()).await;

    let ports = lab.ports(device.id).await;
    assert_eq!(ports.len(), 1, "one port is one row");
    assert_eq!(ports[0].base.ip_address_id, Some(address.id));
    assert_eq!(ports[0].base.interface_source, SNMP);
    for switch_port in [uplink.id, access.id] {
        let links: Vec<Neighbor> = lab
            .links(switch_port)
            .await
            .into_iter()
            .map(|row| row.neighbor)
            .collect();
        assert_eq!(links, vec![Neighbor::Interface(ports[0].id)]);
    }

    let again = lab.resolve(&ScannedEntityIds::default()).await;
    assert_eq!(ambiguous_ports(&again), 0);
    assert_eq!(content(lab.ports(device.id).await), content(ports));
}

/// The reverse order: the forwarding table's row is the one a neighbour's MAC resolves to.
#[tokio::test]
async fn a_port_the_forwarding_table_recorded_is_the_one_a_neighbour_names() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    lab.learning_port().await;
    lab.resolve(&ScannedEntityIds::default()).await;
    let recorded = lab.ports(device.id).await;
    let uplink = lab.advertised_to("lldp-switch").await;

    let outcome = lab.resolve(&ScannedEntityIds::default()).await;

    let ports = lab.ports(device.id).await;
    assert_eq!(ports.len(), 1);
    assert_eq!(ports[0].id, recorded[0].id);
    assert_eq!(ports[0].base.ip_address_id, Some(address.id));
    assert_eq!(ambiguous_ports(&outcome), 0);
    assert_eq!(
        lab.links(uplink.id).await[0].neighbor,
        Neighbor::Interface(recorded[0].id)
    );
}

/// Bond members share a MAC and are separate ports. Nothing says which one the switch is cabled
/// to, so the link ends on the device and no row is added or removed.
#[tokio::test]
async fn ports_sharing_a_mac_stay_as_walked_and_gain_no_row() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    lab.address(device.id).await;
    for (index, name) in [(1, "eth0"), (2, "eth1")] {
        lab.store(walked(device.id, index, name, Some(mac(SNMP))))
            .await;
    }
    let access = lab.learning_port().await;
    let before = content(lab.ports(device.id).await);

    lab.resolve(&ScannedEntityIds::default()).await;

    assert_eq!(content(lab.ports(device.id).await), before);
    assert_eq!(
        lab.links(access.id).await[0].neighbor,
        Neighbor::Host(device.id)
    );
}

/// A Linux bridge and its member port share a MAC, and the bridge holds the address. The cable
/// ends on the member port, which doesn't make the address its own.
#[tokio::test]
async fn a_bridges_member_port_is_linked_without_taking_the_bridges_address() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    lab.address(device.id).await;
    let member = lab
        .store(walked(device.id, 2, "eth0", Some(mac(SNMP))))
        .await;
    lab.store(InterfaceBase {
        if_type: Some(if_type::PROP_VIRTUAL),
        ip_configured: true,
        ..walked(device.id, 3, "br0", Some(mac(SNMP)))
    })
    .await;
    let access = lab.learning_port().await;
    let before = content(lab.ports(device.id).await);

    lab.resolve(&ScannedEntityIds::default()).await;

    assert_eq!(content(lab.ports(device.id).await), before);
    assert_eq!(
        lab.links(access.id).await[0].neighbor,
        Neighbor::Interface(member.id)
    );
}

/// Windows filter drivers repeat their adapter's MAC, and only the adapter is IP-configured. The
/// duplicate folds into the adapter, which keeps the address when the device is walked again, with
/// or without a switch still learning the MAC.
#[tokio::test]
async fn the_ip_configured_port_keeps_the_address_across_walks() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    let table = || {
        vec![
            InterfaceBase {
                ip_configured: true,
                ..walked(device.id, 1, "Ethernet", Some(mac(SNMP)))
            },
            walked(device.id, 2, "Ethernet-WFP-0000", Some(mac(SNMP))),
        ]
    };
    for port in table() {
        lab.store(port).await;
    }
    lab.store(mac_only(
        device.id,
        AttributeSource::ForwardingTable,
        Some(address.id),
    ))
    .await;
    let mut access = lab.learning_port().await;

    let holding = async || {
        let ports = lab.ports(device.id).await;
        assert_eq!(ports.len(), 2);
        ports
            .into_iter()
            .filter(|p| p.base.ip_address_id == Some(address.id))
            .filter_map(|p| p.base.if_name)
            .collect::<Vec<_>>()
    };

    lab.resolve(&ScannedEntityIds::default()).await;
    assert_eq!(holding().await, vec!["Ethernet"], "after the merge");

    lab.walk(&device, table()).await;
    assert_eq!(holding().await, vec!["Ethernet"], "after a walk");

    access.base.fdb_macs = None;
    lab.storage.interfaces.update(&mut access).await.unwrap();
    lab.walk(&device, table()).await;
    lab.resolve(&ScannedEntityIds::default()).await;
    assert_eq!(holding().await, vec!["Ethernet"], "with no switch learning");
}

/// A stored pair becomes one row that keeps everything either row had: links on both ends, the
/// address, the neighbours heard on it, the host it presents and the earliest first seen. A
/// snapshot's copies stay as captured. The device isn't in the scan, so an offline one is merged
/// too, and the scan doesn't claim to have seen it.
#[tokio::test]
async fn a_stored_pair_becomes_one_row_that_keeps_what_both_had() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    let (advertised, mut learned) = lab.pair(device.id, address.id).await;
    learned.created_at = advertised.created_at - Duration::hours(3);
    learned.last_seen_at = advertised.last_seen_at + Duration::hours(1);
    lab.storage.interfaces.update(&mut learned).await.unwrap();

    let peer = lab.host("peer").await;
    let far = lab.store(walked(peer.id, 1, "eth0", None)).await;
    let into_advertised = lab.store(walked(peer.id, 2, "eth1", None)).await;
    let into_learned = lab.store(walked(peer.id, 3, "eth2", None)).await;
    lab.link(advertised.id, Neighbor::Interface(far.id), SNMP)
        .await;
    lab.link(
        into_advertised.id,
        Neighbor::Interface(advertised.id),
        AttributeSource::Manual,
    )
    .await;
    lab.link(
        into_learned.id,
        Neighbor::Interface(learned.id),
        AttributeSource::ForwardingTable,
    )
    .await;
    let mut presented = lab.host("presented").await;
    presented.base.virtualization_interface_id = Some(advertised.id);
    lab.storage.hosts.update(&mut presented).await.unwrap();
    let neighbours = &lab.services.interface_neighbor_service;
    let heard = InterfaceNeighborEvidence {
        lldp_chassis_id: Some(LldpChassisId::LocallyAssigned("peer".into())),
        lldp_port_id: Some(LldpPortId::InterfaceName("eth0".into())),
        evidence_source: SNMP,
        ..Default::default()
    };
    neighbours
        .replace_candidates_from_discovery(
            lab.site_id,
            advertised.id,
            vec![heard.clone()],
            InterfaceDataComplete::default(),
        )
        .await
        .unwrap();

    let taken_at = crate::server::shared::clock::now() + Duration::seconds(1);
    let snapshot = Snapshot::new(lab.site_id, taken_at, None);
    lab.storage.snapshots.create(&snapshot).await.unwrap();
    lab.services
        .snapshot_service
        .run_close_and_clone(lab.site_id, taken_at, snapshot.id)
        .await
        .unwrap();
    let captured = || async {
        lab.storage
            .interfaces
            .get_all(StorableFilter::<Interface>::new().snapshot_id(&snapshot.id))
            .await
            .unwrap()
    };
    let before = content(captured().await);

    let outcome = lab.resolve(&ScannedEntityIds::default()).await;

    let ports = lab.ports(device.id).await;
    assert_eq!(ports.len(), 1);
    let port = &ports[0];
    assert_eq!(port.base.ip_address_id, Some(address.id));
    assert_eq!(port.base.interface_source, SNMP);
    assert_eq!(port.created_at, learned.created_at);
    assert_eq!(port.last_seen_at, learned.last_seen_at);
    assert!(!outcome.observed.interface_ids.contains(&port.id));

    let link = async |id: Uuid| {
        let mut links = lab.links(id).await;
        assert_eq!(links.len(), 1);
        links.remove(0)
    };
    assert_eq!(link(port.id).await.neighbor, Neighbor::Interface(far.id));
    let set_by_a_person = link(into_advertised.id).await;
    assert_eq!(set_by_a_person.neighbor, Neighbor::Interface(port.id));
    assert_eq!(set_by_a_person.source, AttributeSource::Manual);
    assert_eq!(
        link(into_learned.id).await.neighbor,
        Neighbor::Interface(port.id)
    );
    let presented = lab
        .services
        .host_service
        .get_by_id(&presented.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(presented.base.virtualization_interface_id, Some(port.id));
    let candidates = neighbours.candidates_for_interface(&port.id).await.unwrap();
    assert_eq!(
        candidates
            .into_iter()
            .map(|c| c.base.evidence)
            .collect::<Vec<_>>(),
        vec![heard]
    );
    assert_eq!(content(captured().await), before);
}

/// A switch port with a person-set link to one row and a discovered link to the other keeps one
/// link, still marked as set by the person, whichever row it named.
#[tokio::test]
async fn a_person_set_link_stays_person_set_when_its_port_links_to_both_rows() {
    for person_named_the_older_row in [true, false] {
        let lab = Lab::new().await;
        let device = lab.host(CHASSIS).await;
        let address = lab.address(device.id).await;
        let (advertised, learned) = lab.pair(device.id, address.id).await;
        let (manual, discovered) = if person_named_the_older_row {
            (advertised.id, learned.id)
        } else {
            (learned.id, advertised.id)
        };
        let peer = lab.host("peer").await;
        let port = lab.store(walked(peer.id, 1, "eth0", None)).await;
        lab.link(port.id, Neighbor::Interface(discovered), SNMP)
            .await;
        lab.link(
            port.id,
            Neighbor::Interface(manual),
            AttributeSource::Manual,
        )
        .await;

        lab.resolve(&ScannedEntityIds::default()).await;

        let survivor = lab.ports(device.id).await.remove(0);
        let links: Vec<_> = lab
            .links(port.id)
            .await
            .into_iter()
            .map(|row| (row.neighbor, row.source))
            .collect();
        assert_eq!(
            links,
            vec![(Neighbor::Interface(survivor.id), AttributeSource::Manual)]
        );
    }
}

/// A port with a name takes in the row known only by its MAC, and keeps its own name.
#[tokio::test]
async fn a_named_port_takes_in_the_row_known_only_by_its_mac() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    let named = lab
        .store(InterfaceBase {
            if_descr: None,
            ..walked(device.id, 1, "eth0", Some(mac(SNMP)))
        })
        .await;
    lab.store(mac_only(
        device.id,
        AttributeSource::ForwardingTable,
        Some(address.id),
    ))
    .await;

    lab.resolve(&ScannedEntityIds::default()).await;

    let ports = lab.ports(device.id).await;
    assert_eq!(ports.len(), 1);
    assert_eq!(ports[0].id, named.id);
    assert_eq!(ports[0].display_name(), "eth0");
    assert_eq!(ports[0].base.ip_address_id, Some(address.id));
}

/// A VLAN interface is not where a cable ends, so it is never the port the row describes.
#[tokio::test]
async fn a_vlan_interface_never_takes_in_a_port() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    lab.store(InterfaceBase {
        if_type: Some(if_type::PROP_VIRTUAL),
        ..walked(device.id, 10, "vlan10", Some(mac(SNMP)))
    })
    .await;
    lab.store(mac_only(
        device.id,
        AttributeSource::ForwardingTable,
        Some(address.id),
    ))
    .await;
    let before = content(lab.ports(device.id).await);

    lab.resolve(&ScannedEntityIds::default()).await;

    assert_eq!(content(lab.ports(device.id).await), before);
}

/// The scan reported the row that was merged away, so the row that took it in is the one the scan
/// saw, and is reported for its discovery stamp.
#[tokio::test]
async fn a_scan_that_reported_the_merged_row_reports_the_surviving_one() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    let address = lab.address(device.id).await;
    let (advertised, learned) = lab.pair(device.id, address.id).await;
    let run = ScannedEntityIds {
        interface_ids: vec![advertised.id, learned.id],
        ..Default::default()
    };

    let outcome = lab.resolve(&run).await;

    let live: HashSet<Uuid> = lab
        .ports(device.id)
        .await
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(live.len(), 1);
    assert_eq!(
        outcome
            .observed
            .interface_ids
            .into_iter()
            .collect::<HashSet<_>>(),
        live
    );
}

/// A Linux bridge and its member port, both walked. The bridge holds the address, and nothing links
/// it: the two share a MAC, and an address goes only to a port.
async fn bridge_host(lab: &Lab) -> (Host, Interface) {
    let device = lab.host(CHASSIS).await;
    let member = lab
        .store(walked(device.id, 2, "eth0", Some(mac(SNMP))))
        .await;
    lab.store(InterfaceBase {
        if_type: Some(if_type::PROP_VIRTUAL),
        ip_configured: true,
        ..walked(device.id, 3, "br0", Some(mac(SNMP)))
    })
    .await;
    (device, member)
}

/// Other devices' MACs behind the same switch port, so no link is stored for it.
const WITH_GUESTS: &[&str] = &[MAC, "f8:bc:12:dc:20:02", "f8:bc:12:dc:20:03"];

/// The L2 map draws a device behind a port that learned several MACs from the forwarding table
/// alone. Merging its row into the member port moves that end of the link and keeps the link.
#[tokio::test]
async fn a_bridge_host_behind_a_crowded_port_stays_linked_when_its_row_is_merged() {
    let lab = Lab::new().await;
    let (device, member) = bridge_host(&lab).await;
    let address = lab.address(device.id).await;
    let recorded = lab
        .store(mac_only(
            device.id,
            AttributeSource::ForwardingTable,
            Some(address.id),
        ))
        .await;
    let access = lab.port_that_learned(WITH_GUESTS).await;
    assert_eq!(
        lab.drawn_between(access.id, device.id).await,
        vec![recorded.id]
    );

    lab.resolve(&ScannedEntityIds::default()).await;

    assert_eq!(lab.ports(device.id).await.len(), 2);
    assert_eq!(
        lab.drawn_between(access.id, device.id).await,
        vec![member.id]
    );
}

/// Bond members can't be told apart, so no port is recorded for them. The device is still drawn
/// behind the switch port, on the same member each time.
#[tokio::test]
async fn a_bonded_host_behind_a_crowded_port_is_linked() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    lab.address(device.id).await;
    let first = lab
        .store(walked(device.id, 1, "eth0", Some(mac(SNMP))))
        .await;
    lab.store(walked(device.id, 2, "eth1", Some(mac(SNMP))))
        .await;
    let access = lab.port_that_learned(WITH_GUESTS).await;

    for _ in 0..2 {
        lab.resolve(&ScannedEntityIds::default()).await;
        assert_eq!(lab.ports(device.id).await.len(), 2);
        assert_eq!(
            lab.drawn_between(access.id, device.id).await,
            vec![first.id]
        );
    }

    // A report that names no member adds a row for whichever answered. It isn't a better end.
    let report = mac_only(device.id, AttributeSource::ProfinetDcp, None);
    lab.report(&device, vec![report]).await;
    assert_eq!(lab.ports(device.id).await.len(), 3);
    assert_eq!(
        lab.drawn_between(access.id, device.id).await,
        vec![first.id]
    );
}

/// A link that can't be written fails the whole write, so links it would have replaced stay.
#[tokio::test]
async fn links_stay_as_they_were_when_one_of_them_cannot_be_written() {
    let lab = Lab::new().await;
    let near = lab.host("near").await;
    let far = lab.host("far").await;
    let kept = lab.store(walked(near.id, 1, "eth0", None)).await;
    let other = lab.store(walked(near.id, 2, "eth1", None)).await;
    let far_port = lab.store(walked(far.id, 1, "eth0", None)).await;
    lab.link(kept.id, Neighbor::Interface(far_port.id), SNMP)
        .await;
    let before = lab.links(kept.id).await;

    let to = |neighbor| {
        vec![DesiredNeighbor {
            neighbor,
            seen_at: None,
            source: SNMP,
        }]
    };
    let deleted_meanwhile = Uuid::new_v4();
    let written = lab
        .services
        .interface_neighbor_service
        .reconcile_neighbors(
            lab.site_id,
            &HashMap::from([
                (kept.id, to(Neighbor::Host(far.id))),
                (other.id, to(Neighbor::Interface(deleted_meanwhile))),
            ]),
            crate::server::shared::clock::now(),
            None,
        )
        .await;

    assert!(written.is_err());
    assert_eq!(lab.links(kept.id).await, before);
}

/// A row that states an interface type describes an interface someone listed, whatever else it
/// leaves out.
#[tokio::test]
async fn a_row_with_a_type_is_never_merged_away() {
    let lab = Lab::new().await;
    let device = lab.host(CHASSIS).await;
    lab.store(walked(device.id, 1, "eth0", Some(mac(SNMP))))
        .await;
    lab.store(InterfaceBase {
        if_type: Some(if_type::IEEE80211),
        ..mac_only(device.id, AttributeSource::Unspecified, None)
    })
    .await;
    let before = content(lab.ports(device.id).await);

    lab.resolve(&ScannedEntityIds::default()).await;

    assert_eq!(content(lab.ports(device.id).await), before);
}

/// Merging a large site's pairs gives the site's host lock back along the way, so a scan's hosts
/// wait for some of the merges and not for all. A label a person adds meanwhile is kept.
#[tokio::test]
async fn a_host_write_gets_its_turn_while_a_large_site_is_merged() {
    const PAIRS: usize = 40;
    let lab = Lab::new().await;
    for n in 0..PAIRS {
        let device = lab.host(&format!("device-{n}")).await;
        lab.store(mac_only(device.id, SNMP, None)).await;
        lab.store(mac_only(device.id, AttributeSource::ForwardingTable, None))
            .await;
    }
    let hosts = lab.services.host_service.clone();
    let live = async || {
        lab.storage
            .interfaces
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[lab.site_id]).live())
            .await
            .unwrap()
    };

    let first = hosts.lock_host_dedup(lab.site_id).await.unwrap();
    let scan = async {
        lab.resolve(&ScannedEntityIds::default()).await;
    };
    let host_write = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let queued = hosts.lock_host_dedup(lab.site_id);
        let release = async {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            first.release().await.unwrap();
        };
        let (turn, ()) = tokio::join!(queued, release);
        let rows = live().await;
        let paired = |row: &&Interface| {
            rows.iter()
                .any(|r| r.base.host_id == row.base.host_id && r.id != row.id)
        };
        let waiting = rows.iter().filter(paired).count() / 2;
        let kept = rows
            .iter()
            .filter(paired)
            .find(|r| r.base.interface_source == SNMP)
            .cloned();
        if let Some(mut labelled) = kept {
            labelled.base.if_alias = Some("Reception".to_string());
            lab.storage.interfaces.update(&mut labelled).await.unwrap();
        }
        turn.unwrap().release().await.unwrap();
        waiting
    };
    let ((), waiting) = tokio::join!(scan, host_write);

    assert!(
        (1..PAIRS).contains(&waiting),
        "the write went after some merges and before others, not with {waiting} of {PAIRS} pairs left"
    );
    let rows = live().await;
    assert_eq!(rows.len(), PAIRS);
    assert_eq!(
        rows.iter()
            .filter(|r| r.base.if_alias.as_deref() == Some("Reception"))
            .count(),
        1
    );
}

/// PROFINET DCP reports a device's MAC and nothing else about its port. A repeated report updates
/// the row it already has, for a bridge host (its member port) and for a bond (the one row that
/// stands for whichever member answered).
#[tokio::test]
async fn a_repeated_report_of_a_shared_mac_adds_no_row() {
    let lab = Lab::new().await;
    let report = |host_id| vec![mac_only(host_id, AttributeSource::ProfinetDcp, None)];

    let (bridge, _) = bridge_host(&lab).await;
    let before: HashSet<Uuid> = lab.port_ids(bridge.id).await;
    lab.report(&bridge, report(bridge.id)).await;
    assert_eq!(lab.port_ids(bridge.id).await, before);

    let bond = lab.host("bond").await;
    for (index, name) in [(1, "eth0"), (2, "eth1")] {
        lab.store(walked(bond.id, index, name, Some(mac(SNMP))))
            .await;
    }
    lab.report(&bond, report(bond.id)).await;
    let reported = lab.port_ids(bond.id).await;
    assert_eq!(reported.len(), 3);
    lab.resolve(&ScannedEntityIds::default()).await;
    lab.report(&bond, report(bond.id)).await;
    assert_eq!(lab.port_ids(bond.id).await, reported);
}

/// The neighbour names the device but a port that isn't there, and the forwarding table names the
/// port. The stored link stays the same row from scan to scan.
#[tokio::test]
async fn a_link_the_forwarding_table_placed_is_not_replaced_on_each_scan() {
    let lab = Lab::new().await;
    let (device, member) = bridge_host(&lab).await;
    lab.address(device.id).await;
    let access = lab.learning_port().await;
    lab.services
        .interface_neighbor_service
        .replace_candidates_from_discovery(
            lab.site_id,
            access.id,
            vec![InterfaceNeighborEvidence {
                lldp_port_id: Some(LldpPortId::InterfaceName("swp9".into())),
                ..far_end_evidence()
            }],
            InterfaceDataComplete::default(),
        )
        .await
        .unwrap();
    lab.resolve(&ScannedEntityIds::default()).await;
    let first = lab.links(access.id).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].neighbor, Neighbor::Interface(member.id));

    lab.resolve(&ScannedEntityIds::default()).await;

    let again = lab.links(access.id).await;
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].id, first[0].id);

    // The table no longer holds the device's MAC, so only the neighbour's word is left.
    let mut access = access;
    access.base.fdb_macs = None;
    lab.storage.interfaces.update(&mut access).await.unwrap();
    lab.resolve(&ScannedEntityIds::default()).await;
    assert_eq!(
        lab.links(access.id).await[0].neighbor,
        Neighbor::Host(device.id)
    );
}

/// An interface created through the API is a person's, however little it says, so the merge leaves
/// it where it is.
#[tokio::test]
async fn an_interface_created_through_the_api_is_never_merged_away() {
    let (state, _container) = cloud_test_state().await;
    let mine = tenant(&state, "a@example.com").await;
    let device = host(&mine.site.id);
    let hosts = &state.services.host_service;
    hosts.storage().create(&device).await.unwrap();
    let interfaces = &state.services.interface_service;
    interfaces
        .storage()
        .create(&Interface::new(InterfaceBase {
            site_id: mine.site.id,
            ..walked(device.id, 1, "eth0", Some(mac(SNMP)))
        }))
        .await
        .unwrap();
    let body = serde_json::to_value(Interface::new(InterfaceBase {
        site_id: mine.site.id,
        ..mac_only(device.id, SNMP, None)
    }))
    .unwrap();

    let (status, _) = post(mine.addr, "/api/v1/interfaces", &body).await;
    assert_eq!(status, 200);
    let scan_time = crate::server::shared::clock::now();
    hosts
        .resolve_lldp_links(mine.site.id, scan_time, &ScannedEntityIds::default())
        .await
        .unwrap();

    assert_eq!(interfaces.get_for_host(&device.id).await.unwrap().len(), 2);
}

/// A report that is only a MAC says nothing about the port it matches, whatever its source ranks.
/// The port keeps its name, address and owner, and the next walk still updates it.
#[tokio::test]
async fn a_report_of_a_mac_leaves_the_walked_port_to_its_walk() {
    let lab = Lab::new().await;
    let windows = lab.host("windows").await;
    let address = lab.address(windows.id).await;
    let table = |oper_status| {
        vec![
            InterfaceBase {
                ip_configured: true,
                oper_status: Some(oper_status),
                ..walked(windows.id, 1, "Ethernet", Some(mac(SNMP)))
            },
            walked(windows.id, 2, "Ethernet-WFP-0000", Some(mac(SNMP))),
        ]
    };
    lab.walk(&windows, table(IfOperStatus::Up)).await;
    let before = content(lab.ports(windows.id).await);
    assert!(
        before
            .iter()
            .any(|(_, _, port)| port.ip_address_id == Some(address.id))
    );

    let report = mac_only(windows.id, AttributeSource::ProfinetDcp, None);
    lab.report(&windows, vec![report]).await;
    let content_after = content(lab.ports(windows.id).await);
    // The MAC itself may be attributed to the report, which heard it from the device.
    let without_mac = |rows: Vec<(Uuid, DateTime<Utc>, InterfaceBase)>| {
        rows.into_iter()
            .map(|(id, created_at, mut base)| {
                base.mac_address = None;
                (id, created_at, base)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(without_mac(content_after), without_mac(before));

    lab.walk(&windows, table(IfOperStatus::Down)).await;
    let port = lab
        .ports(windows.id)
        .await
        .into_iter()
        .find(|p| p.base.if_name.as_deref() == Some("Ethernet"))
        .unwrap();
    assert_eq!(port.base.oper_status, Some(IfOperStatus::Down));
    assert_eq!(port.base.ip_address_id, Some(address.id));
}

/// Recording a large site's ports gives the host lock back along the way too. What another write
/// changes meanwhile counts: a port it added is used, and a device whose address it removed gets
/// no port.
#[tokio::test]
async fn ports_are_recorded_from_current_rows_after_another_write_had_the_lock() {
    const DEVICES: usize = 40;
    let lab = Lab::new().await;
    let switch = lab.host("switch").await;
    let mut devices = Vec::new();
    for n in 0..DEVICES {
        let device = lab.host(&format!("device-{n}")).await;
        let raw = format!("f8:bc:12:dc:21:{n:02x}");
        let nic = MacEvidence::new(
            MacEvidenceValue(raw.parse().unwrap()),
            AttributeSource::ArpReply,
        );
        let address = IPAddress::new(IPAddressBase {
            mac_address: Some(nic.clone()),
            ..lab.address(device.id).await.base
        });
        let old = StorableFilter::<IPAddress>::new_from_host_ids(&[device.id]);
        lab.storage
            .ip_addresses
            .delete_by_filter(old)
            .await
            .unwrap();
        lab.storage.ip_addresses.create(&address).await.unwrap();
        let access = lab
            .store(InterfaceBase {
                fdb_macs: Some(FdbMacs::new(FdbMacsValue(vec![raw]), SNMP)),
                ..walked(switch.id, n as i32 + 1, &format!("Gi0/{n}"), None)
            })
            .await;
        lab.link(
            access.id,
            Neighbor::Host(device.id),
            AttributeSource::ForwardingTable,
        )
        .await;
        devices.push((device.id, address.id, nic, access.id));
    }
    let hosts = lab.services.host_service.clone();

    let first = hosts.lock_host_dedup(lab.site_id).await.unwrap();
    let scan = async {
        let scan_time = crate::server::shared::clock::now();
        hosts
            .resolve_fdb_links(lab.site_id, scan_time)
            .await
            .unwrap();
    };
    let host_write = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let queued = hosts.lock_host_dedup(lab.site_id);
        let release = async {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            first.release().await.unwrap();
        };
        let (turn, ()) = tokio::join!(queued, release);
        let mut waiting = Vec::new();
        for device in &devices {
            if lab.ports(device.0).await.is_empty() {
                waiting.push(device.clone());
            }
        }
        assert!(
            (2..DEVICES).contains(&waiting.len()),
            "the write went between two groups, not with {} of {DEVICES} devices left",
            waiting.len()
        );
        let (listed, _, nic, listed_access) = waiting[0].clone();
        let port = lab.store(walked(listed, 1, "eth0", Some(nic))).await;
        let (moved, address, _, _) = waiting[1].clone();
        lab.storage.ip_addresses.delete(&address).await.unwrap();
        turn.unwrap().release().await.unwrap();
        (port, listed_access, moved)
    };
    let ((), (port, listed_access, moved)) = tokio::join!(scan, host_write);

    assert_eq!(
        lab.port_ids(port.base.host_id).await,
        HashSet::from([port.id])
    );
    let linked: Vec<Neighbor> = lab
        .links(listed_access)
        .await
        .into_iter()
        .map(|row| row.neighbor)
        .collect();
    assert_eq!(linked, vec![Neighbor::Interface(port.id)]);
    assert!(lab.ports(moved).await.is_empty());
    for (device, ..) in devices.iter().filter(|d| d.0 != moved) {
        assert_eq!(lab.ports(*device).await.len(), 1);
    }
}

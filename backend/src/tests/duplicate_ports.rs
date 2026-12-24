//! One port is one interface row, whichever source reported it first.
//!
//! A switch's forwarding table and an LLDP neighbour can both name a device's port by its MAC and
//! nothing else. Driven through `resolve_lldp_links` and `resolve_fdb_links` in the order session
//! completion runs them, because each reads what the other wrote.

use std::collections::HashSet;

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
        FdbMacs, FdbMacsValue, Interface, InterfaceBase, InterfaceDataComplete, if_type,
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
};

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
        let switch = self.host("learning-switch").await;
        self.store(InterfaceBase {
            fdb_macs: Some(FdbMacs::new(FdbMacsValue(vec![MAC.to_string()]), SNMP)),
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

    /// Submit `ports` as `device`'s whole ifTable, the way a daemon does.
    async fn walk(&self, device: &Host, ports: Vec<InterfaceBase>) {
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
                true,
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

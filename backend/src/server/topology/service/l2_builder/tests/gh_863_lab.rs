//! GH #863: the SNMP lab's `switch-unmanaged-ap-01`, as a person tests it.
//!
//! Gi0/8 learns an access point that answers nothing (.10) and two clients (.21, .22). Gi0/9 is down
//! and learns nothing. Gi0/11 learns an access point that speaks LLDP and its client (.23). A person
//! set .10 as the device at the other end of Gi0/8, Gi0/9 and Gi0/11.

use super::*;
use crate::server::interfaces::r#impl::base::{FdbMacs, FdbMacsValue, IfOperStatus};

const AP_MAC: &str = "00:1a:2b:86:3a:01";
const LOBBY_MAC: &str = "00:1a:2b:86:3b:01";
const LAPTOP_MAC: &str = "00:1a:2b:86:3c:01";
const PHONE_MAC: &str = "00:1a:2b:86:3c:02";
const TABLET_MAC: &str = "00:1a:2b:86:3c:03";

fn mac(raw: &str) -> MacEvidence {
    MacEvidence::new(
        MacEvidenceValue(raw.parse().unwrap()),
        AttributeSource::ArpReply,
    )
}

/// A device the switch's ARP cache made: an address carrying its MAC, and the port the
/// forwarding-table pass minted to hold that address.
struct Device {
    host: Host,
    address: IPAddress,
    port: Interface,
}

fn device(name: &str, raw_mac: &str) -> Device {
    let host = make_host(name);
    let address = IPAddress::new(IPAddressBase {
        host_id: host.id,
        mac_address: Some(mac(raw_mac)),
        ..Default::default()
    });
    let port = Interface::new(InterfaceBase {
        host_id: host.id,
        if_descr: Some(raw_mac.to_uppercase()),
        mac_address: Some(mac(raw_mac)),
        ip_address_id: Some(address.id),
        interface_source: AttributeSource::ForwardingTable,
        ..Default::default()
    });
    Device {
        host,
        address,
        port,
    }
}

fn learning(host_id: Uuid, if_index: i32, learned: &[&str]) -> Interface {
    let mut port = make_if_entry(host_id, if_index, if_type::ETHERNET_CSMA_CD);
    if !learned.is_empty() {
        port.base.fdb_macs = Some(FdbMacs::new(
            FdbMacsValue(learned.iter().map(|m| m.to_uppercase()).collect()),
            AttributeSource::Probe(ClientProbe::Snmp),
        ));
    }
    port
}

fn manual(interface_id: Uuid, host_id: Uuid) -> InterfaceNeighborRow {
    InterfaceNeighborRow {
        source: AttributeSource::Manual,
        ..neighbor_row(interface_id, Neighbor::Host(host_id))
    }
}

struct Lab {
    switch: Host,
    gi8: Interface,
    gi9: Interface,
    gi11: Interface,
    ap: Device,
    lobby: Device,
    lobby_eth0: Interface,
    laptop: Device,
    phone: Device,
    tablet: Device,
    radio: Interface,
}

impl Lab {
    fn new() -> Self {
        let switch = make_host("switch-unmanaged-ap-01");
        let gi8 = learning(switch.id, 8, &[LAPTOP_MAC, AP_MAC, PHONE_MAC]);
        let mut gi9 = learning(switch.id, 9, &[]);
        gi9.base.oper_status = Some(IfOperStatus::Down);
        let gi11 = learning(switch.id, 11, &[LOBBY_MAC, TABLET_MAC]);
        let ap = device("10.86.3.10", AP_MAC);
        let lobby = device("10.86.3.11", LOBBY_MAC);
        // The port the lobby AP advertises over LLDP, recorded on it from that advertisement.
        let lobby_eth0 = Interface::new(InterfaceBase {
            host_id: lobby.host.id,
            if_name: Some("eth0".to_string()),
            ..Default::default()
        });
        let laptop = device("10.86.3.21", LAPTOP_MAC);
        let phone = device("10.86.3.22", PHONE_MAC);
        let tablet = device("10.86.3.23", TABLET_MAC);
        // The Wi-Fi interface a person added to .10.
        let radio = Interface::new(InterfaceBase {
            host_id: ap.host.id,
            if_name: Some("wlan0".to_string()),
            if_descr: Some("Boardroom radio".to_string()),
            if_type: Some(if_type::IEEE80211),
            interface_source: AttributeSource::Manual,
            ..Default::default()
        });
        Self {
            switch,
            gi8,
            gi9,
            gi11,
            ap,
            lobby,
            lobby_eth0,
            laptop,
            phone,
            tablet,
            radio,
        }
    }

    fn devices(&self) -> [&Device; 5] {
        [
            &self.ap,
            &self.lobby,
            &self.laptop,
            &self.phone,
            &self.tablet,
        ]
    }

    /// L2 for the lab, with .10's radio or without it, and the person-set rows given.
    fn build(&self, with_radio: bool, manual_ports: &[&Interface]) -> (Vec<Node>, Vec<Edge>) {
        let mut hosts = vec![self.switch.clone()];
        let mut interfaces = vec![
            self.gi8.clone(),
            self.gi9.clone(),
            self.gi11.clone(),
            self.lobby_eth0.clone(),
        ];
        let mut ip_addresses = Vec::new();
        for d in self.devices() {
            hosts.push(d.host.clone());
            interfaces.push(d.port.clone());
            ip_addresses.push(d.address.clone());
        }
        if with_radio {
            interfaces.push(self.radio.clone());
        }
        let mut neighbours = vec![InterfaceNeighborRow {
            source: AttributeSource::Probe(ClientProbe::Snmp),
            ..neighbor_row(self.gi11.id, Neighbor::Interface(self.lobby_eth0.id))
        }];
        neighbours.extend(manual_ports.iter().map(|p| manual(p.id, self.ap.host.id)));
        let candidates = vec![lldp_candidate(self.gi11.id)];

        let options = TopologyOptions::default();
        let ctx = TopologyContext::new(
            &hosts,
            &ip_addresses,
            &[],
            &[],
            &[],
            &[],
            &[],
            &interfaces,
            &[],
            &[],
            &options,
            crate::server::topology::types::views::TopologyView::L2Physical,
        )
        .with_neighbours(&neighbours)
        .with_candidates(&candidates);
        L2Builder.build(&ctx, &l2_grouping())
    }
}

/// Every edge, as (kind, source, target), for asserting and for printing on failure.
fn summary(edges: &[Edge]) -> Vec<(&'static str, Uuid, Uuid)> {
    let mut out: Vec<_> = edges
        .iter()
        .map(|e| {
            let kind = match e.edge_type {
                EdgeType::PhysicalLink { .. } => "physical",
                EdgeType::NeighborLink { .. } => "neighbor",
                EdgeType::WirelessLink { .. } => "wireless",
                EdgeType::ReachedThrough { .. } => "reached_through",
                _ => "other",
            };
            (kind, e.source, e.target)
        })
        .collect();
    out.sort();
    out
}

fn assert_drawn(nodes: &[Node], edges: &[Edge]) {
    for edge in edges {
        assert!(
            nodes.iter().any(|n| n.id == edge.source) && nodes.iter().any(|n| n.id == edge.target),
            "every edge lands on drawn nodes: {edge:?}"
        );
    }
}

/// Gi0/8's person-set device draws from Gi0/8, and the port's other devices hang off it.
#[test]
fn the_unmanaged_ap_on_gi0_8_draws_from_the_port_with_both_clients_behind_it() {
    let lab = Lab::new();
    let (nodes, edges) = lab.build(false, &[&lab.gi8]);
    let drawn = summary(&edges);
    assert_drawn(&nodes, &edges);

    let ap_box = L2Builder::container_id_for_host(lab.ap.host.id);
    assert!(
        drawn.contains(&("neighbor", lab.gi8.id, ap_box)),
        "Gi0/8 to .10, from the port: {drawn:?}"
    );
    for client in [&lab.laptop, &lab.phone] {
        assert!(
            drawn.contains(&("reached_through", ap_box, client.port.id)),
            "{} behind .10: {drawn:?}",
            client.host.base.name
        );
    }
}

/// With a Wi-Fi interface on .10, Gi0/8's clients draw as wireless links on it.
#[test]
fn the_unmanaged_ap_with_a_radio_draws_its_clients_as_wireless_links() {
    let lab = Lab::new();
    let (nodes, edges) = lab.build(true, &[&lab.gi8]);
    let drawn = summary(&edges);
    assert_drawn(&nodes, &edges);
    for client in [&lab.laptop, &lab.phone] {
        assert!(
            drawn.contains(&("wireless", lab.radio.id, client.port.id)),
            "{} on .10's radio: {drawn:?}",
            client.host.base.name
        );
    }
}

/// Each port a person set .10 on draws its own edge, including the port that is down, and a
/// second device on Gi0/11 sits beside the LLDP neighbour there.
#[test]
fn each_port_set_to_the_same_device_draws_its_own_edge() {
    let lab = Lab::new();
    let (nodes, edges) = lab.build(true, &[&lab.gi8, &lab.gi9, &lab.gi11]);
    let drawn = summary(&edges);
    assert_drawn(&nodes, &edges);

    let ap_box = L2Builder::container_id_for_host(lab.ap.host.id);
    for port in [&lab.gi8, &lab.gi9, &lab.gi11] {
        assert!(
            drawn.contains(&("neighbor", port.id, ap_box)),
            "{} to .10: {drawn:?}",
            port.display_name()
        );
    }
    assert!(
        drawn.contains(&("physical", lab.gi11.id, lab.lobby_eth0.id)),
        "Gi0/11 keeps its LLDP link: {drawn:?}"
    );
}

/// Once Gi0/8's row is removed, the devices it learned draw from it again, .10 included, even
/// though .10 is still set on other ports.
#[test]
fn removing_gi0_8s_device_draws_all_three_from_the_port_again() {
    let lab = Lab::new();
    let (nodes, edges) = lab.build(true, &[&lab.gi9, &lab.gi11]);
    let drawn = summary(&edges);
    assert_drawn(&nodes, &edges);
    for d in [&lab.ap, &lab.laptop, &lab.phone] {
        assert!(
            drawn.contains(&("physical", lab.gi8.id, d.port.id)),
            "{} straight off Gi0/8: {drawn:?}",
            d.host.base.name
        );
    }
}

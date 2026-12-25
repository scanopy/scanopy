use std::net::Ipv4Addr;

use mac_address::MacAddress;

use crate::daemon::discovery::integration::snmp::sim::CommunityVersions;
use crate::daemon::discovery::integration::snmp::sim::lldp::{
    Advertised, LldpTable, RemoteNeighbour,
};
use crate::daemon::discovery::integration::snmp::sim::mibs::{
    ArpTable, BridgeTable, FdbEntry, IpAddrRow, IpAddrTable,
};
use crate::daemon::discovery::integration::snmp::sim::tables::{IfRow, IfTable};
use crate::daemon::discovery::integration::snmp::sim::transport::Handler;
use crate::daemon::discovery::integration::snmp::sim::wire::MacEncoding;
use crate::daemon::discovery::integration::snmp::sim::{Purpose, SimDevice, Tables};
use crate::daemon::discovery::integration::snmp::types::{ArpEntry, SystemInfo};
use crate::server::credentials::r#impl::types::CredentialType;
use crate::server::interfaces::r#impl::base::if_type;
use crate::server::lldp::{LldpChassisId, LldpPortId};

use super::inline;

/// A switch that reports one far-end port twice: the LLDP neighbour on Gi0/1 names it by MAC, and
/// the forwarding table learns the same MAC there. The switch's ARP cache gives the device its
/// address and MAC, so one scan carries all three. The server used to store the port once for LLDP
/// and once for the forwarding table, and then could not tell the two rows apart.
pub fn device() -> SimDevice {
    SimDevice {
        name: "switch-mac-port-id-01",
        ip: Ipv4Addr::UNSPECIFIED,
        purpose: Purpose::Regression {
            issue: "duplicate ports in link resolution",
            defect: "a far-end port named by MAC over LLDP and learned in the forwarding table was stored twice, so links to it ended on the device",
        },
        credential: CredentialType::SnmpCommunity {
            community: inline("netdefault"),
        },
        community_versions: CommunityVersions::Both,
        system: SystemInfo {
            sys_descr: Some("HP J9773A 2530-24G-PoEP Switch, revision YA.16.10.0012".into()),
            sys_object_id: Some("1.3.6.1.4.1.11.2.3.7.11.137".into()),
            sys_name: Some("switch-mac-port-id-01".into()),
            sys_location: Some("Office Floor 3, Comms Cupboard".into()),
            sys_contact: Some("netops@example.com".into()),
            sys_services: Some(6),
            sys_uptime: None,
            if_number: None,
        },
        tables: tables(),
        arp_handler: Handler::Normal,
        suppresses: Vec::new(),
        rejects_getbulk: None,
    }
}

/// The desk phone on Gi0/1.
const PHONE_MAC: &str = "00:1a:2b:87:4a:01";

/// The routed voice VLAN's interface, which holds `10.86.4.1`.
const VLAN_IF_INDEX: i32 = 100;

fn mac(raw: &str) -> MacAddress {
    raw.parse().unwrap()
}

fn tables() -> Tables {
    Tables {
        if_table: Some(if_table()),
        lldp: Some(lldp_table()),
        bridge: BridgeTable::derived().fdb(vec![FdbEntry::learned(mac(PHONE_MAC), 1)]),
        arp: ArpTable::new(vec![ArpEntry {
            if_index: VLAN_IF_INDEX,
            mac_address: mac(PHONE_MAC),
            ip_address: "10.86.4.10".parse().unwrap(),
        }]),
        ip_addr: IpAddrTable {
            rows: vec![IpAddrRow {
                address: "10.86.4.1".parse().unwrap(),
                if_index: VLAN_IF_INDEX,
                netmask: "255.255.255.0".parse().unwrap(),
            }],
        },
        ..Default::default()
    }
}

fn if_table() -> IfTable {
    let mut rows: Vec<IfRow> = (1..=4)
        .map(|n| {
            IfRow::port(
                n,
                &format!("GigabitEthernet0/{n}"),
                Some(mac(&format!("00:1a:2b:87:00:{n:02x}"))),
            )
            .name(&format!("Gi0/{n}"))
            .high_speed()
        })
        .collect();
    rows.push(
        IfRow::virtual_if(VLAN_IF_INDEX, "Vlan87", if_type::PROP_VIRTUAL)
            .name("Vlan87")
            .mac(mac("00:1a:2b:87:00:64")),
    );
    IfTable::new(rows)
}

fn lldp_table() -> LldpTable {
    LldpTable::new(
        Advertised::text(
            LldpChassisId::MacAddress("00:1a:2b:87:00:00".into()),
            MacEncoding::AsciiLower,
        ),
        "switch-mac-port-id-01",
    )
    .neighbours(vec![
        RemoteNeighbour::new(
            1,
            Advertised::text(
                LldpChassisId::MacAddress(PHONE_MAC.into()),
                MacEncoding::AsciiLower,
            ),
            Advertised::text(
                LldpPortId::MacAddress(PHONE_MAC.into()),
                MacEncoding::AsciiLower,
            ),
        )
        .sys_name("desk-phone-301"),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::integration::snmp::sim::harness;

    /// One scan reads the phone's MAC from all three tables, which is what the scenario rests on.
    #[tokio::test]
    async fn the_scan_reads_the_far_end_port_from_lldp_and_the_forwarding_table() {
        let scan = harness::scan("switch-mac-port-id-01").await;

        assert_eq!(scan.neighbours.records.len(), 1);
        assert_eq!(scan.fdb.records.len(), 1);
        assert_eq!(scan.fdb.records[0].mac_address, mac(PHONE_MAC));
        assert_eq!(scan.fdb.records[0].if_index, Some(1));
        assert_eq!(scan.arp.records.len(), 1);
        assert_eq!(scan.arp.records[0].mac_address, mac(PHONE_MAC));
    }
}

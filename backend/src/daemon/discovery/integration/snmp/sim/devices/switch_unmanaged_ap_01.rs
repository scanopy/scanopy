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

/// GH #863: wireless clients behind access points on a switch port. The switch routes the
/// `10.86.3.0/24` office VLAN, so its ARP cache turns every device below into a known host, and its
/// forwarding table places them on ports:
///
/// - Gi0/8 faces an access point that answers neither SNMP nor LLDP. The port learns the AP and two
///   Wi-Fi clients, and nothing a scan reads says the clients sit behind the AP. A person sets the
///   AP as the port's connected device.
/// - Gi0/9 is down and learns nothing: a person-set device there is flagged as unconfirmed.
/// - Gi0/11 faces an access point that does speak LLDP. The port learns it and one client, and the
///   LLDP neighbour alone places the client behind it.
pub fn device() -> SimDevice {
    SimDevice {
        name: "switch-unmanaged-ap-01",
        ip: Ipv4Addr::UNSPECIFIED,
        purpose: Purpose::Regression {
            issue: "#863",
            defect: "every device a port's forwarding table learned was drawn as plugged straight into the port, so Wi-Fi clients behind an access point sat beside it in L2",
        },
        credential: CredentialType::SnmpCommunity {
            community: inline("netdefault"),
        },
        community_versions: CommunityVersions::Both,
        system: SystemInfo {
            sys_descr: Some(
                "Cisco IOS Software, C2960X Software (C2960X-UNIVERSALK9-M), Version 15.2(7)E8"
                    .into(),
            ),
            sys_object_id: Some("1.3.6.1.4.1.9.1.1208".into()),
            sys_name: Some("switch-unmanaged-ap-01".into()),
            sys_location: Some("Office Floor 2, Comms Cupboard".into()),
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

/// The unmanaged AP on Gi0/8 and its two Wi-Fi clients.
pub const UNMANAGED_AP_MAC: &str = "00:1a:2b:86:3a:01";
pub const LAPTOP_MAC: &str = "00:1a:2b:86:3c:01";
pub const PHONE_MAC: &str = "00:1a:2b:86:3c:02";
/// The LLDP-speaking AP on Gi0/11 and its one client.
pub const LLDP_AP_MAC: &str = "00:1a:2b:86:3b:01";
pub const TABLET_MAC: &str = "00:1a:2b:86:3c:03";

/// The routed office VLAN's interface, which holds `10.86.3.1`.
const VLAN_IF_INDEX: i32 = 100;

fn mac(raw: &str) -> MacAddress {
    raw.parse().unwrap()
}

fn tables() -> Tables {
    Tables {
        if_table: Some(if_table()),
        lldp: Some(lldp_table()),
        bridge: bridge_table(),
        arp: arp_table(),
        ip_addr: IpAddrTable {
            rows: vec![IpAddrRow {
                address: "10.86.3.1".parse().unwrap(),
                if_index: VLAN_IF_INDEX,
                netmask: "255.255.255.0".parse().unwrap(),
            }],
        },
        ..Default::default()
    }
}

/// Twelve access ports, numbered so bridge port N is ifIndex N, plus the routed VLAN.
pub fn if_table() -> IfTable {
    let mut rows: Vec<IfRow> = (1..=12)
        .map(|n| {
            let row = IfRow::port(
                n,
                &format!("GigabitEthernet0/{n}"),
                Some(mac(&format!("00:1a:2b:86:00:{n:02x}"))),
            )
            .name(&format!("Gi0/{n}"))
            .high_speed();
            match n {
                8 => row.alias("Boardroom AP (unmanaged)"),
                9 => row.alias("Spare AP drop").oper_down(),
                11 => row.alias("Lobby AP"),
                _ => row,
            }
        })
        .collect();
    rows.push(
        IfRow::virtual_if(VLAN_IF_INDEX, "Vlan86", if_type::PROP_VIRTUAL)
            .name("Vlan86")
            .mac(mac("00:1a:2b:86:00:64")),
    );
    IfTable::new(rows)
}

/// Gi0/8 learns the unmanaged AP and both clients; Gi0/11 the LLDP AP and its client.
pub fn bridge_table() -> BridgeTable {
    BridgeTable::derived().fdb(vec![
        FdbEntry::learned(mac(UNMANAGED_AP_MAC), 8),
        FdbEntry::learned(mac(LAPTOP_MAC), 8),
        FdbEntry::learned(mac(PHONE_MAC), 8),
        FdbEntry::learned(mac(LLDP_AP_MAC), 11),
        FdbEntry::learned(mac(TABLET_MAC), 11),
    ])
}

/// Only the AP on Gi0/11 speaks LLDP. It names itself by the MAC its address carries, so the
/// neighbour resolves to the host the ARP cache made.
pub fn lldp_table() -> LldpTable {
    LldpTable::new(
        Advertised::text(
            LldpChassisId::MacAddress("00:1a:2b:86:00:00".into()),
            MacEncoding::AsciiLower,
        ),
        "switch-unmanaged-ap-01",
    )
    .neighbours(vec![
        RemoteNeighbour::new(
            11,
            Advertised::text(
                LldpChassisId::MacAddress(LLDP_AP_MAC.into()),
                MacEncoding::AsciiLower,
            ),
            Advertised::octets(LldpPortId::InterfaceName("eth0".into())),
        )
        .sys_name("lobby-ap"),
    ])
}

/// Every device behind the APs, by the address the office VLAN gave it.
pub fn arp_table() -> ArpTable {
    let entry = |raw_mac: &str, ip: &str| ArpEntry {
        if_index: VLAN_IF_INDEX,
        mac_address: mac(raw_mac),
        ip_address: ip.parse().unwrap(),
    };
    ArpTable::new(vec![
        entry(UNMANAGED_AP_MAC, "10.86.3.10"),
        entry(LLDP_AP_MAC, "10.86.3.11"),
        entry(LAPTOP_MAC, "10.86.3.21"),
        entry(PHONE_MAC, "10.86.3.22"),
        entry(TABLET_MAC, "10.86.3.23"),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::integration::snmp::sim::harness;

    /// A scan reads what the scenario rests on: the APs and clients in the forwarding table on
    /// their ports, each with an address in the ARP cache, and the one LLDP neighbour.
    #[tokio::test]
    async fn the_scan_reads_both_access_points_and_their_clients() {
        let scan = harness::scan("switch-unmanaged-ap-01").await;

        let learned_on = |raw: &str| {
            scan.fdb
                .records
                .iter()
                .find(|r| r.mac_address == mac(raw))
                .map(|r| r.if_index)
        };
        for raw in [UNMANAGED_AP_MAC, LAPTOP_MAC, PHONE_MAC] {
            assert_eq!(learned_on(raw), Some(Some(8)), "{raw} on Gi0/8");
        }
        for raw in [LLDP_AP_MAC, TABLET_MAC] {
            assert_eq!(learned_on(raw), Some(Some(11)), "{raw} on Gi0/11");
        }
        assert_eq!(scan.arp.records.len(), 5);
        assert_eq!(scan.neighbours.records.len(), 1);
        assert!(scan.fdb.complete, "a full read is complete");
    }

    /// The lab agent at this address, under load, served the forwarding table's port column for
    /// only two of its five entries and then answered "no such object", which reads as the end of
    /// the column. The scan logged `count=2 complete=true`, and the server replaced the stored
    /// table with what was left. A port column that lists fewer rows than the address column
    /// stopped early: the read is not complete, the rows that came through whole are kept, and the
    /// run says the forwarding table was cut short.
    #[tokio::test]
    async fn a_forwarding_table_column_that_stops_early_is_not_a_complete_read() {
        use crate::daemon::discovery::integration::snmp::sim::mibs::FdbColumn;

        let mut device =
            crate::daemon::discovery::integration::snmp::sim::device("switch-unmanaged-ap-01");
        device.tables.bridge = bridge_table().fdb_column_stops_after(FdbColumn::Port, 2);
        let collected = harness::collect(&device).await;

        assert_eq!(
            collected.fdb.records.len(),
            2,
            "the rows read whole are kept"
        );
        assert!(
            !collected.fdb.complete,
            "a column that listed fewer rows than its siblings stopped early"
        );
        assert!(
            !collected.outcome.bridge_forwarding.complete,
            "the run's forwarding-table group reads as cut short"
        );
    }
}

use std::net::Ipv4Addr;

use crate::daemon::discovery::integration::snmp::sim::mibs::{
    BridgeTable, StpPort, StpTable, VtpTable,
};
use crate::daemon::discovery::integration::snmp::sim::tables::{IfRow, IfTable};
use crate::daemon::discovery::integration::snmp::sim::transport::Handler;
use crate::daemon::discovery::integration::snmp::sim::{Purpose, SimDevice, Tables};
use crate::daemon::discovery::integration::snmp::types::{SystemInfo, VlanInfo};
use crate::server::credentials::r#impl::types::CredentialType;

use super::inline;

use crate::daemon::discovery::integration::snmp::sim::CommunityVersions;

pub fn device() -> SimDevice {
    SimDevice {
        name: "switch-vtp-01",
        ip: Ipv4Addr::UNSPECIFIED,
        purpose: Purpose::Control {
            role: "a Cisco switch whose VLAN names come from CISCO-VTP-MIB with none in Q-BRIDGE; the only device that answers the VTP fallback, and one the TP-Link VLAN walk must never reach. Also the lab's PVST+ switch: its default view serves VLAN 1's tree, where nobody set a root priority and it elected itself, and `netdefault@10` serves VLAN 10's, whose configured root is elsewhere",
        },
        credential: CredentialType::SnmpCommunity {
            community: inline("netdefault"),
        },
        community_versions: CommunityVersions::Both,
        system: SystemInfo {
            sys_descr: Some(
                "Cisco IOS Software, C3560 Software (C3560-IPSERVICESK9-M), Version 12.2(55)SE12"
                    .into(),
            ),
            sys_object_id: Some("1.3.6.1.4.1.9.1.563".into()),
            sys_name: Some("switch-vtp-01".into()),
            sys_location: Some("Server Room B, Rack 2".into()),
            sys_contact: Some("netops@example.com".into()),
            sys_services: Some(6),
            sys_uptime: None,
            // Published from the ifTable at emission, never stored.
            if_number: None,
        },
        tables: Tables {
            if_table: Some(if_table()),
            bridge: BridgeTable::derived().stp(vlan1_tree()),
            vtp: vtp_table(),
            vlan_bridges: vec![(10, BridgeTable::derived().stp(vlan10_tree()))],
            ..Default::default()
        },
        arp_handler: Handler::Normal,
        suppresses: Vec::new(),
        rejects_getbulk: None,
    }
}

pub fn if_table() -> IfTable {
    IfTable::new(vec![
        IfRow::port(
            10001,
            "FastEthernet0/1",
            Some("00:1a:2b:00:56:01".parse().unwrap()),
        )
        .name("Fa0/1"),
        IfRow::port(
            10002,
            "FastEthernet0/2",
            Some("00:1a:2b:00:56:02".parse().unwrap()),
        )
        .name("Fa0/2"),
        IfRow::port(
            10101,
            "GigabitEthernet0/1",
            Some("00:1a:2b:00:56:65".parse().unwrap()),
        )
        .name("Gi0/1"),
    ])
}

const BRIDGE_ADDRESS: &str = "00:1a:2b:00:56:00";

/// VLAN 1: no configured priority anywhere, and this switch has the lowest MAC on it.
fn vlan1_tree() -> StpTable {
    StpTable::root(BRIDGE_ADDRESS.parse().unwrap(), 32768, &[1, 2, 3])
}

/// VLAN 10: the root is a distribution switch at 4096, reached through Gi0/1; Fa0/2 is a second
/// path to it, blocked.
pub fn vlan10_tree() -> StpTable {
    let own = (32778, BRIDGE_ADDRESS.parse().unwrap());
    let root = (4106, "00:1a:2b:00:99:00".parse().unwrap());
    StpTable {
        bridge_address: own.1,
        priority: own.0,
        designated_root: root,
        root_cost: 4,
        root_port: 3,
        ports: vec![
            StpPort::forwarding(1, own),
            StpPort::blocking(2, root),
            StpPort::forwarding(3, root),
        ],
    }
}

pub fn vtp_table() -> VtpTable {
    let vlan = |vlan_id: u16, name: &str| VlanInfo {
        vlan_id,
        name: name.into(),
    };
    VtpTable {
        vlans: vec![vlan(1, "default"), vlan(10, "DATA"), vlan(20, "VOICE")],
    }
}

#[cfg(test)]
mod tests {
    use crate::daemon::discovery::integration::snmp::oids::vlan;
    use crate::daemon::discovery::integration::snmp::sim::harness;

    /// VLAN names read through the VTP fallback, with nothing asked of TP-Link's tree.
    #[tokio::test]
    async fn vlan_names_come_from_vtp_and_no_tplink_walk_is_sent() {
        let (scan, requests) = harness::recorded_scan("switch-vtp-01").await;

        let vlans: Vec<(u16, &str)> = scan
            .vlans
            .iter()
            .map(|v| (v.vlan_id, v.name.as_str()))
            .collect();
        assert_eq!(vlans, vec![(1, "default"), (10, "DATA"), (20, "VOICE")]);
        assert!(scan.vlan_membership.is_empty());

        assert!(
            !requests
                .iter()
                .any(|r| r.is_under(vlan::tplink::TPLINK_DOT1Q_VLAN_MIB)),
            "a Cisco agent was asked for TP-Link's VLAN tables"
        );
    }
}

#[cfg(test)]
mod spanning_tree_tests {
    use std::net::IpAddr;

    use crate::daemon::discovery::integration::snmp::queries::query_spanning_tree;
    use crate::daemon::discovery::integration::snmp::query_bridge_port_mapping;
    use crate::daemon::discovery::integration::snmp::session::SnmpContext;
    use crate::daemon::discovery::integration::snmp::sim;
    use crate::daemon::discovery::integration::snmp::sim::udp::UdpAgent;
    use crate::server::hosts::r#impl::spanning_tree::SpanningTreePortRole;

    /// PVST+: the default view answers with VLAN 1's tree, and `community@10` with VLAN 10's,
    /// whose root is another switch and whose second path to it is an alternate port.
    #[tokio::test]
    async fn each_vlan_view_serves_its_own_tree() {
        let device = sim::device("switch-vtp-01");
        let agent = UdpAgent::start(&device).await;
        let ip: IpAddr = agent.ip();

        let mut default = agent.session(&device.credential).await;
        let ports = query_bridge_port_mapping(&mut default, ip).await.unwrap();
        let vlan1 = query_spanning_tree(&mut default, ip, &ports, None)
            .await
            .unwrap();
        let vlan1_tree = vlan1.records.instance.expect("VLAN 1's tree");
        assert_eq!(
            vlan1_tree.designated_root.address,
            vlan1.records.bridge_address.unwrap(),
            "VLAN 1's root is the switch itself"
        );

        let mut vlan10 = agent
            .session_in(&device.credential, SnmpContext::Vlan(10))
            .await;
        let ports = query_bridge_port_mapping(&mut vlan10, ip).await.unwrap();
        let read = query_spanning_tree(&mut vlan10, ip, &ports, Some(10))
            .await
            .unwrap();
        assert!(read.complete);
        let tree = read.records.instance.expect("VLAN 10's tree");
        assert_eq!(tree.vlan, Some(10));
        assert_eq!(tree.designated_root.address, "00:1a:2b:00:99:00");
        assert_eq!(tree.designated_root.priority, 4106);
        assert_eq!(tree.root_port_if_index, Some(10101));
        let roles: Vec<(i32, SpanningTreePortRole)> =
            tree.ports.iter().map(|p| (p.if_index, p.role)).collect();
        assert_eq!(
            roles,
            vec![
                (10001, SpanningTreePortRole::Designated),
                (10002, SpanningTreePortRole::Alternate),
                (10101, SpanningTreePortRole::Root),
            ]
        );
    }
}

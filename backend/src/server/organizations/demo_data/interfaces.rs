//! SNMP interface data for the demo hosts.
//!
//! Kept as one file rather than split further: this is one hand-authored interface table
//! (the HQ/DC split lives in the inline comments below), not a set of independent
//! responsibilities -- splitting it would fragment a single dataset without adding clarity.

use super::*;

/// Every demo interface, and its VLAN membership, reads as an SNMP walk of its device.
const SNMP: AttributeSource = AttributeSource::Probe(ClientProbe::Snmp);

/// The MACs of the two shop-floor Hirschmann switches (OUI 00:80:63), learned on HQ switch ports 8
/// (still unconfirmed) and 9 (`line-2-switch`, confirmed and labelled by a person).
const SHOP_FLOOR_SWITCH_MAC: &str = "00:80:63:2a:51:07";
const LINE_2_SWITCH_MAC: &str = "00:80:63:2a:51:3c";

/// The HQ switch port cabled to the annex, which LLDP is the only record of.
const ANNEX_UPLINK_PORT: i32 = 48;

/// The HQ switch port the unmanaged boardroom AP is plugged into, and the MACs its forwarding
/// table learns there: the AP itself, then the two devices on the AP's Wi-Fi. Match the MACs
/// `generate_hosts_and_services` gives `boardroom-ap`, `boardroom-appletv` and `hq-laptop-rkim`.
const BOARDROOM_AP_PORT: i32 = 10;
const BOARDROOM_AP_MAC: &str = "50:c7:bf:30:34:01";
const BOARDROOM_APPLETV_MAC: &str = "f0:18:98:30:33:01";
const BOARDROOM_LAPTOP_MAC: &str = "3c:22:fb:30:35:01";

/// The link a person set on HQ switch port 10: the boardroom AP answers neither SNMP nor LLDP,
/// so nothing a scan reads would name it.
pub(super) fn generate_manual_host_neighbor_updates() -> Vec<HostNeighborUpdate> {
    vec![HostNeighborUpdate {
        source_host_name: "unifi-usw-48".to_string(),
        source_if_index: BOARDROOM_AP_PORT,
        target_host_name: "boardroom-ap".to_string(),
        source: AttributeSource::Manual,
    }]
}

/// Build the SNMP interface rows for the demo hosts, plus the neighbor links
/// that `run_populate_demo` resolves to IDs once the hosts exist.
///
/// `neighbor_interface_id` is a self-FK to `interfaces(id)`, and the whole set is
/// inserted by one non-transactional `create_many`. That resolves today only
/// because all ~85 rows fit in a single chunk (39 bound columns per row, so
/// 65535 / 39 = 1680 rows per chunk), leaving a row free to reference a later row
/// in the same statement. Adding switches past that boundary would make a chunk-1
/// row pointing at a chunk-2 row fail deterministically — at which point the
/// insert needs one shared transaction with the FK deferred, not smaller chunks.
pub(super) fn generate_interfaces(
    sites: &[Site],
    hosts: &[&Host],
    ip_addresses: &[&IPAddress],
    vlans: &[Vlan],
    now: DateTime<Utc>,
) -> (Vec<Interface>, Vec<NeighborUpdate>) {
    let mut interfaces = Vec::new();
    let mut neighbor_updates = Vec::new();

    // By title rather than by stored name: the annex uplink has no name and is titled by the
    // chassis ID its neighbour advertised.
    let find_host = |name: &str| {
        hosts
            .iter()
            .find(|h| h.display_name(&[]).as_deref() == Some(name))
            .copied()
    };
    let find_ip_address = |host_id: Uuid| {
        ip_addresses
            .iter()
            .find(|i| i.base.host_id == host_id)
            .copied()
    };

    // VLAN lookup: (site_id, vlan_number) → VLAN entity UUID
    let find_vlan = |site_id: Uuid, vlan_number: u16| -> Option<Uuid> {
        vlans
            .iter()
            .find(|v| v.base.site_id == site_id && v.base.vlan_number == vlan_number)
            .map(|v| v.id)
    };
    let find_vlans = |site_id: Uuid, vlan_numbers: &[u16]| -> Option<Vec<Uuid>> {
        let ids: Vec<Uuid> = vlan_numbers
            .iter()
            .filter_map(|&n| find_vlan(site_id, n))
            .collect();
        if ids.is_empty() { None } else { Some(ids) }
    };

    // ========================================================================
    // HQ: pfSense firewall — multiple ip_addresses
    // ========================================================================
    if let Some(host) = find_host("pfsense-fw01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        // WAN interface
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("igb0".to_string()),
                if_name: None,
                if_alias: Some("WAN".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xa4, 0xbe, 0x2b, 0x10, 0x01, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });

        // LAN interface — connected to HQ switch port 1
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(2),
                if_descr: Some("igb1".to_string()),
                if_name: None,
                if_alias: Some("LAN".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xa4, 0xbe, 0x2b, 0x10, 0x01, 0x11])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "pfsense-fw01".to_string(),
            source_if_index: 2,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(1),
        });

        // OPT1 interface (disabled)
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(3),
                if_descr: Some("igb2".to_string()),
                if_name: None,
                if_alias: Some("OPT1".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Down),
                oper_status: Some(IfOperStatus::Down),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xa4, 0xbe, 0x2b, 0x10, 0x01, 0x12])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    // ========================================================================
    // HQ: TrueNAS — storage bond on switch port 2, management NIC on switch port 7
    // ========================================================================
    if let Some(host) = find_host("truenas-primary") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("lagg0".to_string()),
                if_name: None,
                if_alias: Some("LACP Bond".to_string()),
                if_type: Some(161),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xd0, 0x50, 0x99, 0x40, 0x17, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "truenas-primary".to_string(),
            source_if_index: 1,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(2),
        });

        // Management NIC — carries the HQ Management address, connected to switch port 7
        let management = ip_addresses
            .iter()
            .find(|i| i.base.host_id == host.id && i.base.name.as_deref() == Some("eno1"));
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(2),
                if_descr: Some("eno1".to_string()),
                if_name: None,
                if_alias: Some("Management".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xd0, 0x50, 0x99, 0x40, 0x17, 0x02])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: management.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 10),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "truenas-primary".to_string(),
            source_if_index: 2,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(7),
        });
    }

    // ========================================================================
    // HQ: Proxmox HV01 — with loopback, connected to switch port 3
    // ========================================================================
    if let Some(host) = find_host("proxmox-hv01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eno1".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0x20, 0x08, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "proxmox-hv01".to_string(),
            source_if_index: 1,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(3),
        });

        // Loopback
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(2),
                if_descr: Some("lo".to_string()),
                if_name: None,
                if_alias: None,
                if_type: Some(24),
                speed_bps: None,
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: None,
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    // ========================================================================
    // HQ: Proxmox HV02 — connected to switch port 4
    // ========================================================================
    if let Some(host) = find_host("proxmox-hv02") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eno1".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0x20, 0x09, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "proxmox-hv02".to_string(),
            source_if_index: 1,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(4),
        });
    }

    // ========================================================================
    // HQ: docker-prod01 — connected to switch port 5
    // ========================================================================
    if let Some(host) = find_host("docker-prod01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eth0".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0x20, 0x13, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "docker-prod01".to_string(),
            source_if_index: 1,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(5),
        });
    }

    // ========================================================================
    // HQ Switch — unifi-usw-48 (48 ports)
    // ========================================================================
    if let Some(host) = find_host("unifi-usw-48") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        // Port 1 ↔ pfsense-fw01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("Port 1/0/1".to_string()),
                if_name: None,
                if_alias: Some("pfSense uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x01])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 1,
            target_host_name: "pfsense-fw01".to_string(),
            target_if_index: Some(2),
        });

        // Port 2 ↔ truenas-primary
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(2),
                if_descr: Some("Port 1/0/2".to_string()),
                if_name: None,
                if_alias: Some("TrueNAS uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x02])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 2,
            target_host_name: "truenas-primary".to_string(),
            target_if_index: Some(1),
        });

        // Port 3 ↔ proxmox-hv01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(3),
                if_descr: Some("Port 1/0/3".to_string()),
                if_name: None,
                if_alias: Some("Proxmox HV01 uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x03])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 3,
            target_host_name: "proxmox-hv01".to_string(),
            target_if_index: Some(1),
        });

        // Port 4 ↔ proxmox-hv02
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(4),
                if_descr: Some("Port 1/0/4".to_string()),
                if_name: None,
                if_alias: Some("Proxmox HV02 uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x04])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 4,
            target_host_name: "proxmox-hv02".to_string(),
            target_if_index: Some(1),
        });

        // Port 5 ↔ docker-prod01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(5),
                if_descr: Some("Port 1/0/5".to_string()),
                if_name: None,
                if_alias: Some("Docker host uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x05])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 5,
            target_host_name: "docker-prod01".to_string(),
            target_if_index: Some(1),
        });

        // Port 6 ↔ unifi-ap-lobby (deferred via NeighborUpdate)
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(6),
                if_descr: Some("Port 1/0/6".to_string()),
                if_name: None,
                if_alias: Some("UniFi AP".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x06])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 6,
            target_host_name: "unifi-ap-lobby".to_string(),
            target_if_index: Some(1),
        });

        // Port 7 ↔ truenas-primary management NIC
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(7),
                if_descr: Some("Port 1/0/7".to_string()),
                if_name: None,
                if_alias: Some("TrueNAS mgmt".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x10, 0x03, 0x07])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 10),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: 7,
            target_host_name: "truenas-primary".to_string(),
            target_if_index: Some(2),
        });

        // Ports 8-48 — empty/down, except ports 8, 9, 10 and 48. Ports 8 and 9 face Hirschmann
        // industrial switches on the shop floor that answer no scan. Their MACs are what the HQ
        // switch's forwarding table knows of them (see the shop-floor hosts in
        // generate_hosts_and_services). Port 10 faces the unmanaged boardroom AP and learns it
        // and its two wireless clients. Port 48 is the annex uplink, known only by LLDP.
        for port_num in 8..=48 {
            let learned: Option<&[&str]> = match port_num {
                8 => Some(&[SHOP_FLOOR_SWITCH_MAC]),
                9 => Some(&[LINE_2_SWITCH_MAC]),
                BOARDROOM_AP_PORT => Some(&[
                    BOARDROOM_AP_MAC,
                    BOARDROOM_APPLETV_MAC,
                    BOARDROOM_LAPTOP_MAC,
                ]),
                _ => None,
            };
            interfaces.push(Interface {
                display_name: None,
                valid_from: now,
                valid_to: None,
                lineage_id: None,
                last_seen_at: now,
                last_discovery_id: None,
                first_discovery_id: None,
                id: Uuid::new_v4(),
                created_at: now,
                updated_at: now,
                base: InterfaceBase {
                    neighbor_candidates: Default::default(),
                    host_id: host.id,
                    site_id: site.id,
                    if_index: Some(port_num),
                    if_descr: Some(format!("Port 1/0/{}", port_num)),
                    if_name: None,
                    if_alias: None,
                    if_type: Some(6),
                    speed_bps: Some(1_000_000_000),
                    admin_status: Some(IfAdminStatus::Up),
                    oper_status: Some(if learned.is_some() || port_num == ANNEX_UPLINK_PORT {
                        IfOperStatus::Up
                    } else {
                        IfOperStatus::Down
                    }),
                    mac_address: Some(MacEvidence::new(
                        MacEvidenceValue(MacAddress::new([
                            0xfc,
                            0xec,
                            0xda,
                            0x10,
                            0x03,
                            port_num as u8,
                        ])),
                        AttributeSource::ArpReply,
                    )),
                    ip_address_id: None,
                    ip_configured: false,
                    fdb_macs: learned.map(|macs| {
                        FdbMacs::new(
                            FdbMacsValue(macs.iter().map(|mac| mac.to_string()).collect()),
                            SNMP,
                        )
                    }),
                    interface_source: SNMP,
                    vlan_membership_source: SNMP,
                    native_vlan_id: None,
                    vlan_ids: None,
                },
            });
        }
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-usw-48".to_string(),
            source_if_index: ANNEX_UPLINK_PORT,
            target_host_name: "hq-annex-uplink".to_string(),
            target_if_index: None,
        });
    }

    // ========================================================================
    // HQ: unifi-ap-lobby — single Interface for LLDP neighbor with switch port 6
    // ========================================================================
    if let Some(host) = find_host("unifi-ap-lobby") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eth0".to_string()),
                if_name: None,
                if_alias: Some("Ethernet".to_string()),
                if_type: Some(6),
                speed_bps: Some(1_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xfc, 0xec, 0xda, 0x30, 0x23, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "unifi-ap-lobby".to_string(),
            source_if_index: 1,
            target_host_name: "unifi-usw-48".to_string(),
            target_if_index: Some(6),
        });
    }

    // ========================================================================
    // HQ: hq-annex-uplink — known only from the HQ core switch's LLDP table, never
    // scanned directly, so ifIndex/ifType/status are unknown rather than absent-and-zero.
    // ========================================================================
    if let Some(host) = find_host("hq-annex-uplink") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: None,
                if_descr: Some("Uplink".to_string()),
                if_name: None,
                if_alias: None,
                if_type: None,
                speed_bps: None,
                admin_status: None,
                oper_status: None,
                mac_address: None,
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    // ========================================================================
    // HQ: the shop-floor switches — each known by the MAC the HQ switch learned. The unconfirmed
    // one is untitled, so it is found by its source rather than its title.
    // ========================================================================
    let unconfirmed_shop_floor = hosts.iter().copied().find(|h| {
        h.base.source
            == EntitySource::Inferred {
                via: crate::server::shared::types::entities::InferredVia::ForwardingTable,
            }
    });
    for (host, mac) in [
        (unconfirmed_shop_floor, SHOP_FLOOR_SWITCH_MAC),
        (find_host("line-2-switch"), LINE_2_SWITCH_MAC),
    ]
    .into_iter()
    .filter_map(|(host, mac)| Some((host?, mac)))
    {
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: host.base.site_id,
                if_index: None,
                if_descr: Some(mac.to_string()),
                if_name: None,
                if_alias: None,
                if_type: None,
                speed_bps: None,
                admin_status: None,
                oper_status: None,
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(mac.parse().unwrap()),
                    AttributeSource::ForwardingTable,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: AttributeSource::ForwardingTable,
                vlan_membership_source: AttributeSource::ForwardingTable,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    // ========================================================================
    // DC: minio-storage and ceph-node01 — no walk lists their ports. dc-switch-01 ports 5 and 6
    // learned the MAC each one's address carries, so the forwarding-table pass recorded the port
    // that NIC is: the MAC, the address it holds, and the forwarding table as its source.
    // ========================================================================
    for host in ["minio-storage", "ceph-node01"]
        .into_iter()
        .filter_map(&find_host)
    {
        let Some(address) = find_ip_address(host.id) else {
            continue;
        };
        let Some(mac) = address.base.mac_address.as_ref().map(|m| m.value().0) else {
            continue;
        };
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: host.base.site_id,
                if_index: None,
                if_descr: Some(mac.to_string()),
                if_name: None,
                if_alias: None,
                if_type: None,
                speed_bps: None,
                admin_status: None,
                oper_status: None,
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(mac),
                    AttributeSource::ForwardingTable,
                )),
                ip_address_id: Some(address.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: AttributeSource::ForwardingTable,
                vlan_membership_source: AttributeSource::ForwardingTable,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    // ========================================================================
    // DC: dc-fw01 — connected to DC switch port 1
    // ========================================================================
    if let Some(host) = find_host("dc-fw01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("port1".to_string()),
                if_name: None,
                if_alias: Some("LAN".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0x70, 0x4c, 0xa5, 0xdc, 0x01, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-fw01".to_string(),
            source_if_index: 1,
            target_host_name: "dc-switch-01".to_string(),
            target_if_index: Some(1),
        });
    }

    // ========================================================================
    // DC: dc-proxmox-hv01 — connected to DC switch port 2
    // ========================================================================
    if let Some(host) = find_host("dc-proxmox-hv01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eno1".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0xdc, 0x07, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-proxmox-hv01".to_string(),
            source_if_index: 1,
            target_host_name: "dc-switch-01".to_string(),
            target_if_index: Some(2),
        });
    }

    // ========================================================================
    // DC: dc-docker01 — connected to DC switch port 3
    // ========================================================================
    if let Some(host) = find_host("dc-docker01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eth0".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0xdc, 0x11, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-docker01".to_string(),
            source_if_index: 1,
            target_host_name: "dc-switch-01".to_string(),
            target_if_index: Some(3),
        });
    }

    // ========================================================================
    // DC: haproxy-lb01 — connected to DC switch port 4
    // ========================================================================
    if let Some(host) = find_host("haproxy-lb01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("eth0".to_string()),
                if_name: None,
                if_alias: Some("Primary NIC".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0xf8, 0xbc, 0x12, 0xdc, 0x04, 0x10])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "haproxy-lb01".to_string(),
            source_if_index: 1,
            target_host_name: "dc-switch-01".to_string(),
            target_if_index: Some(4),
        });
    }

    // ========================================================================
    // DC Switch — dc-switch-01 (24 ports)
    // ========================================================================
    if let Some(host) = find_host("dc-switch-01") {
        let site = sites.iter().find(|n| n.id == host.base.site_id).unwrap();
        let ip_address = find_ip_address(host.id);

        // Port 1 ↔ dc-fw01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(1),
                if_descr: Some("Port 1/0/1".to_string()),
                if_name: None,
                if_alias: Some("Firewall uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0x00, 0x1c, 0x73, 0xdc, 0x02, 0x01])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: ip_address.map(|i| i.id),
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 1),
                vlan_ids: find_vlans(site.id, &[10, 20, 30, 100]),
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-switch-01".to_string(),
            source_if_index: 1,
            target_host_name: "dc-fw01".to_string(),
            target_if_index: Some(1),
        });

        // Port 2 ↔ dc-proxmox-hv01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(2),
                if_descr: Some("Port 1/0/2".to_string()),
                if_name: None,
                if_alias: Some("Proxmox uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0x00, 0x1c, 0x73, 0xdc, 0x02, 0x02])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-switch-01".to_string(),
            source_if_index: 2,
            target_host_name: "dc-proxmox-hv01".to_string(),
            target_if_index: Some(1),
        });

        // Port 3 ↔ dc-docker01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(3),
                if_descr: Some("Port 1/0/3".to_string()),
                if_name: None,
                if_alias: Some("Docker host uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0x00, 0x1c, 0x73, 0xdc, 0x02, 0x03])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-switch-01".to_string(),
            source_if_index: 3,
            target_host_name: "dc-docker01".to_string(),
            target_if_index: Some(1),
        });

        // Port 4 ↔ haproxy-lb01
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: site.id,
                if_index: Some(4),
                if_descr: Some("Port 1/0/4".to_string()),
                if_name: None,
                if_alias: Some("HAProxy uplink".to_string()),
                if_type: Some(6),
                speed_bps: Some(10_000_000_000),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                mac_address: Some(MacEvidence::new(
                    MacEvidenceValue(MacAddress::new([0x00, 0x1c, 0x73, 0xdc, 0x02, 0x04])),
                    AttributeSource::ArpReply,
                )),
                ip_address_id: None,
                ip_configured: false,
                fdb_macs: None,
                interface_source: SNMP,
                vlan_membership_source: SNMP,
                native_vlan_id: find_vlan(site.id, 20),
                vlan_ids: None,
            },
        });
        neighbor_updates.push(NeighborUpdate {
            source_host_name: "dc-switch-01".to_string(),
            source_if_index: 4,
            target_host_name: "haproxy-lb01".to_string(),
            target_if_index: Some(1),
        });

        // Ports 5-6 — access ports in Servers (VLAN 20) for the storage nodes. Neither node is
        // read over SNMP, so the only evidence tying DC Storage to a VLAN is the MAC each port
        // learned, which the firewall's ARP table places on the storage subnet.
        for (port_num, alias, learned) in [
            (5, "minio-storage", "f8:bc:12:dc:14:01"),
            (6, "ceph-node01", "f8:bc:12:dc:15:01"),
        ] {
            interfaces.push(Interface {
                display_name: None,
                valid_from: now,
                valid_to: None,
                lineage_id: None,
                last_seen_at: now,
                last_discovery_id: None,
                first_discovery_id: None,
                id: Uuid::new_v4(),
                created_at: now,
                updated_at: now,
                base: InterfaceBase {
                    neighbor_candidates: Default::default(),
                    host_id: host.id,
                    site_id: site.id,
                    if_index: Some(port_num),
                    if_descr: Some(format!("Port 1/0/{}", port_num)),
                    if_name: None,
                    if_alias: Some(alias.to_string()),
                    if_type: Some(6),
                    speed_bps: Some(10_000_000_000),
                    admin_status: Some(IfAdminStatus::Up),
                    oper_status: Some(IfOperStatus::Up),
                    mac_address: Some(MacEvidence::new(
                        MacEvidenceValue(MacAddress::new([
                            0x00,
                            0x1c,
                            0x73,
                            0xdc,
                            0x02,
                            port_num as u8,
                        ])),
                        AttributeSource::ArpReply,
                    )),
                    ip_address_id: None,
                    ip_configured: false,
                    fdb_macs: Some(FdbMacs::new(FdbMacsValue(vec![learned.to_string()]), SNMP)),
                    interface_source: SNMP,
                    vlan_membership_source: SNMP,
                    native_vlan_id: find_vlan(site.id, 20),
                    vlan_ids: None,
                },
            });
        }

        // Ports 7-24 — empty/down
        for port_num in 7..=24 {
            interfaces.push(Interface {
                display_name: None,
                valid_from: now,
                valid_to: None,
                lineage_id: None,
                last_seen_at: now,
                last_discovery_id: None,
                first_discovery_id: None,
                id: Uuid::new_v4(),
                created_at: now,
                updated_at: now,
                base: InterfaceBase {
                    neighbor_candidates: Default::default(),
                    host_id: host.id,
                    site_id: site.id,
                    if_index: Some(port_num),
                    if_descr: Some(format!("Port 1/0/{}", port_num)),
                    if_name: None,
                    if_alias: None,
                    if_type: Some(6),
                    speed_bps: Some(1_000_000_000),
                    admin_status: Some(IfAdminStatus::Up),
                    oper_status: Some(IfOperStatus::Down),
                    mac_address: Some(MacEvidence::new(
                        MacEvidenceValue(MacAddress::new([
                            0x00,
                            0x1c,
                            0x73,
                            0xdc,
                            0x02,
                            port_num as u8,
                        ])),
                        AttributeSource::ArpReply,
                    )),
                    ip_address_id: None,
                    ip_configured: false,
                    fdb_macs: None,
                    interface_source: SNMP,
                    vlan_membership_source: SNMP,
                    native_vlan_id: None,
                    vlan_ids: None,
                },
            });
        }
    }

    // ========================================================================
    // HQ: the unmanaged boardroom AP and its Wi-Fi clients. No scan walks any of these: the AP's
    // wired port and the clients' Wi-Fi NICs are what the HQ switch's forwarding table and ARP
    // record of them, and the AP's radio is the interface a person added.
    // ========================================================================
    let boardroom = [
        // (host, interface name, ifType, MAC, how the interface is known)
        (
            "boardroom-ap",
            "eth0",
            crate::server::interfaces::r#impl::base::if_type::ETHERNET_CSMA_CD,
            BOARDROOM_AP_MAC,
            AttributeSource::ForwardingTable,
        ),
        (
            "boardroom-ap",
            "wlan0",
            crate::server::interfaces::r#impl::base::if_type::IEEE80211,
            "50:c7:bf:30:34:02",
            AttributeSource::Manual,
        ),
        (
            "boardroom-appletv",
            "en1",
            crate::server::interfaces::r#impl::base::if_type::IEEE80211,
            BOARDROOM_APPLETV_MAC,
            AttributeSource::ForwardingTable,
        ),
        (
            "hq-laptop-rkim",
            "Wi-Fi",
            crate::server::interfaces::r#impl::base::if_type::IEEE80211,
            BOARDROOM_LAPTOP_MAC,
            AttributeSource::ForwardingTable,
        ),
    ];
    for (host_name, if_name, port_type, mac, source) in boardroom {
        let Some(host) = find_host(host_name) else {
            continue;
        };
        let Ok(mac) = mac.parse::<MacAddress>() else {
            continue;
        };
        // The address belongs to the interface carrying its MAC; the radio holds none.
        let ip_address_id = find_ip_address(host.id)
            .filter(|ip| ip.base.mac_address.as_ref().map(|m| m.value().0) == Some(mac))
            .map(|ip| ip.id);
        interfaces.push(Interface {
            display_name: None,
            valid_from: now,
            valid_to: None,
            lineage_id: None,
            last_seen_at: now,
            last_discovery_id: None,
            first_discovery_id: None,
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base: InterfaceBase {
                neighbor_candidates: Default::default(),
                host_id: host.id,
                site_id: host.base.site_id,
                if_index: None,
                if_descr: None,
                if_name: Some(if_name.to_string()),
                if_alias: None,
                if_type: Some(port_type),
                speed_bps: None,
                admin_status: None,
                oper_status: None,
                mac_address: Some(MacEvidence::new(MacEvidenceValue(mac), source)),
                ip_address_id,
                ip_configured: false,
                fdb_macs: None,
                interface_source: source,
                vlan_membership_source: AttributeSource::Unspecified,
                native_vlan_id: None,
                vlan_ids: None,
            },
        });
    }

    (interfaces, neighbor_updates)
}

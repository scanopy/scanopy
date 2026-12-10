//! Translate UniFi wire shapes ([`super::types`]) into Scanopy entities.
//!
//! Pure and synchronous — no I/O — so every rule here is unit-testable against fixtures.
//!
//! The guiding constraint: **produce exactly the same `InterfaceBase` columns an SNMP poll
//! would.** UniFi is an alternative *source* of LLDP/FDB data, not a parallel topology system,
//! so the server's existing neighbor resolution (`hosts/service/topology.rs`) consumes it
//! unchanged. In particular MACs go through
//! [`LldpChassisId::from_identifier_str`]/[`canonical_mac`], which produce the same canonical
//! lowercase-colon form `from_snmp` does — the raw-string `hosts.chassis_id` fallback compares
//! by string equality, so a UniFi-sourced and an SNMP-sourced chassis ID must be byte-identical.

use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
use crate::server::services::r#impl::patterns::ClientProbe;
use crate::server::shared::attribution::AttributeSource;
use crate::server::subnets::r#impl::inference::placeable_subnet;
use std::collections::HashMap;
use std::net::IpAddr;

use uuid::Uuid;

use crate::daemon::discovery::integration::controller::{ControllerIdentity, MappedClient};
use crate::server::interface_neighbors::r#impl::base::InterfaceNeighborEvidence;
use crate::server::interfaces::r#impl::base::{
    FdbMacs, FdbMacsValue, IfAdminStatus, IfOperStatus, Interface, InterfaceBase,
};
use crate::server::ip_addresses::r#impl::base::{IPAddress, IPAddressBase};
use crate::server::lldp::{LldpChassisId, LldpPortId, canonical_mac};
use crate::server::subnets::r#impl::base::Subnet;

use super::types::{UnifiDevice, UnifiPort, UnifiRadio, UnifiStation};
use crate::server::interfaces::r#impl::base::if_type;

/// IANA ifType 6 — ethernetCsmacd. Every UniFi switch port we model is a physical Ethernet port.
const IF_TYPE_ETHERNET: i32 = 6;

/// The controller reporting a device it manages: everything this mapping records.
const UNIFI: AttributeSource = AttributeSource::Probe(ClientProbe::UnifiController);

/// The controller's client list naming the switch port or AP radio a client is on.
const CLIENT_PORT: AttributeSource = AttributeSource::ClientPort(ClientProbe::UnifiController);

/// Where the controller lists each client, by the adopted device it is on.
///
/// A wired client is on a switch port (`sw_mac`/`sw_port`). A wireless client is on an AP radio
/// (`ap_mac`, and `radio_name` or the band in `radio`). A mesh AP reaches its parent AP over one of
/// the parent's radios the same way, so it is listed like a wireless client of the parent.
#[derive(Debug, Default)]
pub struct ClientPlacements {
    /// Client MACs by (switch chassis MAC, `port_idx`).
    wired: HashMap<(String, i32), Vec<String>>,
    /// Clients by AP chassis MAC.
    wireless: HashMap<String, Vec<RadioClient>>,
}

#[derive(Debug)]
struct RadioClient {
    mac: String,
    /// `radio_table[].name`; absent on controller 5.5 and on a mesh uplink.
    radio_name: Option<String>,
    /// The band, `radio_table[].radio`.
    band: Option<String>,
}

impl ClientPlacements {
    /// Read `stat/sta`, plus the wireless uplinks of mesh APs in `stat/device`.
    ///
    /// A wired client's `sw_mac`/`sw_port` is used; a wireless client's is not. Captured controllers
    /// set it on some wireless clients, and it then names a port further up the path than the AP's
    /// own switch port, so trusting it would draw the client in the wrong place.
    pub fn new(stations: &[UnifiStation], devices: &[UnifiDevice]) -> Self {
        let mut placements = Self::default();
        for station in stations {
            let Some(mac) = station.mac.as_deref().and_then(canonical_mac) else {
                continue;
            };
            match station.is_wired.map(|w| w.as_bool()) {
                Some(true) => {
                    let (Some(switch), Some(port)) = (
                        station.sw_mac.as_deref().and_then(canonical_mac),
                        station.sw_port.map(|p| p.as_i32()),
                    ) else {
                        continue;
                    };
                    placements
                        .wired
                        .entry((switch, port))
                        .or_default()
                        .push(mac);
                }
                Some(false) => {
                    let Some(ap) = station.ap_mac.as_deref().and_then(canonical_mac) else {
                        continue;
                    };
                    placements
                        .wireless
                        .entry(ap)
                        .or_default()
                        .push(RadioClient {
                            mac,
                            radio_name: non_empty(station.radio_name.as_deref()),
                            band: non_empty(station.radio.as_deref()),
                        });
                }
                None => {}
            }
        }
        for device in devices {
            let Some(uplink) = device.uplink.as_ref().filter(|u| u.is_wireless()) else {
                continue;
            };
            let (Some(mac), Some(parent)) = (
                device.mac.as_deref().and_then(canonical_mac),
                uplink.uplink_mac.as_deref().and_then(canonical_mac),
            ) else {
                continue;
            };
            placements
                .wireless
                .entry(parent)
                .or_default()
                .push(RadioClient {
                    mac,
                    radio_name: None,
                    band: non_empty(uplink.radio.as_deref()),
                });
        }
        placements
    }

    /// The clients the controller lists on `port_idx` of the switch with chassis MAC `switch`.
    fn on_port(&self, switch: &str, port_idx: i32) -> &[String] {
        self.wired
            .get(&(switch.to_string(), port_idx))
            .map_or(&[], Vec::as_slice)
    }

    /// The clients the controller lists on `radio` of the AP with chassis MAC `ap`. A client names
    /// its radio by `radio_name`; one without it is placed by band, when the AP has one radio on
    /// that band.
    fn on_radio(&self, ap: &str, radio: &UnifiRadio, radios: &[UnifiRadio]) -> Vec<String> {
        let Some(clients) = self.wireless.get(ap) else {
            return Vec::new();
        };
        let name = non_empty(radio.name.as_deref());
        let band = non_empty(radio.radio.as_deref());
        let band_is_unique = band.is_some()
            && radios
                .iter()
                .filter(|r| non_empty(r.radio.as_deref()) == band)
                .count()
                == 1;
        clients
            .iter()
            .filter(|client| match &client.radio_name {
                Some(client_radio) => Some(client_radio) == name.as_ref(),
                None => band_is_unique && client.band == band,
            })
            .map(|client| client.mac.clone())
            .collect()
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// A UniFi device translated into the entities Scanopy stores.
pub struct MappedDevice {
    /// What the controller knows this device by. The caller turns it into a host, or folds it
    /// into the host being scanned — either way the name reaches the ladder the same way.
    pub identity: ControllerIdentity,
    pub ip_address: IPAddress,
    pub interfaces: Vec<Interface>,
    /// The controller's device-class string (`"usw"`, `"uap"`, …), fed to the service matcher
    /// as `ManagedDevice` evidence.
    pub device_type: Option<String>,
    /// Management IP (`lan_ip` on a gateway that reports one, see `management_ip`), kept
    /// separately because the caller matches it against the scanned IP to decide which device *is*
    /// the controller host.
    pub ip: IpAddr,
    /// A gateway's addresses beyond its management address: its WAN address, from mapping, and its
    /// address on each network it routes, added after mapping from the controller's networks
    /// (`networks::gateway_interfaces`).
    pub gateway_addresses: Vec<IPAddress>,
    /// Whether every port's VLAN membership was read from the controller's port configuration.
    /// Set after mapping (`ports::apply`).
    pub vlan_membership_complete: bool,
}

/// Translate a `stat/device` payload.
///
/// A device whose IP is missing, unparseable, or in no subnet this site holds is skipped,
/// because service matching needs a subnet to evaluate `Pattern::SubnetIsType` and the gateway
/// patterns against, and there is nothing honest to hand it. A kept device's address carries the
/// subnet it was placed on, so the server matches it to the sweep's row for the same IP.
///
/// Stricter than the submission rule ([`IPAddress::discovered`]), which sends a private address no
/// subnet holds for the server to infer: a device is matched here, on the daemon, before any
/// subnet for it exists.
///
/// The rule is [`placeable_subnet`], not first-match: the list carries the `0.0.0.0/0`
/// organizational rows, which contain every IPv4 address, so `find` returned `Internet` for
/// everything and this skip never happened.
///
/// `clients` places the controller's clients on the switch ports and AP radios it lists them on.
pub fn map_devices(
    devices: &[UnifiDevice],
    clients: &ClientPlacements,
    site_id: Uuid,
    subnets: &[Subnet],
) -> Vec<MappedDevice> {
    // Index by chassis MAC once, so a downlink can be resolved to the downstream device's own
    // uplink port. Without it a downlink only ever yields a host-level adjacency.
    let by_mac: HashMap<String, &UnifiDevice> = devices
        .iter()
        .filter_map(|d| Some((canonical_mac(d.mac.as_deref()?)?, d)))
        .collect();

    devices
        .iter()
        .filter_map(|device| map_device(device, clients, site_id, subnets, &by_mac))
        .collect()
}

/// The address the device is managed on: `lan_ip` when it parses, else `ip`.
///
/// A UniFi OS gateway puts its WAN address in `ip` and its LAN address in `lan_ip` (GH #864), and
/// it is the LAN address a scan reaches and a subnet holds. Every other device omits `lan_ip`.
fn management_ip(device: &UnifiDevice) -> Option<IpAddr> {
    let parse = |raw: Option<&str>| raw.and_then(|r| r.trim().parse::<IpAddr>().ok());
    parse(device.lan_ip.as_deref()).or_else(|| parse(device.ip.as_deref()))
}

fn map_device(
    device: &UnifiDevice,
    clients: &ClientPlacements,
    site_id: Uuid,
    subnets: &[Subnet],
    by_mac: &HashMap<String, &UnifiDevice>,
) -> Option<MappedDevice> {
    let ip = management_ip(device)?;
    let subnet = placeable_subnet(subnets, ip)?;
    let device_mac = device.mac.as_deref().and_then(canonical_mac);

    let identity = ControllerIdentity {
        probe: ClientProbe::UnifiController,
        name: device.name.clone(),
        // Adopted infrastructure has no separate reported hostname; the controller's name is
        // the only one there is.
        hostname: None,
        // Same canonical form the SNMP daemon writes, so `find_host_by_chassis_id` can reach
        // this device from a neighbor's advertised chassis ID.
        chassis_id: device_mac.clone(),
        manufacturer: Some("Ubiquiti".to_string()),
        model: device.model.clone(),
        serial_number: device.serial.clone(),
        firmware_revision: device.version.clone(),
    };

    let ip_address = IPAddress::new(IPAddressBase {
        site_id,
        host_id: Uuid::nil(), // server assigns
        subnet_id: subnet.id,
        ip_address: ip,
        // The controller reporting a device it manages, not the device answering us.
        mac_address: device_mac
            .as_deref()
            .and_then(|m| m.parse().ok())
            .map(|m| MacEvidence::new(MacEvidenceValue(m), UNIFI)),
        name: None,
        position: 0,
        ip_address_source: UNIFI,
    });

    // A gateway's WAN address, when `ip` holds one beside the LAN address. Kept as an SNMP walk of
    // the router would keep it, through the submission rule every integration uses: on a subnet
    // the site holds, or one the server infers for a private upstream network (a gateway behind an
    // ISP modem), and not at all when it is public.
    let wan_address = device
        .ip
        .as_deref()
        .and_then(|raw| raw.trim().parse::<IpAddr>().ok())
        .filter(|wan| *wan != ip)
        .and_then(|wan| IPAddress::discovered(site_id, subnets, wan, UNIFI, None, None, 0));

    let interfaces = map_interfaces(
        device,
        site_id,
        device_mac.as_deref(),
        ip_address.id,
        by_mac,
        clients,
    );

    Some(MappedDevice {
        identity,
        ip_address,
        interfaces,
        device_type: device.device_type.clone().filter(|t| !t.trim().is_empty()),
        ip,
        gateway_addresses: wan_address.into_iter().collect(),
        vlan_membership_complete: false,
    })
}

/// Build the device's interfaces, then decorate them with neighbor data and the clients the
/// controller lists on them.
fn map_interfaces(
    device: &UnifiDevice,
    site_id: Uuid,
    device_mac: Option<&str>,
    management_address_id: Uuid,
    by_mac: &HashMap<String, &UnifiDevice>,
    clients: &ClientPlacements,
) -> Vec<Interface> {
    let mut interfaces: Vec<Interface> = device
        .port_table
        .iter()
        .map(|port| port_to_interface(port, site_id, device_mac))
        .collect();
    if let Some(device_mac) = device_mac {
        apply_wired_clients(&mut interfaces, device, device_mac, clients);
    }

    // A portless device (typically an AP) still has one real interface — its uplink. Model it
    // so the *switch* side of the link can resolve to a specific interface rather than
    // degrading to a host-only neighbor.
    if interfaces.is_empty()
        && let Some(uplink) = &device.uplink
    {
        interfaces.push(if uplink.is_wireless() {
            // A mesh AP's uplink is its association to the parent AP's radio, which lists this AP's
            // MAC (`ClientPlacements::new`). Bound to the management address, which carries that
            // MAC, so the server ends the link on this interface rather than the AP's box.
            Interface::new(InterfaceBase {
                host_id: Uuid::nil(),
                site_id,
                if_descr: Some("Wi-Fi uplink".to_string()),
                if_name: Some("uplink".to_string()),
                if_type: Some(if_type::IEEE80211),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                ip_address_id: Some(management_address_id),
                interface_source: UNIFI,
                ..Default::default()
            })
        } else {
            let if_index = uplink.port_idx.map(|p| p.as_i32()).unwrap_or(1);
            let name = uplink
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| "uplink".to_string());
            Interface::new(InterfaceBase {
                host_id: Uuid::nil(),
                site_id,
                if_index: Some(if_index),
                if_descr: Some(name.clone()),
                if_name: Some(name),
                if_type: Some(IF_TYPE_ETHERNET),
                admin_status: Some(IfAdminStatus::Up),
                oper_status: Some(IfOperStatus::Up),
                // Unlike a switch's repeated port MACs this is the device's own distinct
                // interface address, so it is safe (and useful) to record.
                mac_address: uplink
                    .mac
                    .as_deref()
                    .and_then(canonical_mac)
                    .and_then(|m| m.parse().ok())
                    .map(|m| MacEvidence::new(MacEvidenceValue(m), UNIFI)),
                interface_source: UNIFI,
                ..Default::default()
            })
        });
    }

    interfaces.extend(
        device
            .radio_table
            .iter()
            .filter_map(|radio| radio_to_interface(radio, device, site_id, device_mac, clients)),
    );

    apply_downlinks(&mut interfaces, device, by_mac);
    apply_uplink(&mut interfaces, device, by_mac);
    // Last, so it wins: the LLDP table is the highest-fidelity source and the only one that
    // covers non-UniFi neighbors.
    apply_lldp_table(&mut interfaces, device);
    interfaces
}

fn port_to_interface(port: &UnifiPort, site_id: Uuid, device_mac: Option<&str>) -> Interface {
    let if_index = port.port_idx.map(|p| p.as_i32()).unwrap_or(0);
    let label = non_empty(port.name.as_deref());
    // `if_descr` is validated non-empty, so an unnamed port needs a synthesized label.
    let name = label.clone().unwrap_or_else(|| format!("Port {if_index}"));
    // A gateway names its port the way its own SNMP agent does (`eth0`), which ties this row to
    // the SNMP walk's row by name. `port_idx` is the controller's numbering, and on a USG it is
    // not the ifIndex (GH #890). The controller's label moves to `if_alias`, the admin-set name,
    // so a person still sees `lan` or `wan2`.
    let if_name = non_empty(port.ifname.as_deref()).unwrap_or_else(|| name.clone());

    let port_mac = port.mac.as_deref().and_then(canonical_mac);
    // UniFi commonly repeats the chassis MAC on every port. Storing it would make the third
    // tier of `InterfaceService::match_existing_interface` (MAC) collapse the entire port
    // table onto a single row — issue #614. Only a genuinely distinct per-port address (as
    // gateways report for WAN/LAN) is recorded.
    let mac_address = port_mac
        .filter(|m| device_mac != Some(m.as_str()))
        .and_then(|m| m.parse().ok())
        .map(|m| MacEvidence::new(MacEvidenceValue(m), UNIFI));

    let fdb_macs: Vec<String> = port
        .mac_table
        .iter()
        .filter_map(|e| e.mac.as_deref().and_then(canonical_mac))
        .filter(|m| device_mac != Some(m.as_str()))
        .collect();

    Interface::new(InterfaceBase {
        host_id: Uuid::nil(),
        site_id,
        if_index: Some(if_index),
        if_descr: Some(name),
        if_name: Some(if_name),
        if_alias: label,
        if_type: Some(IF_TYPE_ETHERNET),
        speed_bps: port
            .speed
            .map(|s| s.as_i64() * 1_000_000)
            .filter(|s| *s > 0),
        admin_status: Some(match port.enable.map(|e| e.as_bool()) {
            Some(false) => IfAdminStatus::Down,
            _ => IfAdminStatus::Up,
        }),
        oper_status: Some(match port.up.map(|u| u.as_bool()) {
            Some(true) => IfOperStatus::Up,
            _ => IfOperStatus::Down,
        }),
        mac_address,
        // `None` rather than an empty vec: the server's unresolved-FDB filter keys on the
        // column being non-NULL.
        fdb_macs: (!fdb_macs.is_empty()).then(|| FdbMacs::new(FdbMacsValue(fdb_macs), UNIFI)),
        interface_source: UNIFI,
        ..Default::default()
    })
}

/// Add the clients the controller lists on each switch port to the port's forwarding table, under
/// [`CLIENT_PORT`]. A port with a `mac_table` keeps it, joined with the listed clients, and the
/// whole table takes the client list's source.
///
/// Controllers from 6.5 on leave `mac_table` empty, so on current hardware this is the only record
/// of which client is on which port (GH #860).
fn apply_wired_clients(
    interfaces: &mut [Interface],
    device: &UnifiDevice,
    device_mac: &str,
    clients: &ClientPlacements,
) {
    for port_idx in device.port_table.iter().filter_map(|p| p.port_idx) {
        let port_idx = port_idx.as_i32();
        let listed = clients.on_port(device_mac, port_idx);
        if listed.is_empty() {
            continue;
        }
        let Some(interface) = interfaces
            .iter_mut()
            .find(|i| i.base.if_index == Some(port_idx))
        else {
            continue;
        };
        add_client_macs(interface, device_mac, listed);
    }
}

/// One of an AP's Wi-Fi radios, holding the clients the controller lists on it.
///
/// No `if_index`: the controller reports none, and the server matches an interface by name first.
fn radio_to_interface(
    radio: &UnifiRadio,
    device: &UnifiDevice,
    site_id: Uuid,
    device_mac: Option<&str>,
    clients: &ClientPlacements,
) -> Option<Interface> {
    let name = non_empty(radio.name.as_deref())?;
    let descr = match radio.radio.as_deref().map(str::trim) {
        Some("ng") => format!("{name} (2.4 GHz)"),
        Some("na") => format!("{name} (5 GHz)"),
        Some("6e") => format!("{name} (6 GHz)"),
        _ => name.clone(),
    };
    let mut interface = Interface::new(InterfaceBase {
        host_id: Uuid::nil(),
        site_id,
        if_descr: Some(descr),
        if_name: Some(name),
        if_type: Some(if_type::IEEE80211),
        admin_status: Some(IfAdminStatus::Up),
        interface_source: UNIFI,
        ..Default::default()
    });
    if let Some(device_mac) = device_mac {
        let listed = clients.on_radio(device_mac, radio, &device.radio_table);
        add_client_macs(&mut interface, device_mac, &listed);
    }
    Some(interface)
}

/// Join `listed` into the interface's forwarding table, under [`CLIENT_PORT`]. The device's own
/// MAC is never a client of itself.
fn add_client_macs(interface: &mut Interface, device_mac: &str, listed: &[String]) {
    let listed: Vec<&String> = listed.iter().filter(|mac| *mac != device_mac).collect();
    if listed.is_empty() {
        return;
    }
    let mut fdb = interface
        .base
        .fdb_macs()
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    for mac in listed {
        if !fdb.contains(mac) {
            fdb.push(mac.clone());
        }
    }
    interface.base.fdb_macs = Some(FdbMacs::new(FdbMacsValue(fdb), CLIENT_PORT));
}

/// Record the parent device on the port that faces it.
fn apply_uplink(
    interfaces: &mut [Interface],
    device: &UnifiDevice,
    by_mac: &HashMap<String, &UnifiDevice>,
) {
    let Some(uplink) = &device.uplink else { return };
    let Some(parent_mac) = uplink.uplink_mac.as_deref().and_then(canonical_mac) else {
        return;
    };
    let Some(port_idx) = uplink.port_idx.map(|p| p.as_i32()) else {
        return;
    };
    let Some(interface) = interfaces
        .iter_mut()
        .find(|i| i.base.if_index == Some(port_idx))
    else {
        return;
    };

    // One candidate, replacing whatever this port already held: this function (like
    // `apply_downlinks`/`apply_lldp_table`) is authoritative for the port it names, mirroring the
    // scalar-overwrite semantics `InterfaceBase.lldp_*` had before GH #701 moved evidence into
    // `neighbor_candidates` — see `apply_lldp_table`'s doc comment ("overwriting any
    // uplink/downlink synthesis").
    // The parent's port by the device's own name for it, where the controller sends one: a
    // gateway's ports are stored under the name its SNMP agent reports, and their ifIndex is not
    // the controller's `port_idx` (GH #890).
    let parent_port_name = uplink.uplink_remote_port.and_then(|remote| {
        by_mac
            .get(&parent_mac)?
            .port_table
            .iter()
            .find(|p| p.port_idx == Some(remote))
            .and_then(|p| non_empty(p.ifname.as_deref()))
    });

    interface.base.neighbor_candidates = vec![InterfaceNeighborEvidence {
        lldp_chassis_id: Some(LldpChassisId::MacAddress(parent_mac)),
        // Otherwise `LocallyAssigned` rather than `InterfaceName`: the resolver tries a name
        // lookup *and then* parses the value as an ifIndex, and we set the parent's `if_index`
        // from its own `port_idx`, so the index tier hits. `InterfaceName` would only try the
        // name and dead-end on a bare number.
        lldp_port_id: parent_port_name.map(LldpPortId::InterfaceName).or_else(|| {
            uplink
                .uplink_remote_port
                .map(|p| LldpPortId::LocallyAssigned(p.as_i32().to_string()))
        }),
        lldp_sys_name: uplink
            .uplink_device_name
            .clone()
            .filter(|n| !n.trim().is_empty()),
        evidence_source: UNIFI,
        ..Default::default()
    }];
}

/// Record each adopted child on the port it hangs off.
fn apply_downlinks(
    interfaces: &mut [Interface],
    device: &UnifiDevice,
    by_mac: &HashMap<String, &UnifiDevice>,
) {
    for downlink in &device.downlink_table {
        let Some(child_mac) = downlink.mac.as_deref().and_then(canonical_mac) else {
            continue;
        };
        let Some(port_idx) = downlink.port_idx.map(|p| p.as_i32()) else {
            continue;
        };
        let Some(interface) = interfaces
            .iter_mut()
            .find(|i| i.base.if_index == Some(port_idx))
        else {
            continue;
        };

        interface.base.neighbor_candidates = vec![InterfaceNeighborEvidence {
            lldp_chassis_id: Some(LldpChassisId::MacAddress(child_mac.clone())),
            // The downlink entry names the child but not which of *its* ports faces us. The
            // child is usually in the same payload and its `uplink.port_idx` is exactly that
            // port, so cross-reference it — otherwise this resolves only to a host, not a
            // `PhysicalLink`.
            lldp_port_id: by_mac
                .get(&child_mac)
                .and_then(|child| child.uplink.as_ref())
                .and_then(|u| u.port_idx)
                .map(|p| LldpPortId::LocallyAssigned(p.as_i32().to_string())),
            lldp_sys_name: by_mac
                .get(&child_mac)
                .and_then(|child| child.name.clone())
                .filter(|n| !n.trim().is_empty()),
            evidence_source: UNIFI,
            ..Default::default()
        }];
    }
}

/// Apply the controller-reported LLDP table, overwriting any uplink/downlink synthesis.
fn apply_lldp_table(interfaces: &mut [Interface], device: &UnifiDevice) {
    for entry in &device.lldp_table {
        let Some(chassis_raw) = entry.chassis_id.as_deref().map(str::trim) else {
            continue;
        };
        if chassis_raw.is_empty() {
            continue;
        }
        let Some(local_idx) = entry.local_port_idx.map(|p| p.as_i32()) else {
            continue;
        };
        let Some(interface) = interfaces
            .iter_mut()
            .find(|i| i.base.if_index == Some(local_idx))
        else {
            continue;
        };

        let chassis = LldpChassisId::from_identifier_str(chassis_raw);
        // When the chassis ID is a name rather than a MAC, it is also the best `sysName` we
        // have — and `sys_name` is the resolver's last-resort matching strategy.
        let sys_name =
            matches!(chassis, LldpChassisId::LocallyAssigned(_)).then(|| chassis_raw.to_string());
        interface.base.neighbor_candidates = vec![InterfaceNeighborEvidence {
            lldp_chassis_id: Some(chassis),
            lldp_port_id: entry
                .port_id
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(LldpPortId::from_identifier_str),
            lldp_sys_name: sys_name,
            evidence_source: UNIFI,
            ..Default::default()
        }];
    }
}

/// Translate a `stat/sta` payload into client hosts.
///
/// `device_ips` are the management addresses of the adopted devices from the same sync. A UDM or
/// switch also appears in the client list, and letting it through would have the client record's
/// DHCP hostname compete with the adopted device's administrator-assigned name at the same rung.
pub fn map_clients(
    stations: &[UnifiStation],
    site_id: Uuid,
    device_ips: &[IpAddr],
    subnets: &[Subnet],
) -> Vec<MappedClient> {
    stations
        .iter()
        .filter_map(|station| {
            let identity = ControllerIdentity {
                probe: ClientProbe::UnifiController,
                name: station.name.clone(),
                hostname: station.hostname.clone(),
                chassis_id: None,
                manufacturer: station.oui.clone(),
                model: None,
                serial_number: None,
                firmware_revision: None,
            };
            MappedClient::new(
                identity,
                station.ip.as_deref(),
                station.mac.as_deref(),
                site_id,
                subnets,
            )
        })
        .filter(|client| !device_ips.contains(&client.ip))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::integration::unifi::types::{self, UnifiEnvelope};
    use crate::server::credentials::r#impl::types::CredentialIntegration;
    use crate::server::discovery::r#impl::collection::undeclared_in_submitted_host;
    use crate::server::ip_addresses::r#impl::base::mac_of;
    use crate::server::shared::types::entities::EntitySource;
    use crate::server::subnets::r#impl::base::SubnetBase;
    use crate::server::subnets::r#impl::base::{SubnetCidr, SubnetCidrValue};
    use crate::server::subnets::r#impl::base::{SubnetName, SubnetTypeAttributed};
    use crate::server::subnets::r#impl::types::SubnetType;

    // ------------------------------------------------------------------------------------
    // FIXTURE PROVENANCE
    //
    // These payloads are **hand-authored from the unpoller/unifi Go struct definitions and
    // Ubiquiti's documented endpoints — they were NOT captured from a real controller.**
    // Ubiquiti does not publish the `stat/device` sub-table shapes, so the field names and
    // nesting here are our best reading of the de-facto reference, not observed ground truth.
    //
    // They are therefore adequate to pin our *mapping rules* and worthless as evidence that
    // we parse real hardware correctly. When a real `stat/device` capture arrives, drop it in
    // beside these and re-run: shape errors will surface as fields mapping to None.
    // ------------------------------------------------------------------------------------

    const USW_UPLINK: &str = include_str!("../../../../tests/unifi/stat_device_usw_uplink.json");
    const TOPOLOGY: &str = include_str!("../../../../tests/unifi/stat_device_topology.json");
    const FLEX_SCALARS: &str =
        include_str!("../../../../tests/unifi/stat_device_flex_scalars.json");
    const DEGENERATE: &str = include_str!("../../../../tests/unifi/stat_device_degenerate.json");

    fn parse(json: &str) -> Vec<UnifiDevice> {
        let envelope: UnifiEnvelope<UnifiDevice> =
            serde_json::from_str(json).expect("fixture should parse");
        assert!(envelope.meta.is_ok());
        envelope.data
    }

    /// The 192.168.20.0/24 the fixtures live on. `10.99.99.99` is deliberately outside it.
    fn test_subnets(site_id: Uuid) -> Vec<Subnet> {
        vec![Subnet {
            base: SubnetBase {
                name: SubnetName::unattributed("Test".to_string()),
                site_id,
                cidr: SubnetCidr::new(
                    SubnetCidrValue("192.168.20.0/24".parse().expect("valid CIDR")),
                    AttributeSource::DaemonSelfReport,
                ),
                subnet_type: SubnetTypeAttributed::unattributed(SubnetType::Lan),
                source: EntitySource::System,
                ..Default::default()
            },
            id: Uuid::new_v4(),
            ..Default::default()
        }]
    }

    /// Every site is seeded with an `Internet` and a `Remote Network` subnet, both `0.0.0.0/0`,
    /// and the daemon's list is the site's whole address space — so both are in it. No test
    /// here included them, which is why first-match placement survived: `find` matched `Internet`
    /// for every IPv4 address, so a device was never actually skipped and every one of them was
    /// filed under the internet.
    fn subnets_with_catch_alls(site_id: Uuid) -> Vec<Subnet> {
        let catch_all = |name: &str| Subnet {
            base: SubnetBase {
                name: SubnetName::unattributed(name.to_string()),
                site_id,
                cidr: SubnetCidr::new(
                    SubnetCidrValue("0.0.0.0/0".parse().expect("valid CIDR")),
                    AttributeSource::DaemonSelfReport,
                ),
                subnet_type: SubnetTypeAttributed::unattributed(SubnetType::Internet),
                source: EntitySource::System,
                ..Default::default()
            },
            id: Uuid::new_v4(),
            ..Default::default()
        };

        // Seeded first, so they lead the `created_at ASC` order the daemon receives.
        let mut subnets = vec![catch_all("Internet"), catch_all("Remote Network")];
        subnets.extend(test_subnets(site_id));
        subnets
    }

    /// A device on a real subnet is placed there even with the catch-alls ahead of it in the list.
    #[test]
    fn a_device_is_placed_on_its_real_subnet_not_a_catch_all() {
        let site_id = Uuid::new_v4();
        let devices = parse(USW_UPLINK);
        let subnets = subnets_with_catch_alls(site_id);
        let real = subnets
            .iter()
            .find(|s| s.base.cidr.to_string() == "192.168.20.0/24")
            .expect("the real subnet")
            .id;

        let mapped = map_devices(&devices, &ClientPlacements::default(), site_id, &subnets);

        assert!(
            !mapped.is_empty(),
            "the fixture must map at least one device"
        );
        for device in &mapped {
            assert_eq!(
                device.ip_address.base.subnet_id, real,
                "{} was filed under a catch-all",
                device.ip
            );
        }
    }

    /// And a device in a range this site does not hold is skipped rather than filed under one —
    /// service matching has no subnet to evaluate its subnet patterns against for it.
    #[test]
    fn a_device_in_no_held_range_is_skipped_rather_than_filed_under_a_catch_all() {
        let site_id = Uuid::new_v4();
        let devices = parse(USW_UPLINK);

        // Only the catch-alls: nothing here holds the fixture's addresses.
        let only_catch_alls: Vec<Subnet> = subnets_with_catch_alls(site_id)
            .into_iter()
            .filter(|s| s.base.cidr.to_string() == "0.0.0.0/0")
            .collect();

        assert!(
            map_devices(
                &devices,
                &ClientPlacements::default(),
                site_id,
                &only_catch_alls
            )
            .is_empty()
        );
    }

    /// A client inside a held subnet carries that subnet's id, so the server matches it to the
    /// sweep's row for the same IP. A client no real subnet holds keeps a nil id for the server to
    /// infer a range for, and is never filed under a catch-all.
    #[test]
    fn a_client_carries_the_subnet_that_holds_it_and_nil_where_none_does() {
        let site_id = Uuid::new_v4();
        let subnets = subnets_with_catch_alls(site_id);
        let real = subnets
            .iter()
            .find(|s| s.base.cidr.to_string() == "192.168.20.0/24")
            .expect("the real subnet")
            .id;
        let station = |ip: &str| UnifiStation {
            ip: Some(ip.to_string()),
            hostname: Some(format!("client-{ip}")),
            ..Default::default()
        };

        let clients = map_clients(
            &[station("192.168.20.77"), station("10.99.99.99")],
            site_id,
            &[],
            &subnets,
        );
        let subnet_of = |ip: &str| {
            clients
                .iter()
                .find(|c| c.ip.to_string() == ip)
                .unwrap_or_else(|| panic!("{ip} should be reported"))
                .ip_address
                .base
                .subnet_id
        };

        assert_eq!(subnet_of("192.168.20.77"), real);
        assert_eq!(subnet_of("10.99.99.99"), Uuid::nil());
        // What the docs list as UniFi's collection covers the client hosts it submits.
        for client in &clients {
            assert_eq!(
                undeclared_in_submitted_host(
                    CredentialIntegration::UnifiController,
                    &client.identity.clone().into_host(site_id),
                    std::slice::from_ref(&client.ip_address),
                    &[],
                    &[],
                    &[]
                ),
                None
            );
        }
    }

    fn map(json: &str) -> Vec<MappedDevice> {
        let site_id = Uuid::new_v4();
        map_devices(
            &parse(json),
            &ClientPlacements::default(),
            site_id,
            &test_subnets(site_id),
        )
    }

    fn interface(device: &MappedDevice, if_index: i32) -> &Interface {
        device
            .interfaces
            .iter()
            .find(|i| i.base.if_index == Some(if_index))
            .unwrap_or_else(|| panic!("expected an interface at index {if_index}"))
    }

    /// The single candidate `apply_uplink`/`apply_downlinks`/`apply_lldp_table` write for a port
    /// — each is authoritative for the port it names (see their doc comments), so a mapped
    /// UniFi port never carries more than one.
    fn candidate(port: &Interface) -> Option<&InterfaceNeighborEvidence> {
        port.base.neighbor_candidates.first()
    }

    fn find<'a>(devices: &'a [MappedDevice], name: &str) -> &'a MappedDevice {
        devices
            .iter()
            .find(|d| d.identity.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("expected a device named {name}"))
    }

    /// UniFi firmware quotes numbers and booleans inconsistently across versions and device
    /// classes. If a single quoted scalar aborted the parse, the whole topology would be lost.
    #[test]
    fn tolerates_stringified_scalars_and_unknown_keys() {
        let devices = map(FLEX_SCALARS);
        let switch = find(&devices, "Core Switch");
        let port = interface(switch, 5);
        assert_eq!(port.base.speed_bps, Some(1_000_000_000));
        assert_eq!(port.base.oper_status, Some(IfOperStatus::Up));
        assert_eq!(port.base.admin_status, Some(IfAdminStatus::Up));
        // "port_idx": "24" on the uplink still lands the neighbor on port 24.
        assert!(candidate(interface(switch, 24)).is_some());
    }

    /// `if_descr` is validated non-empty, so an unnamed port must still get a label or the
    /// server rejects the whole interface.
    #[test]
    fn unnamed_ports_get_a_synthesized_description() {
        let devices = map(DEGENERATE);
        let device = devices
            .iter()
            .find(|d| d.ip.to_string() == "192.168.20.50")
            .expect("degenerate switch should be mapped");
        assert_eq!(
            interface(device, 3).base.if_descr.as_deref(),
            Some("Port 3")
        );
        assert!(
            interface(device, 8)
                .base
                .if_descr
                .as_ref()
                .is_some_and(|d| !d.is_empty())
        );
    }

    /// UniFi repeats the chassis MAC on every port. Recording it would make the MAC tier of
    /// `match_existing_interface` collapse the whole port table onto one row (issue #614).
    #[test]
    fn chassis_mac_repeated_on_ports_is_not_recorded_but_distinct_macs_are() {
        let devices = map(DEGENERATE);
        let device = devices
            .iter()
            .find(|d| d.ip.to_string() == "192.168.20.50")
            .expect("degenerate switch should be mapped");
        assert_eq!(
            interface(device, 3).base.mac_address,
            None,
            "a port MAC equal to the chassis MAC must not be stored"
        );
        assert!(
            interface(device, 8).base.mac_address.is_some(),
            "a genuinely distinct per-port MAC should be kept"
        );
    }

    /// The single most important assertion here. `resolve_host_id` falls back to raw string
    /// equality against `hosts.chassis_id`, so a UniFi-sourced chassis ID must be byte-identical
    /// to the one an SNMP poll of the same device would produce.
    #[test]
    fn macs_canonicalize_to_the_snmp_form() {
        let devices = map(USW_UPLINK);
        let switch = find(&devices, "Core Switch");
        assert_eq!(
            candidate(interface(switch, 24)).and_then(|c| c.lldp_chassis_id.clone()),
            Some(LldpChassisId::MacAddress("00:1a:2b:3c:4d:5e".to_string())),
            "the fixture's mixed-case unpadded '0:1A:2b:3C:4d:5E' must canonicalize"
        );
        assert_eq!(
            switch.identity.chassis_id.as_deref(),
            Some("78:8a:20:11:22:33")
        );
    }

    #[test]
    fn uplink_lands_on_its_own_port_and_resolves_by_index() {
        let devices = map(USW_UPLINK);
        let switch = find(&devices, "Core Switch");
        let uplink_port = interface(switch, 24);
        assert_eq!(
            candidate(uplink_port).and_then(|c| c.lldp_port_id.clone()),
            Some(LldpPortId::LocallyAssigned("4".to_string())),
            "LocallyAssigned resolves by name then ifIndex; InterfaceName would dead-end"
        );
        assert_eq!(
            candidate(uplink_port).and_then(|c| c.lldp_sys_name.clone()),
            Some("Border Gateway".to_string())
        );
        // No other port picked up the parent.
        assert_eq!(
            switch
                .interfaces
                .iter()
                .filter(|i| candidate(i).is_some_and(|c| c.lldp_chassis_id.is_some()))
                .count(),
            2, // port 24 (uplink) and port 12 (lldp_table neighbor)
        );
    }

    /// A downlink names the child but not which of the child's ports faces us. Cross-referencing
    /// the child's own uplink is what upgrades the link from a host adjacency to a PhysicalLink.
    #[test]
    fn downlink_resolves_the_far_port_via_the_childs_uplink() {
        let devices = map(TOPOLOGY);
        let gateway = find(&devices, "Border Gateway");
        let port = interface(gateway, 4);
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_chassis_id.clone()),
            Some(LldpChassisId::MacAddress("78:8a:20:11:22:33".to_string()))
        );
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_port_id.clone()),
            Some(LldpPortId::LocallyAssigned("24".to_string())),
            "the switch's own uplink.port_idx is the far end of this link"
        );
    }

    /// Degrades to a host-level neighbor rather than inventing a port when the peer is absent.
    #[test]
    fn downlink_without_the_peer_in_the_payload_has_no_far_port() {
        let site_id = Uuid::new_v4();
        let mut devices = parse(TOPOLOGY);
        devices.retain(|d| d.name.as_deref() != Some("Core Switch"));
        let mapped = map_devices(
            &devices,
            &ClientPlacements::default(),
            site_id,
            &test_subnets(site_id),
        );

        let gateway = find(&mapped, "Border Gateway");
        let port = interface(gateway, 4);
        assert!(
            candidate(port).is_some_and(|c| c.lldp_chassis_id.is_some()),
            "we still know which device is down there"
        );
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_port_id.clone()),
            None,
            "but not which of its ports, so claim nothing"
        );
    }

    /// The LLDP table is the only source covering non-UniFi neighbors — the customer's actual
    /// case — so it must win over uplink/downlink synthesis on the same port.
    #[test]
    fn lldp_table_covers_non_unifi_neighbors_and_names_unrecognized_chassis_ids() {
        let devices = map(DEGENERATE);
        let device = devices
            .iter()
            .find(|d| d.ip.to_string() == "192.168.20.50")
            .expect("degenerate switch should be mapped");
        let port = interface(device, 8);
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_chassis_id.clone()),
            Some(LldpChassisId::LocallyAssigned(
                "legacy-switch.lan".to_string()
            )),
            "a hostname-shaped chassis ID must not be coerced into a MAC"
        );
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_sys_name.clone()),
            Some("legacy-switch.lan".to_string()),
            "it is also the best sysName we have, which is the resolver's last resort"
        );
        assert_eq!(
            candidate(port).and_then(|c| c.lldp_port_id.clone()),
            Some(LldpPortId::LocallyAssigned("1/1/8".to_string()))
        );
    }

    /// The server's unresolved-FDB filter keys on the column being non-NULL, so an empty
    /// table must be `None` rather than `Some(vec![])`.
    #[test]
    fn fdb_omits_the_devices_own_mac_and_stays_none_when_empty() {
        let devices = map(USW_UPLINK);
        let switch = find(&devices, "Core Switch");
        assert_eq!(
            interface(switch, 1).base.fdb_macs(),
            Some(["aa:bb:cc:00:00:01".to_string()].as_slice())
        );
        assert_eq!(
            interface(switch, 2).base.fdb_macs().map(<[String]>::len),
            Some(2)
        );
        assert_eq!(interface(switch, 3).base.fdb_macs, None);

        let degenerate = map(DEGENERATE);
        let device = degenerate
            .iter()
            .find(|d| d.ip.to_string() == "192.168.20.50")
            .expect("degenerate switch should be mapped");
        assert_eq!(
            interface(device, 8).base.fdb_macs,
            None,
            "a table containing only the device's own MAC contributes nothing"
        );
    }

    /// A device with no IP, or an IP outside every known subnet, cannot be deduplicated by the
    /// server (host identity is IP-based) and would mint a duplicate host on every scan.
    #[test]
    fn devices_without_a_placeable_ip_are_skipped() {
        let devices = map(DEGENERATE);
        assert_eq!(
            devices.len(),
            1,
            "only the 192.168.20.50 device is placeable"
        );
        assert!(devices.iter().all(|d| d.ip.to_string() == "192.168.20.50"));
    }

    /// An AP has no port table, but it does have one real interface. Modelling it lets the
    /// switch side resolve to a specific interface instead of a host-only partial.
    #[test]
    fn portless_devices_get_one_interface_from_their_uplink() {
        let devices = map(TOPOLOGY);
        let ap = find(&devices, "Office AP");
        assert_eq!(ap.interfaces.len(), 1);
        let uplink = &ap.interfaces[0];
        assert_eq!(uplink.base.if_index, Some(1));
        assert_eq!(
            mac_of(&uplink.base.mac_address).map(|m| m.to_string().to_lowercase()),
            Some("f0:9f:c2:aa:00:12".to_string()),
            "an AP's eth0 MAC is genuinely distinct, unlike a switch's repeated port MACs"
        );
        assert_eq!(
            candidate(uplink).and_then(|c| c.lldp_chassis_id.clone()),
            Some(LldpChassisId::MacAddress("78:8a:20:11:22:33".to_string()))
        );
    }

    /// End-to-end shape check over a three-device payload.
    #[test]
    fn maps_a_full_topology_payload() {
        let devices = map(TOPOLOGY);
        assert_eq!(devices.len(), 3);
        assert_eq!(
            find(&devices, "Border Gateway").device_type.as_deref(),
            Some("udm")
        );
        assert_eq!(
            find(&devices, "Core Switch").device_type.as_deref(),
            Some("usw")
        );
        assert_eq!(
            find(&devices, "Office AP").device_type.as_deref(),
            Some("uap")
        );
        for device in &devices {
            assert_eq!(device.identity.manufacturer.as_deref(), Some("Ubiquiti"));
            assert!(device.identity.chassis_id.is_some());
            assert_eq!(
                undeclared_in_submitted_host(
                    CredentialIntegration::UnifiController,
                    &device.identity.clone().into_host(Uuid::new_v4()),
                    std::slice::from_ref(&device.ip_address),
                    &[],
                    &[],
                    &device.interfaces
                ),
                None,
                "{:?}",
                device.identity.name
            );
        }
    }

    // ------------------------------------------------------------------------------------
    // CAPTURED FIXTURES
    //
    // Unlike the hand-written payloads above, the `capture_*` files are **derived from real
    // controllers**: Home Assistant UniFi diagnostics dumps attached to public GitHub issues
    // (aiounifi#119, 2022, UDM Pro with UP1 mesh APs; home-assistant/core#175943, 2026, UDM Pro
    // Max with Wi-Fi 7 APs; core#172505, 2026, UDM Pro behind a modem; core#161509, 2026, U6
    // Lite). They are trimmed to the fields mapping reads and anonymized: Home Assistant's MAC
    // placeholders are rewritten to `02:00:<dump>:00:..` so the dumps cannot collide, names and
    // hostnames are replaced, LLDP tables and `mac_table` hostnames are dropped, and public
    // addresses moved into 203.0.113.0/24. Field names, nesting and values are otherwise as the
    // controllers sent them. Rows a test adds by hand are built in the test and say so.
    // ------------------------------------------------------------------------------------

    const MESH_DEVICES: &str =
        include_str!("../../../../tests/unifi/capture_2022_udmpro_mesh_stat_device.json");
    const MESH_STATIONS: &str =
        include_str!("../../../../tests/unifi/capture_2022_udmpro_mesh_stat_sta.json");
    const WIFI7_DEVICES: &str =
        include_str!("../../../../tests/unifi/capture_2026_udmpromax_wifi7_stat_device.json");
    const WIFI7_STATIONS: &str =
        include_str!("../../../../tests/unifi/capture_2026_udmpromax_wifi7_stat_sta.json");
    const PRIVATE_WAN_DEVICES: &str =
        include_str!("../../../../tests/unifi/capture_2026_udmpro_private_wan_stat_device.json");
    const U6_LITE_DEVICES: &str =
        include_str!("../../../../tests/unifi/capture_2026_u6_lite_stat_device.json");
    const U6_LITE_STATIONS: &str =
        include_str!("../../../../tests/unifi/capture_2026_u6_lite_stat_sta.json");

    fn parse_stations(json: &str) -> Vec<UnifiStation> {
        let envelope: UnifiEnvelope<UnifiStation> =
            serde_json::from_str(json).expect("fixture should parse");
        envelope.data
    }

    /// The captures' LAN, 192.168.1.0/24.
    fn capture_subnets(site_id: Uuid) -> Vec<Subnet> {
        let mut subnets = subnets_with_catch_alls(site_id);
        for subnet in &mut subnets {
            if subnet.base.cidr.to_string() == "192.168.20.0/24" {
                subnet.base.cidr = SubnetCidr::new(
                    SubnetCidrValue("192.168.1.0/24".parse().expect("valid CIDR")),
                    AttributeSource::DaemonSelfReport,
                );
            }
        }
        subnets
    }

    fn map_capture(devices: &str, stations: &[UnifiStation]) -> Vec<MappedDevice> {
        let site_id = Uuid::new_v4();
        let devices = parse(devices);
        let placements = ClientPlacements::new(stations, &devices);
        map_devices(&devices, &placements, site_id, &capture_subnets(site_id))
    }

    fn by_chassis<'a>(devices: &'a [MappedDevice], mac: &str) -> &'a MappedDevice {
        devices
            .iter()
            .find(|d| d.identity.chassis_id.as_deref() == Some(mac))
            .unwrap_or_else(|| panic!("expected a device with chassis MAC {mac}"))
    }

    fn named<'a>(device: &'a MappedDevice, if_name: &str) -> &'a Interface {
        device
            .interfaces
            .iter()
            .find(|i| i.base.if_name.as_deref() == Some(if_name))
            .unwrap_or_else(|| panic!("expected an interface named {if_name}"))
    }

    fn lists(interface: &Interface, mac: &str) -> bool {
        interface
            .base
            .fdb_macs()
            .is_some_and(|macs| macs.iter().any(|m| m == mac))
    }

    fn fdb_source(interface: &Interface) -> Option<AttributeSource> {
        interface.base.fdb_macs.as_ref().map(|fdb| fdb.source())
    }

    /// GH #860: a 2026 controller leaves every `mac_table` empty, and the client list is the only
    /// record of which client is on which switch port.
    #[test]
    fn a_wired_client_lands_on_the_switch_port_the_controller_lists_it_on() {
        let devices = map_capture(WIFI7_DEVICES, &parse_stations(WIFI7_STATIONS));
        let switch = by_chassis(&devices, "02:00:0b:00:02:82");
        let port = interface(switch, 13);

        assert!(lists(port, "02:00:0b:00:00:09"));
        assert_eq!(fdb_source(port), Some(CLIENT_PORT));
        // A port no client is listed on keeps no table at all.
        assert!(
            switch
                .interfaces
                .iter()
                .filter(|i| i.base.if_index == Some(1))
                .all(|i| i.base.fdb_macs.is_none())
        );
    }

    /// Several clients on one port (VMs behind a bridge, an unmanaged switch) all stay on it. Hand-
    /// written: the captures list at most one wired client per port.
    #[test]
    fn several_clients_listed_on_one_port_all_land_there() {
        let wired = |mac: &str| UnifiStation {
            mac: Some(mac.to_string()),
            is_wired: Some(types::FlexBool(true)),
            sw_mac: Some("02:00:0b:00:02:82".to_string()),
            sw_port: Some(types::FlexInt(13)),
            ..Default::default()
        };
        let devices = map_capture(
            WIFI7_DEVICES,
            &[wired("52:54:00:00:00:01"), wired("52:54:00:00:00:02")],
        );
        let port = interface(by_chassis(&devices, "02:00:0b:00:02:82"), 13);

        assert!(lists(port, "52:54:00:00:00:01"));
        assert!(lists(port, "52:54:00:00:00:02"));
    }

    /// A wireless client lands on the radio it is associated to, which is a Wi-Fi interface the
    /// server draws its wireless clients from.
    #[test]
    fn a_wireless_client_lands_on_its_aps_radio() {
        let devices = map_capture(WIFI7_DEVICES, &parse_stations(WIFI7_STATIONS));
        let ap = by_chassis(&devices, "02:00:0b:00:02:78");
        let radio = named(ap, "wifi2");

        assert_eq!(radio.base.if_type, Some(if_type::IEEE80211));
        assert_eq!(radio.base.if_descr.as_deref(), Some("wifi2 (6 GHz)"));
        assert!(lists(radio, "02:00:0b:00:00:95"));
        assert!(lists(radio, "02:00:0b:00:01:01"));
        assert_eq!(fdb_source(radio), Some(CLIENT_PORT));
        assert!(!lists(named(ap, "wifi0"), "02:00:0b:00:00:95"));
    }

    /// MediaTek-based APs name their radios `ra0` and `rai0`, and their clients name them the same.
    #[test]
    fn a_mediatek_aps_radio_names_place_its_clients() {
        let devices = map_capture(U6_LITE_DEVICES, &parse_stations(U6_LITE_STATIONS));
        let ap = by_chassis(&devices, "02:00:0d:00:01:04");

        assert!(lists(named(ap, "ra0"), "02:00:0d:00:00:01"));
        assert!(lists(named(ap, "rai0"), "02:00:0d:00:00:03"));
        assert!(!lists(named(ap, "ra0"), "02:00:0d:00:00:03"));
    }

    /// The 2022 controller sets `sw_mac`/`sw_port` on wireless clients too, naming a port further up
    /// the path than the AP's. Those are ignored: the client lands on the radio, and the switch port
    /// keeps the table it learned.
    #[test]
    fn a_wireless_clients_switch_port_is_ignored() {
        let devices = map_capture(MESH_DEVICES, &parse_stations(MESH_STATIONS));
        let ap = by_chassis(&devices, "02:00:0a:00:01:04");
        let switch_port = interface(by_chassis(&devices, "02:00:0a:00:01:09"), 8);

        assert!(lists(named(ap, "wifi0"), "02:00:0a:00:00:06"));
        assert_eq!(fdb_source(switch_port), Some(UNIFI));
    }

    /// Controller 5.5 sends no `radio_name`, so a client is placed by band. Hand-written from the
    /// 5.5 row shape (Art-of-WiFi/UniFi-API-browser#40).
    #[test]
    fn a_client_with_no_radio_name_is_placed_by_band() {
        let client = UnifiStation {
            mac: Some("52:54:00:00:00:09".to_string()),
            is_wired: Some(types::FlexBool(false)),
            ap_mac: Some("02:00:0a:00:01:04".to_string()),
            radio: Some("na".to_string()),
            ..Default::default()
        };
        let devices = map_capture(MESH_DEVICES, &[client]);
        let ap = by_chassis(&devices, "02:00:0a:00:01:04");

        assert!(lists(named(ap, "wifi1"), "52:54:00:00:00:09"));
        assert!(!lists(named(ap, "wifi0"), "52:54:00:00:00:09"));
    }

    /// A mesh AP reaches its parent over the parent's radio. The parent's radio lists it, and its
    /// own uplink is a Wi-Fi interface holding its management address, so the link ends there.
    #[test]
    fn a_mesh_ap_is_listed_on_its_parents_radio() {
        let devices = map_capture(MESH_DEVICES, &[]);
        let parent = by_chassis(&devices, "02:00:0a:00:01:04");
        let mesh = by_chassis(&devices, "02:00:0a:00:01:02");

        assert!(lists(named(parent, "wifi0"), "02:00:0a:00:01:02"));
        let uplink = named(mesh, "uplink");
        assert_eq!(uplink.base.if_type, Some(if_type::IEEE80211));
        assert_eq!(uplink.base.ip_address_id, Some(mesh.ip_address.id));
    }

    /// GH #864: a gateway whose `ip` is its WAN address is recorded on its `lan_ip`. A WAN address
    /// on a private upstream network (here, behind an ISP modem) is kept for the server to place.
    #[test]
    fn a_gateway_is_recorded_on_its_lan_address_and_keeps_a_private_wan_address() {
        let devices = map_capture(PRIVATE_WAN_DEVICES, &[]);
        let gateway = by_chassis(&devices, "02:00:0c:00:00:81");

        assert_eq!(gateway.ip.to_string(), "192.168.1.1");
        assert_ne!(gateway.ip_address.base.subnet_id, Uuid::nil());
        let wan: Vec<String> = gateway
            .gateway_addresses
            .iter()
            .map(|a| a.base.ip_address.to_string())
            .collect();
        assert_eq!(wan, vec!["192.168.0.2"]);
        // Every device the controller reported is recorded.
        assert_eq!(devices.len(), parse(PRIVATE_WAN_DEVICES).len());
    }

    /// A public WAN address is not submitted: no subnet holds it and none is inferred for it.
    #[test]
    fn a_gateways_public_wan_address_is_dropped() {
        let devices = map_capture(MESH_DEVICES, &[]);
        let gateway = by_chassis(&devices, "02:00:0a:00:01:13");

        assert_eq!(gateway.ip.to_string(), "192.168.1.1");
        assert!(gateway.gateway_addresses.is_empty());
    }

    /// A `lan_ip` that does not parse falls back to `ip`. Hand-written.
    #[test]
    fn an_unparseable_lan_ip_falls_back_to_ip() {
        let device = UnifiDevice {
            mac: Some("02:00:0e:00:00:01".to_string()),
            ip: Some("192.168.1.1".to_string()),
            lan_ip: Some("not an address".to_string()),
            device_type: Some("udm".to_string()),
            ..Default::default()
        };
        let site_id = Uuid::new_v4();
        let mapped = map_devices(
            &[device],
            &ClientPlacements::default(),
            site_id,
            &capture_subnets(site_id),
        );

        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].ip.to_string(), "192.168.1.1");
        assert!(mapped[0].gateway_addresses.is_empty());
    }

    /// What the docs list as UniFi's collection covers the client lists, radios and mesh uplinks it
    /// now submits.
    #[test]
    fn captured_devices_submit_only_declared_collection() {
        for (devices, stations) in [
            (WIFI7_DEVICES, parse_stations(WIFI7_STATIONS)),
            (MESH_DEVICES, parse_stations(MESH_STATIONS)),
            (U6_LITE_DEVICES, parse_stations(U6_LITE_STATIONS)),
        ] {
            for device in map_capture(devices, &stations) {
                assert_eq!(
                    undeclared_in_submitted_host(
                        CredentialIntegration::UnifiController,
                        &device.identity.clone().into_host(Uuid::new_v4()),
                        std::slice::from_ref(&device.ip_address),
                        &[],
                        &[],
                        &device.interfaces
                    ),
                    None,
                    "{:?}",
                    device.identity.chassis_id
                );
            }
        }
    }

    /// A USG's ports as the legacy `stat/device` sends them, with the values from GH #890:
    /// `port_idx` 1 to 4 for `lan`, `lan2`, `wan` and `wan2`, whose kernel names are eth0 to
    /// eth3. A switch hangs off `lan`.
    const USG: &str = r#"{"data": [
        {"mac": "02:00:00:00:10:00", "ip": "192.168.20.1", "name": "Gateway", "type": "ugw",
         "port_table": [
            {"port_idx": 1, "name": "lan", "ifname": "eth0", "mac": "02:00:00:00:10:01", "up": true},
            {"port_idx": 2, "name": "lan2", "ifname": "eth1", "mac": "02:00:00:00:10:02"},
            {"port_idx": 3, "name": "wan", "ifname": "eth2", "mac": "02:00:00:00:10:03", "up": true},
            {"port_idx": 4, "name": "wan2", "ifname": "eth3", "mac": "02:00:00:00:10:04"}
         ]},
        {"mac": "02:00:00:00:20:00", "ip": "192.168.20.2", "name": "Switch", "type": "usw",
         "uplink": {"port_idx": 1, "uplink_mac": "02:00:00:00:10:00", "uplink_remote_port": 1},
         "port_table": [{"port_idx": 1, "name": "Port 1", "mac": "02:00:00:00:20:00"}]}
    ]}"#;

    /// The kernel name is the name the gateway's SNMP agent reports, so the server pairs these
    /// rows with the walk's by name. The controller's label stays visible as the alias.
    #[test]
    fn a_gateway_port_carries_its_kernel_name_and_the_controllers_label() {
        let devices = map(USG);
        let gateway = find(&devices, "Gateway");
        let lan = interface(gateway, 1);
        assert_eq!(lan.base.if_name.as_deref(), Some("eth0"));
        assert_eq!(lan.base.if_alias.as_deref(), Some("lan"));
        assert_eq!(lan.display_name(), "lan");
        assert_eq!(interface(gateway, 4).base.if_name.as_deref(), Some("eth3"));
    }

    /// The gateway's port 1 is not its ifIndex 1 (that is `lo`), so a child's uplink names the
    /// port by kernel name rather than by number.
    #[test]
    fn an_uplink_to_a_gateway_port_names_it_by_kernel_name() {
        let devices = map(USG);
        let switch = find(&devices, "Switch");
        assert_eq!(
            candidate(interface(switch, 1)).and_then(|c| c.lldp_port_id.clone()),
            Some(LldpPortId::InterfaceName("eth0".to_string()))
        );
    }
}

//! Which known hosts each switch port's forwarding table has learned.
//!
//! A port's `fdb_macs` are MACs seen behind it. Matched against the MACs the bundle's addresses
//! and interfaces carry, they say which devices are reached through that port, which is what lets
//! an IP be traced to the switch port it sits behind. One definition, read by the link-state
//! classification (a port with a known device behind it is linked) and by the search's node
//! associations, so the two cannot disagree about which ports face which hosts.

use std::collections::{HashMap, HashSet};

use mac_address::MacAddress;
use uuid::Uuid;

use crate::server::{
    interface_neighbors::r#impl::base::{InterfaceNeighborRow, Neighbor},
    interfaces::r#impl::base::{Interface, if_type},
    ip_addresses::r#impl::base::{IPAddress, mac_of},
    lldp::{IdentityResolution, resolver::port_named_by_mac},
    shared::attribution::AttributeSource,
};

/// A known host a port's forwarding table learned, with the addresses and interfaces that carry
/// the learned MAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnedHost {
    pub host_id: Uuid,
    /// The host's addresses whose MAC is the one learned, or, when the MAC is on one of the host's
    /// interfaces, the address that interface holds. Empty when that interface holds none.
    pub ip_address_ids: Vec<Uuid>,
    /// The host's interfaces the device is reached on: the one carrying the learned MAC, or the
    /// one holding an address that carries it. Empty when the host has no such interface, and the
    /// device is known only as a whole.
    pub interface_ids: Vec<Uuid>,
    /// The learned MACs that named this host.
    pub macs: Vec<MacAddress>,
}

/// For every port that learned at least one known host's MAC, those hosts.
///
/// A MAC resolves the way `LldpResolver::find_host_by_mac` resolves it: an address carrying it
/// first, then an interface. A MAC carried by more than one host names none of them, and a port's
/// own host is never a device behind it (a switch learns its own MAC on some ports).
pub fn learned_hosts<'a>(
    interfaces: impl IntoIterator<Item = &'a Interface> + Clone,
    ip_addresses: impl IntoIterator<Item = &'a IPAddress>,
) -> HashMap<Uuid, Vec<LearnedHost>> {
    let mut by_ip_mac: HashMap<MacAddress, (HashSet<Uuid>, Vec<Uuid>)> = HashMap::new();
    for ip in ip_addresses {
        if let Some(mac) = &ip.base.mac_address {
            let entry = by_ip_mac.entry(mac.value().0).or_default();
            entry.0.insert(ip.base.host_id);
            entry.1.push(ip.id);
        }
    }
    // Per MAC: the hosts whose interfaces carry it, those interfaces' addresses, the interfaces.
    type InterfaceMacClaims = (HashSet<Uuid>, Vec<Uuid>, Vec<Uuid>);
    let mut by_interface_mac: HashMap<MacAddress, InterfaceMacClaims> = HashMap::new();
    let mut interfaces_of_ip: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for interface in interfaces.clone() {
        if let Some(mac) = &interface.base.mac_address {
            let entry = by_interface_mac.entry(mac.value().0).or_default();
            entry.0.insert(interface.base.host_id);
            entry.1.extend(interface.base.ip_address_id);
            entry.2.push(interface.id);
        }
        if let Some(ip_id) = interface.base.ip_address_id {
            interfaces_of_ip
                .entry(ip_id)
                .or_default()
                .push(interface.id);
        }
    }
    // The one host a set names, or `None` when it names several.
    let only = |hosts: &HashSet<Uuid>| {
        let mut iter = hosts.iter();
        match (iter.next(), iter.next()) {
            (Some(host), None) => Some(*host),
            _ => None,
        }
    };
    let resolve = |mac: &MacAddress| -> Option<LearnedHost> {
        if let Some((hosts, ip_ids)) = by_ip_mac.get(mac) {
            return Some(LearnedHost {
                host_id: only(hosts)?,
                ip_address_ids: ip_ids.clone(),
                interface_ids: ip_ids
                    .iter()
                    .flat_map(|ip| interfaces_of_ip.get(ip).into_iter().flatten().copied())
                    .collect(),
                macs: vec![*mac],
            });
        }
        let (hosts, ip_ids, interface_ids) = by_interface_mac.get(mac)?;
        Some(LearnedHost {
            host_id: only(hosts)?,
            ip_address_ids: ip_ids.clone(),
            interface_ids: interface_ids.clone(),
            macs: vec![*mac],
        })
    };

    let learning = learning_ports(interfaces);
    let closest = closest_ports(&learning);

    let mut learned = HashMap::new();
    for (interface, macs) in &learning {
        let mut hosts: Vec<LearnedHost> = Vec::new();
        for mac in macs {
            if closest.get(mac) != Some(&interface.id) {
                continue;
            }
            let Some(host) = resolve(mac) else { continue };
            if host.host_id == interface.base.host_id {
                continue;
            }
            match hosts.iter_mut().find(|h| h.host_id == host.host_id) {
                Some(existing) => {
                    existing.ip_address_ids.extend(host.ip_address_ids);
                    existing.interface_ids.extend(host.interface_ids);
                    existing.macs.extend(host.macs);
                }
                None => hosts.push(host),
            }
        }
        if !hosts.is_empty() {
            learned.insert(interface.id, hosts);
        }
    }
    learned
}

/// Every port with a forwarding table, with its MACs parsed.
fn learning_ports<'a>(
    interfaces: impl IntoIterator<Item = &'a Interface>,
) -> Vec<(&'a Interface, Vec<MacAddress>)> {
    interfaces
        .into_iter()
        .filter_map(|interface| {
            let macs: Vec<MacAddress> = interface
                .base
                .fdb_macs()?
                .iter()
                .filter_map(|raw| raw.parse().ok())
                .collect();
            Some((interface, macs))
        })
        .collect()
}

/// The port each MAC is placed on.
///
/// A port whose table is a controller's client list ([`AttributeSource::is_client_port`]) comes
/// first: the controller names the port the client is on, where a learned table only shows the
/// client is somewhere behind the port. Otherwise, of the ports that learned the MAC, the one that
/// learned the fewest MACs, which is the port closest to the device. An uplink learns every MAC
/// behind the next switch, so without this each device would be reached through every port on the
/// path.
///
/// [`AttributeSource::is_client_port`]: crate::server::shared::attribution::AttributeSource::is_client_port
fn closest_ports(learning: &[(&Interface, Vec<MacAddress>)]) -> HashMap<MacAddress, Uuid> {
    let mut closest: HashMap<MacAddress, (bool, usize, Uuid)> = HashMap::new();
    for (interface, macs) in learning {
        let learned_only = !interface
            .base
            .fdb_macs
            .as_ref()
            .is_some_and(|fdb| fdb.source().is_client_port());
        for mac in macs {
            let candidate = (learned_only, macs.len(), interface.id);
            closest
                .entry(*mac)
                .and_modify(|best| *best = (*best).min(candidate))
                .or_insert(candidate);
        }
    }
    closest
        .into_iter()
        .map(|(mac, (_, _, port))| (mac, port))
        .collect()
}

/// The port each MAC is placed on, by the rule [`learned_hosts`] uses. For the passes that store
/// forwarding-table links, so they place a MAC where the topology draws it.
pub fn placed_ports<'a>(
    interfaces: impl IntoIterator<Item = &'a Interface>,
) -> HashMap<MacAddress, Uuid> {
    closest_ports(&learning_ports(interfaces))
}

/// Where each device a forwarding table learned is drawn from, once each port's link partner is
/// taken into account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LearnedPlacement {
    /// Per port, the devices reached through it directly. A link partner's Wi-Fi interface is a
    /// port here too: the devices behind the partner are reached over it.
    pub by_port: HashMap<Uuid, Vec<LearnedHost>>,
    /// Per link partner with no Wi-Fi interface, the devices reached through it.
    pub through_host: HashMap<Uuid, Vec<LearnedHost>>,
}

impl LearnedPlacement {
    /// The interfaces some port reached: the far ends in either map.
    pub fn learned_interfaces(&self) -> HashSet<Uuid> {
        self.by_port
            .values()
            .chain(self.through_host.values())
            .flatten()
            .flat_map(|host| host.interface_ids.iter().copied())
            .collect()
    }
}

/// Gives each device in `learned` with no interface holding its address the port its MAC names, so
/// the topology has an end to draw to.
///
/// A bridge holds the address its member port's MAC is on, and bond members share one, so neither has
/// a port the address is linked to. Several ports the MAC can't tell apart give the lowest-numbered
/// one: the link says the device is there, and has to end on the same port each time. Not part of
/// [`learned_hosts`], whose empty list is what makes the forwarding-table pass record a port.
fn draw_to_ports_sharing_a_mac<'a>(
    learned: &mut HashMap<Uuid, Vec<LearnedHost>>,
    interfaces: impl IntoIterator<Item = &'a Interface>,
) {
    let mut portless: HashMap<(Uuid, MacAddress), Vec<&Interface>> = learned
        .values()
        .flatten()
        .filter(|device| device.interface_ids.is_empty())
        .flat_map(|device| {
            device
                .macs
                .iter()
                .map(|mac| ((device.host_id, *mac), vec![]))
        })
        .collect();
    if portless.is_empty() {
        return;
    }
    for interface in interfaces {
        if let Some(mac) = mac_of(&interface.base.mac_address)
            && let Some(carrying) = portless.get_mut(&(interface.base.host_id, mac))
        {
            carrying.push(interface);
        }
    }
    for device in learned
        .values_mut()
        .flatten()
        .filter(|device| device.interface_ids.is_empty())
    {
        for mac in &device.macs {
            let carrying = &portless[&(device.host_id, *mac)];
            let port = match port_named_by_mac(carrying.iter().copied()) {
                IdentityResolution::Resolved(port) => Some(port),
                IdentityResolution::Ambiguous(ports) => carrying
                    .iter()
                    .filter(|i| ports.contains(&i.id))
                    // `None` sorts before every number, and a row without one isn't a member the device
                    // lists.
                    .min_by_key(|i| (i.base.if_index.is_none(), i.base.if_index, i.id))
                    .map(|i| i.id),
                IdentityResolution::NotFound | IdentityResolution::NoStrategy => None,
            };
            device.interface_ids.extend(port);
        }
    }
}

/// [`learned_hosts`], with each port's other devices moved behind the port's link partner.
///
/// A port takes one cable. When the adjacency rows name exactly one device at the other end of a
/// port's link, every other device the port learned is reached through that device, not plugged
/// into the port. They are drawn from the partner's Wi-Fi interface when it has one, since a
/// device behind an access point is associated to its radio, and from the partner itself
/// otherwise.
///
/// A device with an adjacency row of its own stays where the forwarding table put it: that row
/// already places it. A port whose rows name several devices (a shared segment) is left as
/// learned, because which of them a device sits behind is unknown.
pub fn learned_placement<'a>(
    interfaces: impl IntoIterator<Item = &'a Interface> + Clone,
    ip_addresses: impl IntoIterator<Item = &'a IPAddress>,
    neighbours: &[InterfaceNeighborRow],
) -> LearnedPlacement {
    let mut learned = learned_hosts(interfaces.clone(), ip_addresses);
    draw_to_ports_sharing_a_mac(&mut learned, interfaces.clone());
    if neighbours.is_empty() {
        return LearnedPlacement {
            by_port: learned,
            through_host: HashMap::new(),
        };
    }

    let mut host_of_interface: HashMap<Uuid, Uuid> = HashMap::new();
    let mut radio_of_host: HashMap<Uuid, Uuid> = HashMap::new();
    for interface in interfaces {
        host_of_interface.insert(interface.id, interface.base.host_id);
        if interface.base.if_type == Some(if_type::IEEE80211) {
            radio_of_host
                .entry(interface.base.host_id)
                .and_modify(|radio| *radio = (*radio).min(interface.id))
                .or_insert(interface.id);
        }
    }

    let mut partners: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    let mut with_adjacency: HashSet<Uuid> = HashSet::new();
    for row in neighbours {
        let Some(&local_host) = host_of_interface.get(&row.interface_id) else {
            continue;
        };
        let far_host = match row.neighbor {
            Neighbor::Host(host_id) => Some(host_id),
            Neighbor::Interface(id) => host_of_interface.get(&id).copied(),
        };
        let Some(far_host) = far_host else { continue };
        with_adjacency.insert(local_host);
        with_adjacency.insert(far_host);
        partners
            .entry(row.interface_id)
            .or_default()
            .insert(far_host);
        if let Neighbor::Interface(far_interface) = row.neighbor {
            partners
                .entry(far_interface)
                .or_default()
                .insert(local_host);
        }
    }

    let mut placement = LearnedPlacement::default();
    let mut ports: Vec<(Uuid, Vec<LearnedHost>)> = learned.into_iter().collect();
    ports.sort_by_key(|(port_id, _)| *port_id);
    for (port_id, hosts) in ports {
        let port_host = host_of_interface.get(&port_id).copied();
        let partner = partners.get(&port_id).and_then(|set| {
            let mut others = set.iter().filter(|h| Some(**h) != port_host);
            match (others.next(), others.next()) {
                (Some(only), None) => Some(*only),
                _ => None,
            }
        });
        let Some(partner) = partner else {
            placement.by_port.entry(port_id).or_default().extend(hosts);
            continue;
        };
        let (direct, behind): (Vec<LearnedHost>, Vec<LearnedHost>) = hosts
            .into_iter()
            .partition(|h| h.host_id == partner || with_adjacency.contains(&h.host_id));
        if !direct.is_empty() {
            placement.by_port.entry(port_id).or_default().extend(direct);
        }
        if behind.is_empty() {
            continue;
        }
        match radio_of_host.get(&partner) {
            Some(radio) => placement.by_port.entry(*radio).or_default().extend(behind),
            None => placement
                .through_host
                .entry(partner)
                .or_default()
                .extend(behind),
        }
    }
    placement
}

/// The links the topology draws on `interface` that no row on it stores, each as a row on it
/// naming the far end. Only the far device reports these links: a switch port's row, or its
/// forwarding table, says what is at the other end, and the device at that end has no row of its
/// own.
///
/// They are, in order: a row on another device's port naming this interface, or naming this
/// device when that port's table learned it on this interface; a device this port's table placed
/// on it; a port whose table placed this interface behind it; and a link partner a device was
/// reached through. A stored row keeps its id and source. A placement takes the far end's id and
/// `ForwardingTable`. A far device listed once, after `interface`'s own rows, and a placement is
/// left out for a device a stored row already joins to this one, as the topology leaves out its
/// edge.
pub fn far_end_rows(
    interface: &Interface,
    rows: &[InterfaceNeighborRow],
    placement: &LearnedPlacement,
    host_of_interface: impl Fn(Uuid) -> Option<Uuid>,
) -> Vec<InterfaceNeighborRow> {
    let here = interface.id;
    let this_host = interface.base.host_id;
    let far_host = |neighbor: Neighbor| match neighbor {
        Neighbor::Host(id) => Some(id),
        Neighbor::Interface(id) => host_of_interface(id),
    };
    // The topology draws a placed device from its first interface.
    let placed_here = |learned: &LearnedHost| {
        learned.host_id == this_host && learned.interface_ids.first() == Some(&here)
    };
    let placed_on = |port: Uuid| {
        placement
            .by_port
            .get(&port)
            .is_some_and(|learned| learned.iter().any(placed_here))
    };
    let row_to = |id: Uuid, neighbor: Neighbor, source: AttributeSource| InterfaceNeighborRow {
        id,
        interface_id: here,
        neighbor,
        neighbor_seen_at: None,
        source,
    };

    let mut joined: HashSet<Uuid> = HashSet::new();
    let mut found: Vec<(InterfaceNeighborRow, Uuid)> = Vec::new();
    for row in rows {
        let (Some(local), Some(far)) =
            (host_of_interface(row.interface_id), far_host(row.neighbor))
        else {
            continue;
        };
        if local == this_host {
            joined.insert(far);
        } else if far == this_host {
            joined.insert(local);
            let names_here = match row.neighbor {
                Neighbor::Interface(id) => id == here,
                Neighbor::Host(_) => placed_on(row.interface_id),
            };
            if names_here {
                let mirrored = InterfaceNeighborRow {
                    interface_id: here,
                    neighbor: Neighbor::Interface(row.interface_id),
                    ..*row
                };
                found.push((mirrored, local));
            }
        }
    }

    let mut placed: Vec<(InterfaceNeighborRow, Uuid)> = Vec::new();
    for learned in placement.by_port.get(&here).into_iter().flatten() {
        let neighbor = learned
            .interface_ids
            .first()
            .map_or(Neighbor::Host(learned.host_id), |id| {
                Neighbor::Interface(*id)
            });
        let id = neighbor.interface_id().unwrap_or(learned.host_id);
        placed.push((
            row_to(id, neighbor, AttributeSource::ForwardingTable),
            learned.host_id,
        ));
    }
    let mut ports: Vec<(&Uuid, &Vec<LearnedHost>)> = placement.by_port.iter().collect();
    ports.sort_by_key(|(port, _)| **port);
    for (port, learned) in ports {
        if *port != here
            && learned.iter().any(placed_here)
            && let Some(host) = host_of_interface(*port)
        {
            let neighbor = Neighbor::Interface(*port);
            placed.push((
                row_to(*port, neighbor, AttributeSource::ForwardingTable),
                host,
            ));
        }
    }
    let mut partners: Vec<(&Uuid, &Vec<LearnedHost>)> = placement.through_host.iter().collect();
    partners.sort_by_key(|(host, _)| **host);
    for (partner, learned) in partners {
        if learned.iter().any(placed_here) {
            let neighbor = Neighbor::Host(*partner);
            placed.push((
                row_to(*partner, neighbor, AttributeSource::ForwardingTable),
                *partner,
            ));
        }
    }
    found.extend(placed.into_iter().filter(|(_, far)| !joined.contains(far)));

    let mut listed: HashSet<Uuid> = rows
        .iter()
        .filter(|row| row.interface_id == here)
        .filter_map(|row| far_host(row.neighbor))
        .collect();
    found
        .into_iter()
        .filter(|(_, far)| *far != this_host && listed.insert(*far))
        .map(|(row, _)| row)
        .collect()
}

/// The interfaces some port's forwarding table reached: the far ends of the ports in `learned`.
pub fn learned_interfaces(learned: &HashMap<Uuid, Vec<LearnedHost>>) -> HashSet<Uuid> {
    learned
        .values()
        .flatten()
        .flat_map(|host| host.interface_ids.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::interfaces::r#impl::base::{FdbMacs, FdbMacsValue, InterfaceBase};
    use crate::server::ip_addresses::r#impl::base::{IPAddressBase, MacEvidence, MacEvidenceValue};
    use crate::server::services::r#impl::patterns::ClientProbe;
    use crate::server::shared::attribution::AttributeSource;

    const SWITCH: Uuid = Uuid::from_u128(1);
    const PLC: Uuid = Uuid::from_u128(2);
    const PLC_MAC: &str = "00:80:63:12:ab:cd";

    fn mac(raw: &str) -> MacEvidence {
        MacEvidence::new(
            MacEvidenceValue(raw.parse().unwrap()),
            AttributeSource::ArpReply,
        )
    }

    fn port(host_id: Uuid, learned: &[&str]) -> Interface {
        Interface::new(InterfaceBase {
            host_id,
            fdb_macs: Some(FdbMacs::new(
                FdbMacsValue(learned.iter().map(|m| m.to_string()).collect()),
                AttributeSource::ForwardingTable,
            )),
            ..Default::default()
        })
    }

    fn address(host_id: Uuid, raw_mac: &str) -> IPAddress {
        IPAddress::new(IPAddressBase {
            host_id,
            mac_address: Some(mac(raw_mac)),
            ..Default::default()
        })
    }

    #[test]
    fn a_port_learns_the_host_and_address_holding_the_mac() {
        let access = port(SWITCH, &[PLC_MAC]);
        let plc_ip = address(PLC, PLC_MAC);
        let learned = learned_hosts(std::slice::from_ref(&access), std::slice::from_ref(&plc_ip));
        assert_eq!(
            learned.get(&access.id),
            Some(&vec![LearnedHost {
                host_id: PLC,
                ip_address_ids: vec![plc_ip.id],
                interface_ids: vec![],
                macs: vec![PLC_MAC.parse().unwrap()],
            }])
        );
    }

    #[test]
    fn a_mac_two_hosts_carry_names_neither_and_a_switchs_own_mac_is_not_behind_it() {
        let shared = "00:80:63:00:00:09";
        let own = "00:80:63:00:00:01";
        let access = port(SWITCH, &[shared, own]);
        let addresses = [
            address(PLC, shared),
            address(Uuid::from_u128(3), shared),
            address(SWITCH, own),
        ];
        assert!(learned_hosts(&[access], &addresses).is_empty());
    }

    #[test]
    fn a_mac_on_an_interface_names_its_host_when_no_address_carries_it() {
        let access = port(SWITCH, &[PLC_MAC]);
        let plc_port = Interface::new(InterfaceBase {
            host_id: PLC,
            mac_address: Some(mac(PLC_MAC)),
            ..Default::default()
        });
        let learned = learned_hosts(&[access.clone(), plc_port], &[]);
        assert_eq!(learned.get(&access.id).map(|h| h[0].host_id), Some(PLC));
    }

    /// An uplink learns every MAC behind the next switch. The device is reached through the access
    /// port that learned it with the fewest neighbours, not through every port on the path.
    #[test]
    fn a_mac_learned_on_an_uplink_and_an_access_port_is_reached_only_through_the_access_port() {
        let access = port(SWITCH, &[PLC_MAC]);
        let uplink = port(Uuid::from_u128(3), &[PLC_MAC, "00:80:63:00:00:01"]);
        let plc_ip = address(PLC, PLC_MAC);
        let learned = learned_hosts(
            &[access.clone(), uplink.clone()],
            std::slice::from_ref(&plc_ip),
        );
        assert_eq!(learned.get(&access.id).map(|h| h[0].host_id), Some(PLC));
        assert!(!learned.contains_key(&uplink.id));
    }

    const AP: Uuid = Uuid::from_u128(10);
    const LAPTOP: Uuid = Uuid::from_u128(11);
    const TV: Uuid = Uuid::from_u128(12);
    const AP_MAC: &str = "50:c7:bf:30:34:01";
    const LAPTOP_MAC: &str = "3c:22:fb:30:35:01";
    const TV_MAC: &str = "f0:18:98:30:33:01";

    fn partner_row(port: &Interface, partner: Uuid) -> InterfaceNeighborRow {
        InterfaceNeighborRow {
            id: Uuid::new_v4(),
            interface_id: port.id,
            neighbor: Neighbor::Host(partner),
            neighbor_seen_at: None,
            source: AttributeSource::Manual,
        }
    }

    fn radio(host_id: Uuid) -> Interface {
        Interface::new(InterfaceBase {
            host_id,
            if_type: Some(if_type::IEEE80211),
            ..Default::default()
        })
    }

    fn hosts_of(learned: Option<&Vec<LearnedHost>>) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = learned.into_iter().flatten().map(|h| h.host_id).collect();
        ids.sort();
        ids
    }

    /// The reporter's AP on switch port 8: once the port's link partner is known, the devices the
    /// port learned besides it sit behind it rather than on the port.
    #[test]
    fn devices_a_port_learned_besides_its_link_partner_are_reached_through_the_partner() {
        let port8 = port(SWITCH, &[AP_MAC, LAPTOP_MAC, TV_MAC]);
        let addresses = [
            address(AP, AP_MAC),
            address(LAPTOP, LAPTOP_MAC),
            address(TV, TV_MAC),
        ];
        let rows = [partner_row(&port8, AP)];

        let placed = learned_placement(std::slice::from_ref(&port8), &addresses, &rows);

        assert_eq!(hosts_of(placed.by_port.get(&port8.id)), vec![AP]);
        assert_eq!(
            hosts_of(placed.through_host.get(&AP)),
            vec![LAPTOP, TV],
            "with no Wi-Fi interface on the partner, they hang off the partner itself"
        );
    }

    /// A partner with a Wi-Fi interface carries the devices behind it on that radio, which makes
    /// the radio a linked port for the filter and the graph alike.
    #[test]
    fn devices_behind_a_partner_with_a_wifi_interface_are_placed_on_its_radio() {
        let port8 = port(SWITCH, &[AP_MAC, LAPTOP_MAC]);
        let ap_radio = radio(AP);
        let addresses = [address(AP, AP_MAC), address(LAPTOP, LAPTOP_MAC)];
        let rows = [partner_row(&port8, AP)];

        let placed = learned_placement(&[port8.clone(), ap_radio.clone()], &addresses, &rows);

        assert_eq!(hosts_of(placed.by_port.get(&ap_radio.id)), vec![LAPTOP]);
        assert!(placed.through_host.is_empty());
    }

    /// A device with an adjacency row of its own is placed by that row, so the partner rule leaves
    /// it where the forwarding table put it.
    #[test]
    fn a_device_with_its_own_adjacency_is_not_moved_behind_the_partner() {
        let port8 = port(SWITCH, &[AP_MAC, LAPTOP_MAC, TV_MAC]);
        let tv_port = Interface::new(InterfaceBase {
            host_id: TV,
            ..Default::default()
        });
        let addresses = [
            address(AP, AP_MAC),
            address(LAPTOP, LAPTOP_MAC),
            address(TV, TV_MAC),
        ];
        let tv_lldp = InterfaceNeighborRow {
            id: Uuid::new_v4(),
            interface_id: tv_port.id,
            neighbor: Neighbor::Host(Uuid::from_u128(99)),
            neighbor_seen_at: None,
            source: AttributeSource::Unspecified,
        };
        let rows = [partner_row(&port8, AP), tv_lldp];

        let placed = learned_placement(&[port8.clone(), tv_port], &addresses, &rows);

        assert_eq!(hosts_of(placed.by_port.get(&port8.id)), vec![AP, TV]);
        assert_eq!(hosts_of(placed.through_host.get(&AP)), vec![LAPTOP]);
    }

    /// Two devices named at the other end of one port is a shared segment: which of them a device
    /// sits behind is unknown, so the port keeps everything it learned.
    #[test]
    fn a_port_with_several_link_partners_keeps_what_it_learned() {
        let port8 = port(SWITCH, &[AP_MAC, LAPTOP_MAC]);
        let addresses = [address(AP, AP_MAC), address(LAPTOP, LAPTOP_MAC)];
        let rows = [
            partner_row(&port8, AP),
            partner_row(&port8, Uuid::from_u128(98)),
        ];

        let placed = learned_placement(std::slice::from_ref(&port8), &addresses, &rows);

        assert_eq!(hosts_of(placed.by_port.get(&port8.id)), vec![AP, LAPTOP]);
        assert!(placed.through_host.is_empty());
    }

    /// A port whose table is a controller's client list.
    fn listed_port(host_id: Uuid, listed: &[&str]) -> Interface {
        Interface::new(InterfaceBase {
            host_id,
            fdb_macs: Some(FdbMacs::new(
                FdbMacsValue(listed.iter().map(|m| m.to_string()).collect()),
                AttributeSource::ClientPort(ClientProbe::UnifiController),
            )),
            ..Default::default()
        })
    }

    /// GH #860: an upstream SNMP switch whose table has aged down to the one client still learns
    /// fewer MACs than the downstream switch's port the controller lists it on, with its VMs. The
    /// controller names the port, so the client is placed there.
    #[test]
    fn a_controllers_client_list_places_a_mac_ahead_of_a_port_that_learned_fewer() {
        let downstream = listed_port(SWITCH, &[PLC_MAC, "52:54:00:00:00:01", "52:54:00:00:00:02"]);
        let upstream_uplink = port(Uuid::from_u128(3), &[PLC_MAC]);
        let plc_ip = address(PLC, PLC_MAC);

        let learned = learned_hosts(
            &[upstream_uplink.clone(), downstream.clone()],
            std::slice::from_ref(&plc_ip),
        );

        assert_eq!(hosts_of(learned.get(&downstream.id)), vec![PLC]);
        assert!(!learned.contains_key(&upstream_uplink.id));
        assert_eq!(
            placed_ports(&[upstream_uplink, downstream.clone()]).get(&PLC_MAC.parse().unwrap()),
            Some(&downstream.id),
            "the stored-link pass places it where the topology draws it"
        );
    }

    /// A port that only learned the client still places it when no controller lists it, and
    /// between two learned ports the one that learned fewer still wins.
    #[test]
    fn learned_ports_still_place_by_fewest_macs() {
        let access = port(SWITCH, &[PLC_MAC]);
        let uplink = port(Uuid::from_u128(3), &[PLC_MAC, "00:80:63:00:00:01"]);
        let listed_elsewhere = listed_port(Uuid::from_u128(4), &["52:54:00:00:00:01"]);

        let placed = placed_ports(&[uplink, access.clone(), listed_elsewhere]);

        assert_eq!(placed.get(&PLC_MAC.parse().unwrap()), Some(&access.id));
    }

    /// A controller-listed port whose one link partner a person set (an unmanaged AP) still moves
    /// the other clients behind the partner: the client list decides the port, the partner rule
    /// what hangs behind it.
    #[test]
    fn a_listed_port_with_a_person_set_partner_moves_its_clients_behind_the_partner() {
        let port8 = listed_port(SWITCH, &[AP_MAC, LAPTOP_MAC]);
        let ap_radio = radio(AP);
        let addresses = [address(AP, AP_MAC), address(LAPTOP, LAPTOP_MAC)];
        let rows = [partner_row(&port8, AP)];

        let placed = learned_placement(&[port8.clone(), ap_radio.clone()], &addresses, &rows);

        assert_eq!(hosts_of(placed.by_port.get(&port8.id)), vec![AP]);
        assert_eq!(hosts_of(placed.by_port.get(&ap_radio.id)), vec![LAPTOP]);
    }

    fn wired(host_id: Uuid, raw_mac: &str) -> Interface {
        Interface::new(InterfaceBase {
            host_id,
            mac_address: Some(mac(raw_mac)),
            ..Default::default()
        })
    }

    /// The dev lab's boardroom AP and the laptop on its Wi-Fi: only switch port 8 reports either
    /// link. Each end lists the link the topology draws to it, and the row the switch stores keeps
    /// its source.
    #[test]
    fn each_end_lists_the_link_only_the_far_device_reports() {
        let port8 = port(SWITCH, &[AP_MAC, LAPTOP_MAC]);
        let ap_uplink = wired(AP, AP_MAC);
        let ap_radio = radio(AP);
        let laptop_port = wired(LAPTOP, LAPTOP_MAC);
        let interfaces = [
            port8.clone(),
            ap_uplink.clone(),
            ap_radio.clone(),
            laptop_port.clone(),
        ];
        let rows = [partner_row(&port8, AP)];
        let placed = learned_placement(&interfaces, &[], &rows);
        let host_of = |id: Uuid| {
            interfaces
                .iter()
                .find(|i| i.id == id)
                .map(|i| i.base.host_id)
        };
        let far = |interface: &Interface| -> Vec<(Neighbor, AttributeSource)> {
            far_end_rows(interface, &rows, &placed, host_of)
                .into_iter()
                .map(|row| (row.neighbor, row.source))
                .collect()
        };

        assert_eq!(
            far(&ap_uplink),
            vec![(Neighbor::Interface(port8.id), AttributeSource::Manual)]
        );
        assert_eq!(
            far(&ap_radio),
            vec![(
                Neighbor::Interface(laptop_port.id),
                AttributeSource::ForwardingTable
            )]
        );
        assert_eq!(
            far(&laptop_port),
            vec![(
                Neighbor::Interface(ap_radio.id),
                AttributeSource::ForwardingTable
            )]
        );
        // The switch port stores its row, so it lists nothing more.
        assert!(far(&port8).is_empty());
    }
}

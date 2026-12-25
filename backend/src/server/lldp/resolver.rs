//! LLDP resolution trait and implementation.
//!
//! This module provides:
//! - `LldpResolver` trait for LLDP neighbor resolution database lookups
//! - `LldpResolverImpl` production implementation using database services

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use async_trait::async_trait;
use mac_address::MacAddress;
use uuid::Uuid;

use crate::server::{
    hosts::r#impl::base::Host,
    interfaces::{r#impl::base::Interface, service::InterfaceService},
    ip_addresses::{
        r#impl::base::{IPAddress, mac_of},
        service::IPAddressService,
    },
    shared::{
        services::traits::CrudService,
        storage::{
            filter::StorableFilter,
            generic::GenericPostgresStorage,
            traits::{Storage, Unique},
        },
    },
};

use super::IdentityResolution;

/// Interfaces by host and MAC, the group each shared-MAC rule below decides over.
pub(crate) fn interfaces_by_host_mac<'a>(
    interfaces: impl IntoIterator<Item = &'a Interface>,
) -> HashMap<(Uuid, MacAddress), Vec<&'a Interface>> {
    let mut grouped: HashMap<_, Vec<&Interface>> = HashMap::new();
    for interface in interfaces {
        if let Some(mac) = mac_of(&interface.base.mac_address) {
            grouped
                .entry((interface.base.host_id, mac))
                .or_default()
                .push(interface);
        }
    }
    grouped
}

/// The port a MAC names, given a host's rows that carry it.
///
/// A MAC names a port only when exactly one physical interface on the host carries it, or when
/// exactly one of several physical candidates is also the one the device's own ipAddrTable binds
/// an address to.
///
/// Virtual rows are excluded because they contest a lookup they can never win: a VLAN or loopback
/// interface is not the far end of a cable, and on the customer's Westermo six `propVirtual` VLAN
/// rows share the chassis base MAC while all ten physical ports have unique addresses. Counting
/// them turned every such lookup `Ambiguous` and cost the port.
///
/// That guard alone isn't enough for a Windows host whose NDIS filter/LWF pseudo-interfaces (WFP
/// Native MAC Layer, QoS Packet Scheduler, WFP 802.3 filters) sit on top of the same miniport and
/// report the identical MAC with an ordinary ethernet `if_type` (GH #668). There is no wire a
/// filter driver terminates, so among these candidates exactly one is capable of being the far end
/// of the cable, but `if_type` cannot say which. `ip_configured` can: `ipAddrTable` only ever binds
/// the device's IP to a real IP-stack adapter, never to a filter driver riding on top of one, so it
/// survives as a tie-break where MAC and type alone leave several physical rows standing. See
/// `InterfaceBase::ip_configured`'s doc comment for what the flag asserts and why.
pub(crate) fn port_named_by_mac<'a>(
    carrying: impl IntoIterator<Item = &'a Interface>,
) -> IdentityResolution {
    let physical: Vec<&Interface> = carrying.into_iter().filter(|i| i.is_physical()).collect();
    if let [] | [_] = physical.as_slice() {
        return IdentityResolution::from_matches(physical.iter().map(|i| i.id));
    }
    // Exactly one candidate carries the device's own IP binding: that's the physical NIC. Zero
    // (nothing bound yet, or a non-Windows device this signal doesn't apply to) or more than one
    // (e.g. two NICs sharing a MAC through a teaming misconfiguration, or a non-native SNMP agent
    // exposing more than one adapter as IP-bound) leaves the tie unresolved: never guess between
    // equally-plausible candidates.
    let mut ip_configured = physical.iter().filter(|i| i.base.ip_configured);
    match (ip_configured.next(), ip_configured.next()) {
        (Some(port), None) => IdentityResolution::Resolved(port.id),
        _ => IdentityResolution::Ambiguous(physical.iter().map(|i| i.id).collect()),
    }
}

/// The stored row that evidence naming only a MAC describes, given a host's interfaces that carry the
/// MAC.
///
/// The port the MAC names among the interfaces the device lists. When it names none of them, the rows
/// known only by their MAC describe one port between them, and the oldest stands for it.
pub(crate) fn row_known_by_mac<'a>(carrying: &[&'a Interface]) -> Option<&'a Interface> {
    let (mac_only, listed): (Vec<&Interface>, Vec<&Interface>) = carrying
        .iter()
        .copied()
        .partition(|i| i.is_known_only_by_mac());
    match port_named_by_mac(listed.iter().copied()) {
        IdentityResolution::Resolved(port) => listed.into_iter().find(|i| i.id == port),
        IdentityResolution::Ambiguous(_)
        | IdentityResolution::NotFound
        | IdentityResolution::NoStrategy => {
            mac_only.into_iter().min_by_key(|i| (i.created_at, i.id))
        }
    }
}

/// Trait for LLDP resolution database lookups.
///
/// This trait abstracts database access for LLDP resolution, enabling:
/// - Dependency injection in the resolution methods on enums
/// - Easier testing with mock implementations
/// - Clean separation between LLDP types and database layer
///
/// Every lookup is scoped to live SCD2 rows (`valid_to IS NULL`). A neighbor resolved onto a
/// closed snapshot copy writes a `Neighbor::Interface` id the topology read path cannot see, so
/// the edge silently disappears — that is the `dangling` bucket in the L2 summary.
///
/// # A MAC identifies a port only when it is unique within the device
///
/// `ifPhysAddress` is not required to differ between a device's ports, and on a large family of
/// switches it does not: the chassis base MAC is reported on every port (GH #668). Every lookup
/// below whose column is non-unique therefore resolves only on a single match — enforced by the
/// storage layer itself through [`Unique`], and reported as [`IdentityResolution::Ambiguous`]
/// where the caller can act on the distinction. Picking an arbitrary row instead does not
/// produce a missing link, it produces a
/// *wrong* one: a port-precise edge drawn to whichever port the database happened to return first,
/// which reads as authoritative.
#[async_trait]
pub trait LldpResolver: Send + Sync {
    /// Find host by MAC address (via ip_addresses.mac_address, then interfaces.mac_address).
    ///
    /// Many interfaces on one host may legitimately carry the MAC — that is one host, and it
    /// resolves. Two *different* hosts carrying it is a duplicate this cannot choose between, and
    /// resolves to nothing so the caller's later tiers get their turn.
    async fn find_host_by_mac(&self, mac: &str, site_id: Uuid) -> IdentityResolution;

    /// Find host by IP address (via ip_addresses table).
    async fn find_host_by_ip(&self, ip: &IpAddr, site_id: Uuid) -> IdentityResolution;

    /// Find host by interface name (via interfaces.if_descr), walked rows only.
    ///
    /// A row recorded from a neighbour's advertisement names a port on the far end, not the host
    /// site-wide, and a generic name (`Ethernet2`) there would turn another host's match
    /// ambiguous (GH #717).
    async fn find_host_by_if_name(&self, name: &str, site_id: Uuid) -> IdentityResolution;

    /// Find host by chassis_id field on hosts table.
    ///
    /// Resolves only when exactly one host carries the identifier — see
    /// [`LldpResolver::find_host_by_sys_name`] for why the count matters.
    async fn find_host_by_chassis_id(&self, chassis_id: &str, site_id: Uuid) -> IdentityResolution;

    /// Find host by sys_name field on hosts table.
    ///
    /// Resolves only when exactly one host in the site carries the name. SNMP `sysName` is
    /// operator-assigned and frequently left at a vendor default ("switch", "MikroTik"), so a
    /// first-match lookup would attach links to an arbitrary one of several identically named
    /// devices. Ambiguity is reported as "unresolved", not as a guess.
    async fn find_host_by_sys_name(&self, sys_name: &str, site_id: Uuid) -> IdentityResolution;

    /// Find the one interface on `host_id` carrying this MAC.
    ///
    /// Reports [`IdentityResolution::Ambiguous`] rather than choosing when the device repeats the
    /// MAC across several *physical* ports, so the neighbour degrades to a device-level edge and
    /// the reason reaches the resolution summary. Virtual interfaces are not candidate far ends
    /// and do not contest the lookup — see `if_type::EXCLUDED_IF_TYPES`.
    async fn find_interface_by_mac(&self, mac: &str, host_id: Uuid) -> IdentityResolution;

    /// Find the one interface on `host_id` whose `ifDescr`, `ifName` or `ifAlias` is this name.
    ///
    /// All three columns are non-unique, so each is resolved on a single match only.
    async fn find_interface_by_name(&self, name: &str, host_id: Uuid) -> Option<Uuid>;

    /// Find interface by ifIndex on a known host.
    async fn find_interface_by_if_index(&self, if_index: i32, host_id: Uuid) -> Option<Uuid>;

    /// Find interface by IP address (via ip_address_id FK).
    async fn find_interface_by_ip(&self, ip: &IpAddr, host_id: Uuid) -> Option<Uuid>;
}

/// Production implementation of `LldpResolver`.
///
/// Uses database services to look up entities for LLDP neighbor resolution.
pub struct LldpResolverImpl {
    interface_service: Arc<InterfaceService>,
    ip_address_service: Arc<IPAddressService>,
    host_storage: Arc<GenericPostgresStorage<Host>>,
}

impl LldpResolverImpl {
    pub fn new(
        interface_service: Arc<InterfaceService>,
        ip_address_service: Arc<IPAddressService>,
        host_storage: Arc<GenericPostgresStorage<Host>>,
    ) -> Self {
        Self {
            interface_service,
            ip_address_service,
            host_storage,
        }
    }
}

#[async_trait]
impl LldpResolver for LldpResolverImpl {
    async fn find_host_by_mac(&self, mac: &str, site_id: Uuid) -> IdentityResolution {
        let Ok(mac_addr) = mac.parse::<mac_address::MacAddress>() else {
            return IdentityResolution::NotFound;
        };

        // Primary: Interface MAC (populated from ARP or SNMP ipAddrTable enrichment)
        let filter = StorableFilter::<IPAddress>::new_from_site_ids(&[site_id])
            .mac_address(&mac_addr)
            .live();
        if let Ok(Unique::One(ip_address)) = self.ip_address_service.get_unique(filter).await {
            return IdentityResolution::Resolved(ip_address.base.host_id);
        }

        // Fallback: Interface MAC (from SNMP ifPhysAddress, always present for SNMP hosts).
        //
        // Collapsed to distinct hosts before the single-match rule is applied: a switch reporting
        // its chassis MAC on all 48 ports returns 48 rows and one host, and that host is the
        // answer. Only rows spanning more than one host are genuinely ambiguous.
        let filter = StorableFilter::<Interface>::new_from_site_ids(&[site_id])
            .mac_address(&mac_addr)
            .live();
        let Ok(entries) = self.interface_service.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };
        let mut host_ids: Vec<Uuid> = Vec::new();
        for entry in &entries {
            if !host_ids.contains(&entry.base.host_id) {
                host_ids.push(entry.base.host_id);
            }
        }

        IdentityResolution::from_matches(host_ids)
    }

    // The four lookups below fetch every matching row rather than asking `get_unique`, so an
    // ambiguous verdict can name the hosts behind it. The verdict still counts rows, as
    // `get_unique` did.

    async fn find_host_by_ip(&self, ip: &IpAddr, site_id: Uuid) -> IdentityResolution {
        let filter = StorableFilter::<IPAddress>::new_from_site_ids(&[site_id])
            .ip_address(*ip)
            .live();
        let Ok(rows) = self.ip_address_service.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };

        IdentityResolution::from_matches(rows.iter().map(|ip| ip.base.host_id))
    }

    async fn find_host_by_if_name(&self, name: &str, site_id: Uuid) -> IdentityResolution {
        let filter = StorableFilter::<Interface>::new_from_site_ids(&[site_id])
            .if_descr(name)
            .walked()
            .live();
        let Ok(rows) = self.interface_service.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };

        IdentityResolution::from_matches(rows.iter().map(|entry| entry.base.host_id))
    }

    async fn find_host_by_chassis_id(&self, chassis_id: &str, site_id: Uuid) -> IdentityResolution {
        let filter = StorableFilter::<Host>::new_from_site_ids(&[site_id])
            .chassis_id(chassis_id)
            .live();

        let Ok(rows) = self.host_storage.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };

        IdentityResolution::from_matches(rows.iter().map(|host| host.id))
    }

    async fn find_host_by_sys_name(&self, sys_name: &str, site_id: Uuid) -> IdentityResolution {
        let filter = StorableFilter::<Host>::new_from_site_ids(&[site_id])
            .sys_name(sys_name)
            .live();

        let Ok(rows) = self.host_storage.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };

        IdentityResolution::from_matches(rows.iter().map(|host| host.id))
    }

    async fn find_interface_by_mac(&self, mac: &str, host_id: Uuid) -> IdentityResolution {
        // Parse MAC string to MacAddress type
        let Ok(mac_addr) = mac.parse::<mac_address::MacAddress>() else {
            return IdentityResolution::NotFound;
        };

        // Every match, because `port_named_by_mac` has a decision to make once there is more than
        // one row, which SQL alone can't express.
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
            .mac_address(&mac_addr)
            .physical_if_types()
            .live();
        let Ok(candidates) = self.interface_service.get_all(filter).await else {
            return IdentityResolution::NotFound;
        };
        port_named_by_mac(&candidates)
    }

    async fn find_interface_by_name(&self, name: &str, host_id: Uuid) -> Option<Uuid> {
        // Try if_descr first (long name: "GigabitEthernet1/0/1")
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
            .if_descr(name)
            .live();
        if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
            return Some(entry.id);
        }
        // Try if_name (short name: "Gi1/0/1")
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
            .if_name(name)
            .live();
        if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
            return Some(entry.id);
        }
        // Try if_alias (the operator-assigned description). On Westermo WeOS the ifDescr carries
        // the media type in front of the name ("100-T eth9") while ifName and ifAlias both hold
        // the bare "eth9", so a neighbour advertising the bare name matches neither column above.
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
            .if_alias(name)
            .live();
        if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
            return Some(entry.id);
        }
        // Vendor quirk (MikroTik RouterOS): bridged ports advertise the port-ID as
        // "<bridge>/<port>" (e.g. "bridge-LAN/ether4-Center"), which never matches the
        // stored if_name/if_descr ("ether4-Center"). Retry with the segment after the
        // last '/' so port-level resolution still succeeds.
        if let Some((_, suffix)) = name.rsplit_once('/')
            && !suffix.is_empty()
        {
            let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
                .if_descr(suffix)
                .live();
            if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
                return Some(entry.id);
            }
            let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
                .if_name(suffix)
                .live();
            if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
                return Some(entry.id);
            }
            let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
                .if_alias(suffix)
                .live();
            if let Ok(Unique::One(entry)) = self.interface_service.get_unique(filter).await {
                return Some(entry.id);
            }
        }
        None
    }

    async fn find_interface_by_if_index(&self, if_index: i32, host_id: Uuid) -> Option<Uuid> {
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[host_id])
            .if_index(if_index)
            .live();
        let entry = self
            .interface_service
            .get_unique(filter)
            .await
            .ok()?
            .found()?;

        Some(entry.id)
    }

    async fn find_interface_by_ip(&self, ip: &IpAddr, host_id: Uuid) -> Option<Uuid> {
        // Find interface with this IP on the target host
        let filter = StorableFilter::<IPAddress>::new_from_host_ids(&[host_id])
            .ip_address(*ip)
            .live();
        let ip_address = self
            .ip_address_service
            .get_unique(filter)
            .await
            .ok()?
            .found()?;

        // Find Interface linked to this interface via ip_address_id FK
        let filter = StorableFilter::<Interface>::new_from_interface_id(&ip_address.id).live();
        let entry = self
            .interface_service
            .get_unique(filter)
            .await
            .ok()?
            .found()?;

        Some(entry.id)
    }
}

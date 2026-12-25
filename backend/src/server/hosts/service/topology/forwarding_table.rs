//! Unconfirmed hosts for MACs a switch learned on an access port that no host on the site holds.
//!
//! A device that answers nothing (an industrial switch, a printer behind a filter) is still seen
//! by the switch it is plugged into. Each such MAC becomes a host with
//! `source = Inferred { via: ForwardingTable }`: listed, drawn on its port and labelable, and
//! unconfirmed until a person confirms it or a scan reaches it.

use mac_address::MacAddress;

use super::*;
use crate::server::hosts::service::discovery::address_holder;
use crate::server::hosts::service::mac_identity::{self, MacQuality};
use crate::server::interfaces::r#impl::base::InterfaceBase;
use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
use crate::server::lldp::resolver::interfaces_by_host_mac;

/// One switch port's forwarding table, as far as minting is concerned.
pub(super) struct LearnedPort<'a> {
    pub interface_id: Uuid,
    pub macs: &'a [String],
    /// No LLDP/CDP evidence and no tagged VLANs: the port faces a device rather than another
    /// switch. A switch-to-switch link learns every MAC behind the far switch, so minting from it
    /// would put each of those devices on the wrong port.
    pub is_edge: bool,
    /// The table is a controller's list of the clients on this port or radio
    /// (`AttributeSource::is_client_port`). The controller names the port, so it is minted from
    /// whatever VLANs the port carries.
    pub client_list: bool,
}

/// The MACs to mint a host for, each with the port it was learned on.
///
/// A MAC qualifies when it is learned on an edge port or listed on a port by a controller, its
/// value can anchor a host ([`MacQuality::Strong`]), and no live row on the site carries it
/// (`known`, which includes the MACs of dismissed hosts, so a dismissal holds). A MAC on several
/// such ports is placed as `topology::service::fdb` places it: a controller's listing first, then
/// the port that learned the fewest MACs, the port closest to the device.
pub(super) fn mint_candidates(
    ports: &[LearnedPort<'_>],
    known: &HashSet<MacAddress>,
) -> Vec<(MacAddress, Uuid)> {
    let mut best: HashMap<MacAddress, (bool, usize, Uuid)> = HashMap::new();
    for port in ports.iter().filter(|p| p.is_edge || p.client_list) {
        for raw in port.macs {
            let Ok(mac) = raw.parse::<MacAddress>() else {
                continue;
            };
            if known.contains(&mac) || mac_identity::classify(&mac) != MacQuality::Strong {
                continue;
            }
            let candidate = (!port.client_list, port.macs.len(), port.interface_id);
            best.entry(mac)
                .and_modify(|current| *current = (*current).min(candidate))
                .or_insert(candidate);
        }
    }
    let mut candidates: Vec<(MacAddress, Uuid)> = best
        .into_iter()
        .map(|(mac, (_, _, interface_id))| (mac, interface_id))
        .collect();
    candidates.sort_by_key(|(mac, _)| mac.bytes());
    candidates
}

/// Which of a device's interfaces is the port behind a MAC a switch learned.
enum PortForMac<'a> {
    /// This interface, as it is stored.
    Stored(Uuid),
    /// This interface, which has no address link yet and is the one that holds the learned address
    /// ([`address_holder`]).
    TakesAddress(&'a Interface),
    /// Several ports share the MAC and nothing says which one the switch learned. The link ends on
    /// the device.
    Shared,
    /// None of them.
    Missing,
}

impl<'a> PortForMac<'a> {
    /// `carrying` is the device's interfaces with the learned MAC.
    fn among(carrying: &[&'a Interface], ip_address_id: Option<Uuid>) -> Self {
        match port_named_by_mac(carrying.iter().copied()) {
            IdentityResolution::Resolved(id) => carrying
                .iter()
                .find(|port| {
                    port.id == id
                        && ip_address_id.is_some()
                        && port.base.ip_address_id.is_none()
                        && address_holder(carrying) == Some(id)
                })
                .map_or(Self::Stored(id), |port| Self::TakesAddress(port)),
            IdentityResolution::Ambiguous(_) => Self::Shared,
            IdentityResolution::NotFound | IdentityResolution::NoStrategy => Self::Missing,
        }
    }
}

/// What [`HostService::record_port_for_mac`] did about a learned MAC.
enum RecordedPort {
    Created(Uuid),
    /// The device already had the port. It may have been given its address.
    Stored(Uuid),
    /// No port to link to: several share the MAC, or the device no longer has an address with it.
    Unplaced,
}

/// A device's port, and the switch port that learned it.
struct LearnedOn {
    switch_port: Uuid,
    host_id: Uuid,
    port: Uuid,
}

impl HostService {
    /// Mint an unconfirmed host for every MAC [`mint_candidates`] selects on this site.
    ///
    /// Runs before `resolve_fdb_links`, which then places each new host on its port the way it
    /// places any host. A host that cannot be created is one missing row, logged, not a failed
    /// pass.
    pub(super) async fn mint_forwarding_table_hosts(
        &self,
        site_id: Uuid,
        scan_time: DateTime<Utc>,
    ) -> Result<u32> {
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
            .await?;
        if !interfaces
            .iter()
            .any(|i| i.base.fdb_macs().is_some_and(|m| !m.is_empty()))
        {
            return Ok(0);
        }

        let with_neighbour_evidence: HashSet<Uuid> = self
            .interface_neighbor_service
            .candidates_for_site(site_id)
            .await?
            .into_iter()
            .map(|c| c.base.interface_id)
            .collect();

        // Every MAC a live row on the site already carries, on an address or an interface. A
        // dismissed host's rows stay live, which is what stops its MAC being minted again.
        let mut known: HashSet<MacAddress> = interfaces
            .iter()
            .filter_map(|i| i.base.mac_address.as_ref().map(|m| m.value().0))
            .collect();
        known.extend(
            self.ip_address_service
                .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&[site_id]).live())
                .await?
                .into_iter()
                .filter_map(|ip| ip.base.mac_address.map(|m| m.value().0)),
        );

        let ports: Vec<LearnedPort<'_>> = interfaces
            .iter()
            .filter_map(|i| {
                let macs = i.base.fdb_macs()?;
                Some(LearnedPort {
                    interface_id: i.id,
                    macs,
                    is_edge: !with_neighbour_evidence.contains(&i.id)
                        && i.base.vlan_ids.as_ref().is_none_or(|v| v.is_empty()),
                    client_list: i
                        .base
                        .fdb_macs
                        .as_ref()
                        .is_some_and(|fdb| fdb.source().is_client_port()),
                })
            })
            .collect();

        let candidates = mint_candidates(&ports, &known);
        if candidates.is_empty() {
            return Ok(0);
        }
        // Once for the whole batch rather than once per MAC, which queued each mint behind every
        // discovery write on the site.
        let dedup_guard = self.lock_host_dedup(site_id).await?;

        let mut minted = 0;
        for (mac, interface_id) in candidates {
            let mut host = Host::new(HostBase {
                site_id,
                source: EntitySource::Inferred {
                    via: InferredVia::ForwardingTable,
                },
                ..Default::default()
            });
            host.last_seen_at = scan_time;
            // The MAC is the device's only identity, so it rides on an interface: the tier
            // `select_matching_host_by_mac` matches when a scan later reaches the device.
            let interfaces = vec![Interface::new(InterfaceBase::known_only_by_mac(
                site_id,
                Uuid::nil(), // Server assigns.
                MacEvidence::new(MacEvidenceValue(mac), AttributeSource::ForwardingTable),
                AttributeSource::ForwardingTable,
            ))];

            match self
                .create_with_children_holding_dedup(
                    &dedup_guard,
                    host,
                    vec![],
                    vec![],
                    vec![],
                    interfaces,
                    vec![],
                    ConflictBehavior::Upsert,
                    AuthenticatedEntity::System,
                    None,
                    // A switch's table says nothing about the device's own ifTable.
                    false,
                    InterfaceDataComplete::none(),
                    &crate::server::ports::r#impl::coverage::PortCoverage::default(),
                )
                .await
            {
                Ok(_) => minted += 1,
                Err(e) => tracing::warn!(
                    site_id = %site_id,
                    %mac,
                    %interface_id,
                    error = %e,
                    "Could not mint a host for a MAC learned in a forwarding table"
                ),
            }
        }
        dedup_guard.release().await?;

        if minted > 0 {
            tracing::debug!(site_id = %site_id, minted, "Minted forwarding-table hosts");
        }
        Ok(minted)
    }

    /// A port on each known device a switch's forwarding table reaches without one: its MAC is on an
    /// address, and none of its interfaces holds that address.
    ///
    /// A MAC learned behind a switch port is a NIC on the device. When one of the device's
    /// interfaces already is that NIC ([`PortForMac`]), the link ends there.
    /// Otherwise the port is recorded: the MAC, the address it carries, and `ForwardingTable` as the
    /// source. This is the recoverable case GH #668 allows (evidence attached to a host that
    /// exists), not a host conjured from a third party's report. Uses the port
    /// `fdb::learned_hosts` places each MAC on, which is the port L2 draws the link from. Idempotent:
    /// a recorded port carries the MAC, so the next pass finds it.
    ///
    /// A port that already names the device with a host-level row (an earlier pass placed it there
    /// with no port to point at) is moved to that port, so the link is drawn port to port.
    pub(super) async fn mint_forwarding_table_ports(
        &self,
        site_id: Uuid,
        scan_time: DateTime<Utc>,
    ) -> Result<u32> {
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
            .await?;
        if !interfaces
            .iter()
            .any(|i| i.base.fdb_macs().is_some_and(|m| !m.is_empty()))
        {
            return Ok(0);
        }
        let ip_addresses = self
            .ip_address_service
            .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&[site_id]).live())
            .await?;
        let learned =
            crate::server::topology::service::fdb::learned_hosts(&interfaces, &ip_addresses);

        // Each port's rows, with who wrote them: only a row the forwarding table wrote is upgraded
        // to the port recorded below. A person's row is theirs to change, and replacing it is
        // refused, so the upgrade used to add a second, discovered row beside it.
        let mut host_rows: HashMap<Uuid, Vec<(Neighbor, AttributeSource)>> = HashMap::new();
        for row in self
            .interface_neighbor_service
            .resolved_for_site(site_id, None)
            .await?
        {
            host_rows
                .entry(row.interface_id)
                .or_default()
                .push((row.neighbor, row.source));
        }

        let interfaces_by_mac = interfaces_by_host_mac(&interfaces);
        let mut address_by_mac: HashMap<(Uuid, MacAddress), Uuid> = HashMap::new();
        for address in &ip_addresses {
            if let Some(mac) = mac_of(&address.base.mac_address) {
                address_by_mac
                    .entry((address.base.host_id, mac))
                    .or_insert(address.id);
            }
        }

        let mut ports: Vec<_> = learned.iter().collect();
        ports.sort_by_key(|(port_id, _)| **port_id);
        let mut placed: Vec<LearnedOn> = Vec::new();
        let mut to_record: Vec<(Uuid, Uuid, MacAddress)> = Vec::new();
        for (&port_id, devices) in ports {
            for device in devices.iter().filter(|d| d.interface_ids.is_empty()) {
                for mac in &device.macs {
                    let key = (device.host_id, *mac);
                    let carrying = interfaces_by_mac
                        .get(&key)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    match PortForMac::among(carrying, address_by_mac.get(&key).copied()) {
                        PortForMac::Stored(port) => placed.push(LearnedOn {
                            switch_port: port_id,
                            host_id: device.host_id,
                            port,
                        }),
                        PortForMac::Shared => {}
                        PortForMac::TakesAddress(_) | PortForMac::Missing => {
                            to_record.push((port_id, device.host_id, *mac));
                        }
                    }
                }
            }
        }

        let mut minted = 0;
        for batch in to_record.chunks(WRITES_PER_HOST_LOCK) {
            // A lock that can't be taken ends the recording: the next batch would wait as long
            // again. What is placed so far still gets its links, and the next scan records the rest.
            let dedup_guard = match self.lock_host_dedup(site_id).await {
                Ok(guard) => guard,
                Err(e) => {
                    tracing::warn!(%site_id, error = %e, "Stopped recording forwarding-table ports");
                    break;
                }
            };
            for &(switch_port, host_id, mac) in batch {
                let port = match self
                    .record_port_for_mac(site_id, host_id, mac, scan_time)
                    .await
                {
                    Ok(RecordedPort::Created(port)) => {
                        minted += 1;
                        port
                    }
                    Ok(RecordedPort::Stored(port)) => port,
                    Ok(RecordedPort::Unplaced) => continue,
                    Err(e) => {
                        tracing::warn!(
                            %site_id,
                            %host_id,
                            %mac,
                            error = %e,
                            "Could not record the port a forwarding table reached"
                        );
                        continue;
                    }
                };
                placed.push(LearnedOn {
                    switch_port,
                    host_id,
                    port,
                });
            }
            if let Err(e) = dedup_guard.release().await {
                tracing::warn!(%site_id, error = %e, "Could not release the host lock");
            }
        }

        let mut links: HashMap<Uuid, Vec<DesiredNeighbor>> = HashMap::new();
        for learned_on in placed {
            if let Some([(Neighbor::Host(host_id), source)]) =
                host_rows.get(&learned_on.switch_port).map(Vec::as_slice)
                && *host_id == learned_on.host_id
                && *source != AttributeSource::Manual
            {
                links.insert(
                    learned_on.switch_port,
                    vec![DesiredNeighbor {
                        neighbor: Neighbor::Interface(learned_on.port),
                        seen_at: Some(scan_time),
                        source: AttributeSource::ForwardingTable,
                    }],
                );
            }
        }
        self.interface_neighbor_service
            .reconcile_neighbors(site_id, &links, scan_time, None)
            .await?;

        if minted > 0 {
            tracing::debug!(site_id = %site_id, minted, "Recorded forwarding-table ports");
        }
        Ok(minted)
    }

    /// Record the port a forwarding table learned, or give a stored one its address.
    ///
    /// The caller holds the site's `HostDedup` lock. Decided again on the host's current ports and
    /// addresses: another write may have changed them after the pass loaded the site, or while the
    /// lock was given back between batches.
    async fn record_port_for_mac(
        &self,
        site_id: Uuid,
        host_id: Uuid,
        mac: MacAddress,
        scan_time: DateTime<Utc>,
    ) -> Result<RecordedPort> {
        let interfaces = self.interface_service.get_for_host(&host_id).await?;
        let carrying: Vec<&Interface> = interfaces
            .iter()
            .filter(|i| mac_of(&i.base.mac_address) == Some(mac))
            .collect();
        let ip_address_id = self
            .ip_address_service
            .get_for_host(&host_id)
            .await?
            .iter()
            .find(|address| mac_of(&address.base.mac_address) == Some(mac))
            .map(|address| address.id);
        match PortForMac::among(&carrying, ip_address_id) {
            PortForMac::Stored(id) => Ok(RecordedPort::Stored(id)),
            PortForMac::Shared => Ok(RecordedPort::Unplaced),
            PortForMac::TakesAddress(port) => {
                let mut port = port.clone();
                port.base.ip_address_id = ip_address_id;
                port.refresh_scan_timestamps(scan_time);
                self.interface_service
                    .update(
                        &mut port,
                        AuthenticatedEntity::System,
                        UpdateReason::InterfaceLinkedByMac,
                    )
                    .await?;
                Ok(RecordedPort::Stored(port.id))
            }
            PortForMac::Missing if ip_address_id.is_none() => Ok(RecordedPort::Unplaced),
            PortForMac::Missing => {
                let mut interface = Interface::new(InterfaceBase {
                    ip_address_id,
                    ..InterfaceBase::known_only_by_mac(
                        site_id,
                        host_id,
                        MacEvidence::new(MacEvidenceValue(mac), AttributeSource::ForwardingTable),
                        AttributeSource::ForwardingTable,
                    )
                });
                interface.refresh_scan_timestamps(scan_time);
                interface.originate_scan_timestamps(scan_time);
                let created = self
                    .interface_service
                    .create(interface, AuthenticatedEntity::System)
                    .await?;
                Ok(RecordedPort::Created(created.id))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = "00:80:63:12:ab:cd"; // Hirschmann OUI

    type TestPort = (Uuid, Vec<String>, bool, bool);

    fn port(macs: &[String], is_edge: bool) -> TestPort {
        (Uuid::new_v4(), macs.to_vec(), is_edge, false)
    }

    /// A port a controller listed `macs` on, carrying tagged VLANs (UniFi's default "All" profile),
    /// so it is not an edge port by the learned-table rule.
    fn client_list_port(macs: &[String]) -> TestPort {
        (Uuid::new_v4(), macs.to_vec(), false, true)
    }

    fn select(ports: &[TestPort], known: &HashSet<MacAddress>) -> Vec<(MacAddress, Uuid)> {
        let learned: Vec<LearnedPort<'_>> = ports
            .iter()
            .map(|(id, macs, is_edge, client_list)| LearnedPort {
                interface_id: *id,
                macs,
                is_edge: *is_edge,
                client_list: *client_list,
            })
            .collect();
        mint_candidates(&learned, known)
    }

    #[test]
    fn an_unknown_burned_in_mac_on_an_access_port_is_minted_on_that_port() {
        let access = port(&[DEVICE.to_string()], true);
        let picked = select(std::slice::from_ref(&access), &HashSet::new());
        assert_eq!(picked, vec![(DEVICE.parse().unwrap(), access.0)]);
    }

    #[test]
    fn a_mac_any_live_row_carries_is_not_minted_again() {
        let known = HashSet::from([DEVICE.parse::<MacAddress>().unwrap()]);
        assert!(select(&[port(&[DEVICE.to_string()], true)], &known).is_empty());
    }

    #[test]
    fn macs_learned_only_on_uplinks_and_trunks_are_not_minted() {
        assert!(select(&[port(&[DEVICE.to_string()], false)], &HashSet::new()).is_empty());
    }

    #[test]
    fn rotating_shared_and_group_macs_are_not_minted() {
        let unanchorable = [
            "aa:bb:cc:dd:ee:03", // locally administered
            "00:00:5e:00:01:0a", // VRRP
            "01:00:5e:00:00:01", // multicast
        ]
        .map(String::from);
        assert!(select(&[port(&unanchorable, true)], &HashSet::new()).is_empty());
    }

    #[test]
    fn a_mac_on_several_access_ports_is_minted_once_on_the_closest() {
        let crowded = port(&[DEVICE.to_string(), "00:80:63:00:00:01".to_string()], true);
        let direct = port(&[DEVICE.to_string()], true);
        let picked = select(&[crowded, direct.clone()], &HashSet::new());
        let device: MacAddress = DEVICE.parse().unwrap();
        assert_eq!(
            picked
                .iter()
                .filter(|(mac, _)| *mac == device)
                .collect::<Vec<_>>(),
            vec![&(device, direct.0)]
        );
    }

    /// A controller listing a client on a port that tags VLANs mints it there, and ahead of an
    /// upstream access port that learned fewer MACs.
    #[test]
    fn a_mac_a_controller_lists_on_a_tagged_port_is_minted_there_ahead_of_a_learned_port() {
        let listed = client_list_port(&[DEVICE.to_string(), "00:80:63:00:00:01".to_string()]);
        let learned = port(&[DEVICE.to_string()], true);
        let picked = select(&[learned, listed.clone()], &HashSet::new());
        let device: MacAddress = DEVICE.parse().unwrap();
        assert_eq!(
            picked.iter().find(|(mac, _)| *mac == device),
            Some(&(device, listed.0))
        );
    }
}

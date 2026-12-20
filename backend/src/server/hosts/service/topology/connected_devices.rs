//! What a port's last scan says against the devices a person set at the other end of its link.
//!
//! A person-set device is never confirmed or changed by a scan (the access point it usually is
//! answers nothing), so the scan's only evidence against it is the port it was set on: a port the
//! switch reports down, or a forwarding table that holds none of the device's MACs. One rule
//! (`InterfaceNeighbours::compute_manual_warnings`) serves both places it is shown: on the port's
//! row in the host editor, and as a warning on each run that scanned the port, which is what
//! raises it as an Issue when the device moves.

use super::*;
use crate::daemon::discovery::types::warnings::ConnectedDeviceNotSeen;
use crate::server::interface_neighbors::r#impl::base::{
    InterfaceNeighbours, ManualNeighbourWarningType, NeighbourProtocol,
};
use crate::server::interfaces::r#impl::base::IfOperStatus;
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::topology::service::fdb;
use crate::server::topology::types::edges::DiscoveryProtocol;

impl HostService {
    /// Fill `neighbours`' far-end rows for `interface`, and their protocols, from its site's live
    /// interfaces, addresses and rows: the links the topology draws on it that only the far
    /// device reports (`fdb::far_end_rows`).
    pub async fn compute_far_end_neighbours(
        &self,
        interface: &Interface,
        neighbours: &mut InterfaceNeighbours,
    ) -> Result<()> {
        let site = [interface.base.site_id];
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&site).live())
            .await?;
        let ip_addresses = self
            .ip_address_service
            .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&site).live())
            .await?;
        let rows = self
            .interface_neighbor_service
            .resolved_for_site(interface.base.site_id, None)
            .await?;
        let placement = fdb::learned_placement(&interfaces, &ip_addresses, &rows);
        let host_of: HashMap<Uuid, Uuid> =
            interfaces.iter().map(|i| (i.id, i.base.host_id)).collect();
        let far_end =
            fdb::far_end_rows(interface, &rows, &placement, |id| host_of.get(&id).copied());

        // A stored row's protocol follows the LLDP evidence on the port that stores it.
        let reporters: Vec<Uuid> = far_end
            .iter()
            .filter(|row| row.source != AttributeSource::ForwardingTable)
            .filter_map(|row| row.neighbor.interface_id())
            .collect();
        let candidates = self
            .interface_neighbor_service
            .candidates_for_interfaces(&reporters)
            .await?;
        neighbours
            .neighbour_protocols
            .extend(far_end.iter().map(|row| {
                let has_lldp = row
                    .neighbor
                    .interface_id()
                    .and_then(|id| candidates.get(&id))
                    .is_some_and(|c| c.iter().any(|c| c.base.evidence.has_lldp_data()));
                NeighbourProtocol {
                    neighbour_id: row.id,
                    protocol: DiscoveryProtocol::of_row(row.source, has_lldp),
                }
            }));
        neighbours.far_end_neighbours = far_end;
        Ok(())
    }

    /// Fill `neighbours`' warnings for its person-set rows from `interface`'s last scan: the MACs
    /// each far end carries, on its interfaces and its addresses, checked against the port.
    pub async fn compute_manual_neighbour_warnings(
        &self,
        interface: &Interface,
        neighbours: &mut InterfaceNeighbours,
    ) -> Result<()> {
        let far_hosts = self.far_hosts_of(&neighbours.neighbours).await?;
        let far_host_ids: Vec<Uuid> = far_hosts.values().copied().collect();

        let mut macs_of_host: HashMap<Uuid, Vec<String>> = HashMap::new();
        let mut mac_of_interface: HashMap<Uuid, String> = HashMap::new();
        for far in self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_host_ids(&far_host_ids).live())
            .await?
        {
            if let Some(mac) = &far.base.mac_address {
                let mac = mac.value().0.to_string();
                macs_of_host
                    .entry(far.base.host_id)
                    .or_default()
                    .push(mac.clone());
                mac_of_interface.insert(far.id, mac);
            }
        }
        for ip in self
            .ip_address_service
            .get_all(StorableFilter::<IPAddress>::new_from_host_ids(&far_host_ids).live())
            .await?
        {
            if let Some(mac) = &ip.base.mac_address {
                macs_of_host
                    .entry(ip.base.host_id)
                    .or_default()
                    .push(mac.value().0.to_string());
            }
        }

        neighbours.compute_manual_warnings(
            interface.base.oper_status == Some(IfOperStatus::Down),
            interface.base.fdb_macs(),
            |row| match row.neighbor {
                Neighbor::Interface(id) => mac_of_interface.get(&id).cloned().into_iter().collect(),
                Neighbor::Host(host_id) => macs_of_host.get(&host_id).cloned().unwrap_or_default(),
            },
            |row| far_hosts.get(&row.id).copied(),
        );
        Ok(())
    }

    /// A warning for each device a person set on a port this run scanned that the scan
    /// contradicts. Only ports the run read: a port no scan reached says nothing new.
    pub async fn connected_device_warnings(
        &self,
        site_id: Uuid,
        run_interface_ids: &HashSet<Uuid>,
    ) -> Result<Vec<DiscoveryWarning>> {
        // Every row of each port this run read, kept for the ports that have one a person set: the
        // discovered rows are what the person's entry is checked against.
        let mut manual_by_port: HashMap<Uuid, Vec<InterfaceNeighborRow>> = HashMap::new();
        for row in self
            .interface_neighbor_service
            .resolved_for_site(site_id, None)
            .await?
        {
            if run_interface_ids.contains(&row.interface_id) {
                manual_by_port
                    .entry(row.interface_id)
                    .or_default()
                    .push(row);
            }
        }
        manual_by_port.retain(|_, rows| rows.iter().any(|r| r.source == AttributeSource::Manual));
        if manual_by_port.is_empty() {
            return Ok(Vec::new());
        }

        let port_ids: Vec<Uuid> = manual_by_port.keys().copied().collect();
        let mut ports = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_entity_ids(&port_ids).live())
            .await?;
        ports.sort_by_key(|p| p.id);

        let mut warnings = Vec::new();
        for port in ports {
            let rows = manual_by_port.remove(&port.id).unwrap_or_default();
            let far_hosts = self.far_hosts_of(&rows).await?;
            let mut neighbours = InterfaceNeighbours {
                neighbours: rows,
                ..Default::default()
            };
            self.compute_manual_neighbour_warnings(&port, &mut neighbours)
                .await?;
            for warning in neighbours.manual_neighbour_warnings {
                let detail = ConnectedDeviceNotSeen {
                    host_id: Some(port.base.host_id),
                    if_descr: port.display_name(),
                    interface_id: Some(port.id),
                    remote_host_id: far_hosts.get(&warning.neighbour_id).copied(),
                };
                warnings.push(match warning.warning_type {
                    ManualNeighbourWarningType::PortDown => {
                        DiscoveryWarning::ConnectedDevicePortDown(detail)
                    }
                    ManualNeighbourWarningType::NotInForwardingTable => {
                        DiscoveryWarning::ConnectedDeviceNotLearned(detail)
                    }
                    ManualNeighbourWarningType::AlsoDiscovered => {
                        DiscoveryWarning::ConnectedDeviceDiscovered(detail)
                    }
                });
            }
        }
        Ok(warnings)
    }

    /// The device at the far end of each row, by row id. A row naming a port resolves through
    /// the port's host; one whose port is gone names none.
    async fn far_hosts_of(&self, rows: &[InterfaceNeighborRow]) -> Result<HashMap<Uuid, Uuid>> {
        let far_interface_ids: Vec<Uuid> = rows
            .iter()
            .filter_map(|row| row.neighbor.interface_id())
            .collect();
        let host_of_interface: HashMap<Uuid, Uuid> = if far_interface_ids.is_empty() {
            HashMap::new()
        } else {
            self.interface_service
                .get_all(StorableFilter::<Interface>::new_from_entity_ids(
                    &far_interface_ids,
                ))
                .await?
                .into_iter()
                .map(|i| (i.id, i.base.host_id))
                .collect()
        };
        Ok(rows
            .iter()
            .filter_map(|row| {
                let host = match row.neighbor {
                    Neighbor::Host(host_id) => Some(host_id),
                    Neighbor::Interface(id) => host_of_interface.get(&id).copied(),
                };
                host.map(|h| (row.id, h))
            })
            .collect())
    }
}

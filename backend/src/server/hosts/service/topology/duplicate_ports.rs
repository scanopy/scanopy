//! Ports stored twice, merged into one row.
//!
//! The forwarding-table pass used to record a port beside the row an LLDP neighbour's advertisement
//! had already made for it. Two rows with one MAC can't be told apart, so links ended on the device
//! and every later scan declined to match either row.

use super::*;
use crate::server::hosts::service::discovery::address_holder;

/// One stored row to merge into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PortMerge {
    pub duplicate: Uuid,
    pub kept: Uuid,
    /// Whether the kept row may take the duplicate's address link. Not when it is one of several
    /// interfaces sharing the MAC and another of them may hold the address.
    takes_address: bool,
}

/// The rows to merge, per host and MAC.
///
/// Only a row known only by its MAC is ever merged away, so ports the device lists itself (bond
/// members, VLAN interfaces, a switch repeating its chassis MAC) all stay. It goes into the port the
/// MAC names among the other rows. When it names none, the rows known only by their MAC still
/// describe one port between them, and the oldest stays.
fn plan_port_merges(interfaces: &[Interface]) -> Vec<PortMerge> {
    let mut by_mac: HashMap<(Uuid, MacAddress), Vec<&Interface>> = HashMap::new();
    for interface in interfaces {
        if let Some(mac) = mac_of(&interface.base.mac_address) {
            by_mac
                .entry((interface.base.host_id, mac))
                .or_default()
                .push(interface);
        }
    }

    let mut merges = Vec::new();
    for rows in by_mac.into_values().filter(|rows| rows.len() > 1) {
        let (mut mac_only, others): (Vec<&Interface>, Vec<&Interface>) =
            rows.into_iter().partition(|i| i.is_known_only_by_mac());
        mac_only.sort_by_key(|i| (i.created_at, i.id));

        let (kept, takes_address) = match port_named_by_mac(others.iter().copied()) {
            IdentityResolution::Resolved(port) => (port, address_holder(&others) == Some(port)),
            _ => match mac_only.first() {
                Some(oldest) => (oldest.id, true),
                None => continue,
            },
        };
        merges.extend(mac_only.iter().filter(|i| i.id != kept).map(|i| PortMerge {
            duplicate: i.id,
            kept,
            takes_address,
        }));
    }
    merges
}

impl HostService {
    /// Merge every port on the site that is stored twice, and return the merges made.
    ///
    /// Reads stored rows, not what a scan reported, so a device that is offline is merged too. A
    /// merge that fails is logged and left for the next scan.
    pub(super) async fn merge_duplicate_ports(&self, site_id: Uuid) -> Result<Vec<PortMerge>> {
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
            .await?;
        if plan_port_merges(&interfaces).is_empty() {
            return Ok(Vec::new());
        }

        // Planned again under the lock, because a discovery write may have changed these rows.
        let dedup_guard = self.lock_host_dedup(site_id).await?;
        let mut rows: HashMap<Uuid, Interface> = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
            .await?
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let planned = plan_port_merges(&rows.values().cloned().collect::<Vec<_>>());

        let mut merged = Vec::new();
        for merge in planned {
            match self.merge_duplicate_port(site_id, merge, &mut rows).await {
                Ok(()) => merged.push(merge),
                Err(e) => tracing::warn!(
                    %site_id,
                    duplicate = %merge.duplicate,
                    kept = %merge.kept,
                    error = %e,
                    "Could not merge a port stored twice"
                ),
            }
        }
        dedup_guard.release().await?;

        tracing::info!(%site_id, merged = merged.len(), "Merged ports stored twice");
        Ok(merged)
    }

    /// Everything naming the duplicate moves before it is deleted, so a merge cut short leaves both
    /// rows and the next scan finishes it.
    async fn merge_duplicate_port(
        &self,
        site_id: Uuid,
        merge: PortMerge,
        rows: &mut HashMap<Uuid, Interface>,
    ) -> Result<()> {
        let PortMerge {
            duplicate, kept, ..
        } = merge;
        let (Some(duplicate_row), Some(mut kept_row)) =
            (rows.get(&duplicate), rows.get(&kept).cloned())
        else {
            return Ok(());
        };
        kept_row.take_in(duplicate_row);
        if merge.takes_address && kept_row.base.ip_address_id.is_none() {
            kept_row.base.ip_address_id = duplicate_row.base.ip_address_id;
        }
        let kept_row = self
            .interface_service
            .update(
                &mut kept_row,
                AuthenticatedEntity::System,
                UpdateReason::InterfaceMergedFrom {
                    interface_id: duplicate,
                },
            )
            .await?;
        rows.insert(kept, kept_row);

        self.interface_neighbor_service
            .repoint_interface(site_id, duplicate, kept)
            .await?;
        self.repoint_virtualization_interface(&duplicate, kept, &AuthenticatedEntity::System)
            .await?;
        self.interface_service
            .delete(
                &duplicate,
                AuthenticatedEntity::System,
                DeletionReason::InterfaceMergedInto { interface_id: kept },
            )
            .await
    }
}

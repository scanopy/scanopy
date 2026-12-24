//! Ports stored twice, merged into one row.
//!
//! The forwarding-table pass used to record a port beside the row an LLDP neighbour's advertisement
//! had already made for it. Two rows with one MAC can't be told apart, so links ended on the device
//! and every later scan declined to match either row.

use super::*;
use crate::server::hosts::service::discovery::address_holder;
use crate::server::lldp::resolver::row_known_by_mac;

/// Merges made before the site's host lock is given back. A merge takes about a dozen queries, and
/// a host submission waits at most [`DEFAULT_LOCK_TIMEOUT`] for the lock.
///
/// [`DEFAULT_LOCK_TIMEOUT`]: crate::server::shared::storage::lock::DEFAULT_LOCK_TIMEOUT
const MERGES_PER_LOCK: usize = 25;

/// One stored row to merge into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PortMerge {
    host_id: Uuid,
    pub duplicate: Uuid,
    pub kept: Uuid,
    /// Whether the kept row may take the duplicate's address link. Not when it is one of several
    /// interfaces sharing the MAC and another of them may hold the address.
    takes_address: bool,
}

/// The rows to merge, per host and MAC.
///
/// Only a row known only by its MAC is ever merged away, so ports the device lists itself (bond
/// members, VLAN interfaces, a switch repeating its chassis MAC) all stay. It goes into the row
/// [`row_known_by_mac`] picks, the one a new reading of the same MAC would update.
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
    for ((host_id, _), rows) in by_mac.into_iter().filter(|(_, rows)| rows.len() > 1) {
        let Some(kept) = row_known_by_mac(&rows) else {
            continue;
        };
        let (mac_only, listed): (Vec<&Interface>, Vec<&Interface>) =
            rows.into_iter().partition(|i| i.is_known_only_by_mac());
        let takes_address = kept.is_known_only_by_mac() || address_holder(&listed) == Some(kept.id);
        merges.extend(
            mac_only
                .iter()
                .filter(|i| i.id != kept.id)
                .map(|i| PortMerge {
                    host_id,
                    duplicate: i.id,
                    kept: kept.id,
                    takes_address,
                }),
        );
    }
    merges
}

impl HostService {
    /// Merge every port on the site that is stored twice, and return the merges made.
    ///
    /// Reads stored rows, not what a scan reported, so a device that is offline is merged too. A
    /// merge that fails is logged and left for the next scan.
    pub(super) async fn merge_duplicate_ports(&self, site_id: Uuid) -> Result<Vec<PortMerge>> {
        let mut tried: HashSet<Uuid> = HashSet::new();
        let mut merged = Vec::new();
        loop {
            let interfaces = self
                .interface_service
                .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
                .await?;
            let batch: Vec<PortMerge> = plan_port_merges(&interfaces)
                .into_iter()
                .filter(|merge| !tried.contains(&merge.duplicate))
                .take(MERGES_PER_LOCK)
                .collect();
            if batch.is_empty() {
                break;
            }

            // The merges already made are the caller's to stamp, so a lock that can't be taken ends the
            // run and keeps them. The next scan merges the rest.
            let dedup_guard = match self.lock_host_dedup(site_id).await {
                Ok(guard) => guard,
                Err(e) => {
                    tracing::warn!(
                        %site_id,
                        merged = merged.len(),
                        error = %e,
                        "Stopped merging ports stored twice"
                    );
                    break;
                }
            };
            for merge in batch {
                tried.insert(merge.duplicate);
                match self.merge_duplicate_port(site_id, merge).await {
                    Ok(done) => merged.extend(done),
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
        }

        if !merged.is_empty() {
            tracing::info!(%site_id, merged = merged.len(), "Merged ports stored twice");
        }
        Ok(merged)
    }

    /// Merge `planned.duplicate`, and return the merge made. `None` when the host's rows no longer
    /// call for one.
    ///
    /// Decided again on the host's current rows: a discovery write may have changed them before the
    /// lock was taken, and a person's edit doesn't wait for the lock.
    ///
    /// Everything naming the duplicate moves before it is deleted, so a merge cut short leaves both
    /// rows and the next scan finishes it.
    async fn merge_duplicate_port(
        &self,
        site_id: Uuid,
        planned: PortMerge,
    ) -> Result<Option<PortMerge>> {
        let rows = self
            .interface_service
            .get_for_host(&planned.host_id)
            .await?;
        let Some(merge) = plan_port_merges(&rows)
            .into_iter()
            .find(|merge| merge.duplicate == planned.duplicate)
        else {
            return Ok(None);
        };
        let PortMerge {
            duplicate, kept, ..
        } = merge;
        let row = |id: Uuid| rows.iter().find(|row| row.id == id);
        let (Some(duplicate_row), Some(mut kept_row)) = (row(duplicate), row(kept).cloned()) else {
            return Ok(None);
        };
        kept_row.take_in(duplicate_row);
        if merge.takes_address && kept_row.base.ip_address_id.is_none() {
            kept_row.base.ip_address_id = duplicate_row.base.ip_address_id;
        }
        self.interface_service
            .update(
                &mut kept_row,
                AuthenticatedEntity::System,
                UpdateReason::InterfaceMergedFrom {
                    interface_id: duplicate,
                },
            )
            .await?;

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
            .await?;
        Ok(Some(merge))
    }
}

//! Read/write paths for the three GH #701 tables.
//!
//! No `CrudService` here — it requires `Entity` (`shared/services/traits.rs`),
//! which these tables deliberately don't implement (see `impl/base.rs`'s module docs). Each
//! table is a `GenericPostgresStorage<T>` from `StorageFactory`, which gives relation-keyed reads and
//! the replace-all write the disposable candidates table needs; this service hand-writes the
//! natural-key reconciliation the two resolved tables need — the same shape as
//! `Interface::create_or_update_from_discovery`, at per-adjacency-row granularity instead of
//! per-interface.

use crate::server::shared::relations as R;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

use crate::server::{
    interface_neighbors::r#impl::base::{
        InterfaceNeighborCandidate, InterfaceNeighborCandidateBase, InterfaceNeighborEvidence,
        InterfaceNeighborHost, InterfaceNeighborHostBase, InterfaceNeighborInterface,
        InterfaceNeighborInterfaceBase, InterfaceNeighborRow, Neighbor,
    },
    interfaces::r#impl::base::InterfaceDataComplete,
    shared::attribution::AttributeSource,
    shared::storage::{filter::StorableFilter, generic::GenericPostgresStorage, traits::Storage},
};

/// One adjacency a resolution pass concluded for an interface: the far end, when a scan last saw
/// the evidence for it, and which evidence it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesiredNeighbor {
    pub neighbor: Neighbor,
    pub seen_at: Option<DateTime<Utc>>,
    pub source: AttributeSource,
}

pub struct InterfaceNeighborService {
    candidates: Arc<GenericPostgresStorage<InterfaceNeighborCandidate>>,
    resolved_interfaces: Arc<GenericPostgresStorage<InterfaceNeighborInterface>>,
    resolved_hosts: Arc<GenericPostgresStorage<InterfaceNeighborHost>>,
}

impl InterfaceNeighborService {
    pub fn new(
        candidates: Arc<GenericPostgresStorage<InterfaceNeighborCandidate>>,
        resolved_interfaces: Arc<GenericPostgresStorage<InterfaceNeighborInterface>>,
        resolved_hosts: Arc<GenericPostgresStorage<InterfaceNeighborHost>>,
    ) -> Self {
        Self {
            candidates,
            resolved_interfaces,
            resolved_hosts,
        }
    }

    // ========================================================================
    // Candidates — resolution's input
    // ========================================================================

    pub async fn candidates_for_interface(
        &self,
        interface_id: &Uuid,
    ) -> Result<Vec<InterfaceNeighborCandidate>> {
        self.candidates
            .get_for(&R::NEIGHBOR_CANDIDATE_INTERFACE.at(*interface_id))
            .await
    }

    /// Every candidate in the site, in one query — for callers (topology's protocol-label
    /// derivation) that need the raw evidence rather than the resolved outcome.
    pub async fn candidates_for_site(
        &self,
        site_id: Uuid,
    ) -> Result<Vec<InterfaceNeighborCandidate>> {
        let filter = StorableFilter::<InterfaceNeighborCandidate>::new_from_site_ids(&[site_id]);
        self.candidates.get_all(filter).await
    }

    pub async fn candidates_for_interfaces(
        &self,
        interface_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<InterfaceNeighborCandidate>>> {
        self.candidates
            .get_for_many(&R::NEIGHBOR_CANDIDATE_INTERFACE, interface_ids)
            .await
    }

    /// Replace an interface's candidate rows with what this scan submitted.
    ///
    /// A row present in `incoming` has already passed the daemon's own per-row validation — a
    /// malformed LLDP/CDP record (missing chassis id, wrong ASN.1 type, a key no chassis column
    /// ever listed) is dropped at the source before it can become evidence at all (see
    /// `query_lldp_neighbors_for`) — so it is trusted outright here regardless of `collected`.
    /// `collected` being false for the walk as a whole no longer vetoes a row that already proved
    /// itself individually; earlier it did, which is what let one malformed row on one port veto
    /// every other interface's good row on the same device.
    ///
    /// `collected` still answers the one thing a validated row can't: what about a group this
    /// interface reported *nothing* for this scan? That silence is ambiguous — the neighbour
    /// could be gone, or the walk just never reached it — so a stored row of that shape is carried
    /// forward unchanged, `created_at` included, the same way `Interface::preserve_uncollected_data`
    /// guarded the scalar fields these candidates replaced. Scoped per interface, not per host: an
    /// interface that *did* submit fresh evidence for a group this scan has already answered the
    /// question for itself, and carrying forward stale history for it too would plant a
    /// duplicate, possibly conflicting neighbour beside the fresh one.
    pub async fn replace_candidates_from_discovery(
        &self,
        site_id: Uuid,
        interface_id: Uuid,
        incoming: Vec<InterfaceNeighborEvidence>,
        collected: InterfaceDataComplete,
    ) -> Result<()> {
        // Freshly submitted this scan: brand-new rows, `created_at` = now. `created_at` is what
        // the resolution ladder's `evidence_current` check reads (candidates carry no other
        // per-row freshness column, and are replaced wholesale rather than diffed) — so a row's
        // `created_at` must mean "last confirmed by a scan", not "last written to storage".
        let mut rows: Vec<InterfaceNeighborCandidate> = incoming
            .into_iter()
            .map(|evidence| {
                InterfaceNeighborCandidate::new(InterfaceNeighborCandidateBase::new(
                    site_id,
                    interface_id,
                    evidence,
                ))
            })
            .collect();

        // A group this scan did not finish reading, for an interface that got no fresh row of
        // that shape either: carry the *existing* rows of that shape forward unchanged,
        // `created_at` included — a walk cut short must not look like fresh evidence, or a link
        // whose neighbour walk has been failing for a month would read as just-confirmed on every
        // scan. Skipped entirely for a group this interface *did* submit fresh evidence for, so a
        // recovering port never gets its fresh neighbour joined by a stale one.
        if !collected.lldp || !collected.cdp {
            let fresh_has_lldp = rows.iter().any(|r| r.base.evidence.has_lldp_data());
            let fresh_has_cdp = rows.iter().any(|r| r.base.evidence.has_cdp_data());
            for candidate in self.candidates_for_interface(&interface_id).await? {
                let evidence = &candidate.base.evidence;
                let keep_lldp = !collected.lldp && !fresh_has_lldp && evidence.has_lldp_data();
                let keep_cdp = !collected.cdp && !fresh_has_cdp && evidence.has_cdp_data();
                if keep_lldp || keep_cdp {
                    rows.push(candidate);
                }
            }
        }

        self.candidates
            .replace_for(&R::NEIGHBOR_CANDIDATE_INTERFACE.at(interface_id), &rows)
            .await?;
        Ok(())
    }

    // ========================================================================
    // Resolved reads — the merged read model
    // ========================================================================

    pub async fn resolved_for_interface(
        &self,
        interface_id: &Uuid,
    ) -> Result<Vec<InterfaceNeighborRow>> {
        let interfaces = self
            .resolved_interfaces
            .get_for(&R::NEIGHBOR_INTERFACE_LOCAL.at(*interface_id))
            .await?;
        let hosts = self
            .resolved_hosts
            .get_for(&R::NEIGHBOR_HOST_LOCAL.at(*interface_id))
            .await?;
        Ok(interfaces
            .iter()
            .map(InterfaceNeighborRow::from)
            .chain(hosts.iter().map(InterfaceNeighborRow::from))
            .collect())
    }

    pub async fn resolved_for_interfaces(
        &self,
        interface_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<InterfaceNeighborRow>>> {
        if interface_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let interfaces = self
            .resolved_interfaces
            .get_for_many(&R::NEIGHBOR_INTERFACE_LOCAL, interface_ids)
            .await?;
        let hosts = self
            .resolved_hosts
            .get_for_many(&R::NEIGHBOR_HOST_LOCAL, interface_ids)
            .await?;

        let mut result: HashMap<Uuid, Vec<InterfaceNeighborRow>> = HashMap::new();
        for (id, rows) in &interfaces {
            result
                .entry(*id)
                .or_default()
                .extend(rows.iter().map(InterfaceNeighborRow::from));
        }
        for (id, rows) in &hosts {
            result
                .entry(*id)
                .or_default()
                .extend(rows.iter().map(InterfaceNeighborRow::from));
        }
        Ok(result)
    }

    /// Every resolved adjacency in a site, pinned the same way `interfaces` is — for
    /// `TopologyContext`, which needs the whole site's merged read model rather than one
    /// interface's. `snapshot_id = None` reads live rows; `Some(id)` reads the closed copies
    /// stamped at that snapshot — the same `apply_snapshot` convention `TopologyService::
    /// get_topology_data` already uses for every other entity type.
    pub async fn resolved_for_site(
        &self,
        site_id: Uuid,
        snapshot_id: Option<Uuid>,
    ) -> Result<Vec<InterfaceNeighborRow>> {
        self.resolved_for_sites(&[site_id], snapshot_id).await
    }

    /// Every resolved adjacency in any of `site_ids`, in two reads however many sites there are.
    pub async fn resolved_for_sites(
        &self,
        site_ids: &[Uuid],
        snapshot_id: Option<Uuid>,
    ) -> Result<Vec<InterfaceNeighborRow>> {
        if site_ids.is_empty() {
            return Ok(Vec::new());
        }
        let base_interfaces_filter =
            StorableFilter::<InterfaceNeighborInterface>::new_from_site_ids(site_ids);
        let base_hosts_filter =
            StorableFilter::<InterfaceNeighborHost>::new_from_site_ids(site_ids);
        let (interfaces_filter, hosts_filter) = match snapshot_id {
            None => (base_interfaces_filter.live(), base_hosts_filter.live()),
            Some(id) => (
                base_interfaces_filter.snapshot_id(&id),
                base_hosts_filter.snapshot_id(&id),
            ),
        };

        let interfaces = self.resolved_interfaces.get_all(interfaces_filter).await?;
        let hosts = self.resolved_hosts.get_all(hosts_filter).await?;

        Ok(interfaces
            .iter()
            .map(InterfaceNeighborRow::from)
            .chain(hosts.iter().map(InterfaceNeighborRow::from))
            .collect())
    }

    // ========================================================================
    // Resolution write path — natural-key reconciliation
    // ========================================================================

    /// Reconcile one local interface's resolved adjacency set against what one resolution pass
    /// concluded. See [`Self::reconcile_neighbors`].
    pub async fn reconcile_interface_neighbors(
        &self,
        site_id: Uuid,
        interface_id: Uuid,
        desired: &[DesiredNeighbor],
        scan_time: DateTime<Utc>,
        discovery_id: Option<Uuid>,
    ) -> Result<()> {
        self.reconcile_neighbors(
            site_id,
            &HashMap::from([(interface_id, desired.to_vec())]),
            scan_time,
            discovery_id,
        )
        .await
    }

    /// Reconcile the resolved adjacency sets of several local interfaces, keyed by interface,
    /// against what one resolution pass concluded. Reads both link tables once and writes
    /// in one transaction, so a write that fails leaves every link as it was.
    ///
    /// Each value is every neighbour this pass resolved for that interface: the reciprocal tier
    /// and the chassis/CDP ladder have already run and already deduped by remote host, so this is
    /// purely a diff-and-write against storage. A row its interface's set does not name is deleted
    /// outright: ordinary discovery writes retire what stopped being true the same way
    /// `create.rs`'s end-of-scan interface prune does (a hard `delete`, not a soft SCD2 close) — closed
    /// historical copies exist only where a taken `Snapshot`'s close-and-clone produced them
    /// (`SnapshotService::run_close_and_clone`), which is a different, coarser-grained mechanism
    /// than a per-scan reconcile. A row whose `neighbor_seen_at` is unchanged is left untouched
    /// entirely — the per-candidate analogue of `persist_neighbor`'s write-only-on-change guard,
    /// which is what keeps a stable network from paying an SCD2-adjacent write per link per scan.
    ///
    /// A `Manual` row is a person's statement, not this pass's conclusion: it is never deleted or
    /// rewritten here, whether or not its interface's set names it. A pass that resolves the same
    /// pair leaves the row as the person set it.
    pub async fn reconcile_neighbors(
        &self,
        site_id: Uuid,
        desired: &HashMap<Uuid, Vec<DesiredNeighbor>>,
        scan_time: DateTime<Utc>,
        discovery_id: Option<Uuid>,
    ) -> Result<()> {
        let interface_ids: Vec<Uuid> = desired.keys().copied().collect();
        let stored_interfaces = self
            .resolved_interfaces
            .get_for_many(&R::NEIGHBOR_INTERFACE_LOCAL, &interface_ids)
            .await?;
        let stored_hosts = self
            .resolved_hosts
            .get_for_many(&R::NEIGHBOR_HOST_LOCAL, &interface_ids)
            .await?;

        let mut stale_interfaces: Vec<Uuid> = Vec::new();
        let mut stale_hosts: Vec<Uuid> = Vec::new();
        let mut updated_interfaces: Vec<InterfaceNeighborInterface> = Vec::new();
        let mut updated_hosts: Vec<InterfaceNeighborHost> = Vec::new();
        let mut created_interfaces: Vec<InterfaceNeighborInterface> = Vec::new();
        let mut created_hosts: Vec<InterfaceNeighborHost> = Vec::new();

        for (&interface_id, desired) in desired {
            let existing_interfaces = stored_interfaces
                .get(&interface_id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let existing_hosts = stored_hosts
                .get(&interface_id)
                .map(Vec::as_slice)
                .unwrap_or_default();

            stale_interfaces.extend(
                existing_interfaces
                    .iter()
                    .filter(|row| {
                        row.base.source != AttributeSource::Manual
                            && !desired.iter().any(|d| {
                                d.neighbor.interface_id() == Some(row.base.neighbor_interface_id)
                            })
                    })
                    .map(|row| row.id),
            );
            stale_hosts.extend(
                existing_hosts
                    .iter()
                    .filter(|row| {
                        row.base.source != AttributeSource::Manual
                            && !desired.iter().any(
                                |d| matches!(d.neighbor, Neighbor::Host(id) if id == row.base.neighbor_host_id),
                            )
                    })
                    .map(|row| row.id),
            );

            for DesiredNeighbor {
                neighbor,
                seen_at,
                source,
            } in desired
            {
                match neighbor {
                    Neighbor::Interface(neighbor_interface_id) => {
                        let existing = existing_interfaces
                            .iter()
                            .find(|r| r.base.neighbor_interface_id == *neighbor_interface_id);
                        match existing {
                            Some(existing) if existing.base.source == AttributeSource::Manual => {}
                            Some(existing)
                                if existing.base.neighbor_seen_at == *seen_at
                                    && existing.base.source == *source =>
                            {
                                // Unchanged: no write, matching `persist_neighbor`'s no-op branch.
                            }
                            Some(existing) => {
                                let mut updated = existing.clone();
                                updated.base.neighbor_seen_at = *seen_at;
                                updated.base.source = *source;
                                updated.refresh_scan_timestamps(scan_time);
                                if let Some(id) = discovery_id {
                                    updated.last_discovery_id = Some(id);
                                }
                                updated_interfaces.push(updated);
                            }
                            None => {
                                let mut created = InterfaceNeighborInterface::new(
                                    InterfaceNeighborInterfaceBase {
                                        site_id,
                                        interface_id,
                                        neighbor_interface_id: *neighbor_interface_id,
                                        neighbor_seen_at: *seen_at,
                                        source: *source,
                                    },
                                );
                                created.originate_scan_timestamps(scan_time);
                                created.last_seen_at = scan_time;
                                created.first_discovery_id = discovery_id;
                                created.last_discovery_id = discovery_id;
                                created_interfaces.push(created);
                            }
                        }
                    }
                    Neighbor::Host(neighbor_host_id) => {
                        let existing = existing_hosts
                            .iter()
                            .find(|r| r.base.neighbor_host_id == *neighbor_host_id);
                        match existing {
                            Some(existing) if existing.base.source == AttributeSource::Manual => {}
                            Some(existing)
                                if existing.base.neighbor_seen_at == *seen_at
                                    && existing.base.source == *source => {}
                            Some(existing) => {
                                let mut updated = existing.clone();
                                updated.base.neighbor_seen_at = *seen_at;
                                updated.base.source = *source;
                                updated.refresh_scan_timestamps(scan_time);
                                if let Some(id) = discovery_id {
                                    updated.last_discovery_id = Some(id);
                                }
                                updated_hosts.push(updated);
                            }
                            None => {
                                let mut created =
                                    InterfaceNeighborHost::new(InterfaceNeighborHostBase {
                                        site_id,
                                        interface_id,
                                        neighbor_host_id: *neighbor_host_id,
                                        neighbor_seen_at: *seen_at,
                                        source: *source,
                                    });
                                created.originate_scan_timestamps(scan_time);
                                created.last_seen_at = scan_time;
                                created.first_discovery_id = discovery_id;
                                created.last_discovery_id = discovery_id;
                                created_hosts.push(created);
                            }
                        }
                    }
                }
            }
        }

        type Ports = GenericPostgresStorage<InterfaceNeighborInterface>;
        type Hosts = GenericPostgresStorage<InterfaceNeighborHost>;
        if stale_interfaces.is_empty()
            && stale_hosts.is_empty()
            && updated_interfaces.is_empty()
            && updated_hosts.is_empty()
            && created_interfaces.is_empty()
            && created_hosts.is_empty()
        {
            return Ok(());
        }
        // One transaction, so a link that can't be written (its port was deleted meanwhile, or a
        // person set the same one) never leaves the links it would have replaced deleted.
        let mut tx = self
            .resolved_interfaces
            .begin_multi_table_transaction()
            .await?;
        if !stale_interfaces.is_empty() {
            let stale = StorableFilter::new_from_entity_ids(&stale_interfaces);
            Ports::delete_by_filter_in_tx(stale, &mut tx).await?;
        }
        if !stale_hosts.is_empty() {
            let stale = StorableFilter::new_from_entity_ids(&stale_hosts);
            Hosts::delete_by_filter_in_tx(stale, &mut tx).await?;
        }
        Ports::update_many_in_tx(&updated_interfaces, &mut tx).await?;
        Hosts::update_many_in_tx(&updated_hosts, &mut tx).await?;
        Ports::create_many_in_tx(&created_interfaces, &mut tx).await?;
        Hosts::create_many_in_tx(&created_hosts, &mut tx).await?;
        tx.commit().await?;

        Ok(())
    }

    // ========================================================================
    // Person-stated adjacencies
    // ========================================================================

    /// Record that a person set `neighbor` as the device at the other end of `interface_id`'s
    /// link. A row resolution already wrote for the same pair becomes the person's: from then on
    /// resolution leaves it alone.
    pub async fn set_manual_neighbor(
        &self,
        site_id: Uuid,
        interface_id: Uuid,
        neighbor: Neighbor,
        now: DateTime<Utc>,
    ) -> Result<InterfaceNeighborRow> {
        match neighbor {
            Neighbor::Interface(neighbor_interface_id) => {
                let existing = self
                    .resolved_interfaces
                    .get_for(&R::NEIGHBOR_INTERFACE_LOCAL.at(interface_id))
                    .await?
                    .into_iter()
                    .find(|r| r.base.neighbor_interface_id == neighbor_interface_id);
                let row = match existing {
                    Some(mut row) => {
                        row.base.source = AttributeSource::Manual;
                        row.updated_at = now;
                        self.resolved_interfaces.update(&mut row).await?;
                        row
                    }
                    None => {
                        let mut row =
                            InterfaceNeighborInterface::new(InterfaceNeighborInterfaceBase {
                                site_id,
                                interface_id,
                                neighbor_interface_id,
                                neighbor_seen_at: None,
                                source: AttributeSource::Manual,
                            });
                        row.originate_scan_timestamps(now);
                        self.resolved_interfaces.create(&row).await?;
                        row
                    }
                };
                Ok(InterfaceNeighborRow::from(&row))
            }
            Neighbor::Host(neighbor_host_id) => {
                let existing = self
                    .resolved_hosts
                    .get_for(&R::NEIGHBOR_HOST_LOCAL.at(interface_id))
                    .await?
                    .into_iter()
                    .find(|r| r.base.neighbor_host_id == neighbor_host_id);
                let row = match existing {
                    Some(mut row) => {
                        row.base.source = AttributeSource::Manual;
                        row.updated_at = now;
                        self.resolved_hosts.update(&mut row).await?;
                        row
                    }
                    None => {
                        let mut row = InterfaceNeighborHost::new(InterfaceNeighborHostBase {
                            site_id,
                            interface_id,
                            neighbor_host_id,
                            neighbor_seen_at: None,
                            source: AttributeSource::Manual,
                        });
                        row.originate_scan_timestamps(now);
                        self.resolved_hosts.create(&row).await?;
                        row
                    }
                };
                Ok(InterfaceNeighborRow::from(&row))
            }
        }
    }

    /// Delete the person-stated adjacency `row_id` on `interface_id`. Returns false when no such
    /// row exists, or when it was resolved from discovery, which a person cannot delete: the next
    /// scan would write it back.
    pub async fn remove_manual_neighbor(&self, interface_id: Uuid, row_id: Uuid) -> Result<bool> {
        for row in self
            .resolved_interfaces
            .get_for(&R::NEIGHBOR_INTERFACE_LOCAL.at(interface_id))
            .await?
        {
            if row.id == row_id && row.base.source == AttributeSource::Manual {
                self.resolved_interfaces.delete(&row.id).await?;
                return Ok(true);
            }
        }
        for row in self
            .resolved_hosts
            .get_for(&R::NEIGHBOR_HOST_LOCAL.at(interface_id))
            .await?
        {
            if row.id == row_id && row.base.source == AttributeSource::Manual {
                self.resolved_hosts.delete(&row.id).await?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Every candidate row with no matching row in either resolved table — the multi-row
    /// replacement for the old `unresolved_lldp_port_in_site` filter, which compared a single
    /// scalar `neighbor_interface_id`/`neighbor_host_id` against `NULL`. Used by the admin/debug
    /// unresolved-evidence view.
    pub async fn unresolved_candidates_for_site(
        &self,
        site_id: Uuid,
    ) -> Result<Vec<InterfaceNeighborCandidate>> {
        let filter = StorableFilter::<InterfaceNeighborCandidate>::new_from_site_ids(&[site_id]);
        let candidates = self.candidates.get_all(filter).await?;
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let interface_ids: Vec<Uuid> = candidates
            .iter()
            .map(|c| c.base.interface_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let resolved = self.resolved_for_interfaces(&interface_ids).await?;

        Ok(candidates
            .into_iter()
            .filter(|c| {
                resolved
                    .get(&c.base.interface_id)
                    .is_none_or(|rows| rows.is_empty())
            })
            .collect())
    }

    // ========================================================================
    // Host merge — carrying adjacencies onto the surviving records
    // ========================================================================

    /// Move one end of `links` to the port `to`. A link `to` already has (`held`) stays, and keeps a
    /// person's statement the moved one carried.
    async fn move_port_links(
        &self,
        links: Vec<InterfaceNeighborInterface>,
        held: &[InterfaceNeighborInterface],
        to: Uuid,
        moved_end: fn(&mut InterfaceNeighborInterfaceBase) -> &mut Uuid,
        other_end: fn(&InterfaceNeighborInterfaceBase) -> Uuid,
    ) -> Result<()> {
        for mut row in links {
            let other = other_end(&row.base);
            *moved_end(&mut row.base) = to;
            let survivor = held.iter().find(|h| other_end(&h.base) == other);
            if other != to && survivor.is_none() {
                self.resolved_interfaces.update(&mut row).await?;
                continue;
            }
            if let Some(survivor) = survivor
                && row.base.source == AttributeSource::Manual
                && survivor.base.source != AttributeSource::Manual
            {
                let mut survivor = survivor.clone();
                survivor.base.source = AttributeSource::Manual;
                self.resolved_interfaces.update(&mut survivor).await?;
            }
            self.resolved_interfaces.delete(&row.id).await?;
        }
        Ok(())
    }

    /// Move every resolved adjacency of interface `from` onto interface `to`, on either end, with
    /// the neighbour evidence `from` heard.
    ///
    /// For a merge that maps one interface onto another: two hosts' matching interfaces, or two
    /// rows for one port. A row the move would duplicate (the survivor already has that adjacency)
    /// or turn into a self-loop is deleted instead, since the natural keys are unique among live
    /// rows. A person's statement on a deleted duplicate moves to the row that stays.
    pub async fn repoint_interface(&self, site_id: Uuid, from: Uuid, to: Uuid) -> Result<()> {
        let to_interfaces = self
            .resolved_interfaces
            .get_for(&R::NEIGHBOR_INTERFACE_LOCAL.at(to))
            .await?;
        let from_interfaces = self
            .resolved_interfaces
            .get_for(&R::NEIGHBOR_INTERFACE_LOCAL.at(from))
            .await?;
        self.move_port_links(
            from_interfaces,
            &to_interfaces,
            to,
            |link| &mut link.interface_id,
            |link| link.neighbor_interface_id,
        )
        .await?;

        let pointing_at_from = self
            .resolved_interfaces
            .get_all(
                StorableFilter::<InterfaceNeighborInterface>::new_from_site_ids(&[site_id])
                    .neighbor_interface_id(&from)
                    .live(),
            )
            .await?;
        let pointing_at_to = self
            .resolved_interfaces
            .get_all(
                StorableFilter::<InterfaceNeighborInterface>::new_from_site_ids(&[site_id])
                    .neighbor_interface_id(&to)
                    .live(),
            )
            .await?;
        self.move_port_links(
            pointing_at_from,
            &pointing_at_to,
            to,
            |link| &mut link.neighbor_interface_id,
            |link| link.interface_id,
        )
        .await?;

        let to_hosts = self
            .resolved_hosts
            .get_for(&R::NEIGHBOR_HOST_LOCAL.at(to))
            .await?;
        for mut row in self
            .resolved_hosts
            .get_for(&R::NEIGHBOR_HOST_LOCAL.at(from))
            .await?
        {
            let neighbor = row.base.neighbor_host_id;
            if let Some(survivor) = to_hosts
                .iter()
                .find(|r| r.base.neighbor_host_id == neighbor)
            {
                if row.base.source == AttributeSource::Manual
                    && survivor.base.source != AttributeSource::Manual
                {
                    let mut survivor = survivor.clone();
                    survivor.base.source = AttributeSource::Manual;
                    self.resolved_hosts.update(&mut survivor).await?;
                }
                self.resolved_hosts.delete(&row.id).await?;
            } else {
                row.base.interface_id = to;
                self.resolved_hosts.update(&mut row).await?;
            }
        }

        let heard = self.candidates_for_interface(&from).await?;
        if !heard.is_empty() {
            let mut rows = self.candidates_for_interface(&to).await?;
            for mut candidate in heard {
                match rows
                    .iter_mut()
                    .find(|r| r.base.evidence == candidate.base.evidence)
                {
                    Some(same) => same.created_at = same.created_at.max(candidate.created_at),
                    None => {
                        // A new id: the original row stays until `from` is deleted.
                        candidate.id = Uuid::new_v4();
                        candidate.base.interface_id = to;
                        rows.push(candidate);
                    }
                }
            }
            self.candidates
                .replace_for(&R::NEIGHBOR_CANDIDATE_INTERFACE.at(to), &rows)
                .await?;
        }
        Ok(())
    }

    /// Point every adjacency that names host `from` as the neighbour at host `to`.
    ///
    /// For a host merge, after `from`'s interfaces have moved to `to`. A row local to one of
    /// `to_interface_ids` would become a self-loop, and one the survivor already has would be a
    /// duplicate; both are deleted.
    pub async fn repoint_neighbor_host(
        &self,
        site_id: Uuid,
        from: Uuid,
        to: Uuid,
        to_interface_ids: &HashSet<Uuid>,
    ) -> Result<()> {
        let filter = |host: &Uuid| {
            StorableFilter::<InterfaceNeighborHost>::new_from_site_ids(&[site_id])
                .neighbor_host_id(host)
                .live()
        };
        let pointing_at_to = self.resolved_hosts.get_all(filter(&to)).await?;
        // An interface that moved to `to` and named `to` as its neighbour now names itself.
        for row in &pointing_at_to {
            if to_interface_ids.contains(&row.base.interface_id) {
                self.resolved_hosts.delete(&row.id).await?;
            }
        }
        for mut row in self.resolved_hosts.get_all(filter(&from)).await? {
            let local = row.base.interface_id;
            if to_interface_ids.contains(&local)
                || pointing_at_to.iter().any(|r| r.base.interface_id == local)
            {
                self.resolved_hosts.delete(&row.id).await?;
            } else {
                row.base.neighbor_host_id = to;
                self.resolved_hosts.update(&mut row).await?;
            }
        }
        Ok(())
    }
}

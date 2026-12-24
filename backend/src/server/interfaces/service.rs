use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use uuid::Uuid;
use validator::ValidationError;

use crate::server::ip_addresses::r#impl::base::mac_of;
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    interface_neighbors::service::InterfaceNeighborService,
    interfaces::r#impl::base::{Interface, InterfaceDataComplete, if_type},
    ip_addresses::service::IPAddressService,
    lldp::{IdentityResolution, resolver::port_named_by_mac},
    services::r#impl::patterns::ClientProbe,
    shared::{
        events::{bus::EventBus, types::UpdateReason},
        services::traits::{CrudService, EventBusService},
        storage::{filter::StorableFilter, generic::GenericPostgresStorage, traits::Storage},
    },
    tags::entity_tags::EntityTagService,
};

pub struct InterfaceService {
    storage: Arc<GenericPostgresStorage<Interface>>,
    event_bus: Arc<EventBus>,
    ip_address_service: Arc<IPAddressService>,
    interface_neighbor_service: Arc<InterfaceNeighborService>,
}

impl EventBusService<Interface> for InterfaceService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, entity: &Interface) -> Option<Uuid> {
        Some(entity.base.site_id)
    }

    fn get_organization_id(&self, _entity: &Interface) -> Option<Uuid> {
        None
    }
}

impl CrudService<Interface> for InterfaceService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<Interface>> {
        &self.storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        None
    }
}

impl InterfaceService {
    pub fn new(
        storage: Arc<GenericPostgresStorage<Interface>>,
        event_bus: Arc<EventBus>,
        ip_address_service: Arc<IPAddressService>,
        interface_neighbor_service: Arc<InterfaceNeighborService>,
    ) -> Self {
        Self {
            storage,
            event_bus,
            ip_address_service,
            interface_neighbor_service,
        }
    }

    /// Get all if entries for a specific host, ordered by ifIndex.
    /// SCD2: only live rows.
    pub async fn get_for_host(&self, host_id: &Uuid) -> Result<Vec<Interface>> {
        let filter = StorableFilter::<Interface>::new_from_host_ids(&[*host_id]).live();
        self.storage.get_all_ordered(filter, "if_index ASC").await
    }

    /// Get if entries for multiple hosts, ordered by ifIndex within each host.
    /// `at = None` reads live rows; `Some(t)` reads SCD2 state as of `t`
    /// (snapshot-view hydration).
    pub async fn get_for_hosts(
        &self,
        host_ids: &[Uuid],
        at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<HashMap<Uuid, Vec<Interface>>> {
        if host_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let filter = StorableFilter::<Interface>::new_from_host_ids(host_ids).live_or_as_of(at);
        let entries = self
            .storage
            .get_all_ordered(filter, "host_id ASC, if_index ASC")
            .await?;

        let mut result: HashMap<Uuid, Vec<Interface>> = HashMap::new();
        for entry in entries {
            result.entry(entry.base.host_id).or_default().push(entry);
        }
        Ok(result)
    }

    /// VLAN ID → IDs of the live interfaces serving it, as native VLAN or member VLAN. VLANs no
    /// interface serves are absent from the map.
    pub async fn get_ids_for_vlans(&self, vlan_ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Uuid>>> {
        if vlan_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let filter = StorableFilter::<Interface>::new()
            .serving_vlans(vlan_ids)
            .live();
        let interfaces = self
            .storage
            .get_all_ordered(filter, "host_id ASC, if_index ASC")
            .await?;
        Ok(group_ids_by_vlan(&interfaces, vlan_ids))
    }

    /// Validate FK relationships for an Interface.
    ///
    /// Validates:
    /// - ip_address_id must reference an Interface on the same host
    /// - If both Interface and Interface have MAC addresses, they should match
    ///
    /// Neighbour relationships moved off `Interface` in GH #701 (resolved rows live in
    /// `interface_neighbor_interfaces`/`interface_neighbor_hosts`, upserted only by
    /// `HostService`'s resolution ladder, never by a user-facing write) — there is no longer a
    /// `neighbor` field on this type to validate here.
    pub async fn validate_relationships(&self, entry: &Interface) -> Result<()> {
        // ip_address_id: must be on SAME host, and MAC addresses should match if both present
        if let Some(ip_address_id) = entry.base.ip_address_id {
            let ip_address = self
                .ip_address_service
                .get_by_id(&ip_address_id)
                .await?
                .ok_or_else(|| {
                    ValidationError::new("ip_address_id references a non-existent Interface")
                })?;

            if ip_address.base.host_id != entry.base.host_id {
                return Err(ValidationError::new(
                    "ip_address_id must reference an Interface on the same host",
                )
                .into());
            }

            // Validate MAC address consistency if both have MAC addresses
            if let (Some(interface_mac), Some(ip_address_mac)) =
                (&entry.base.mac_address, &ip_address.base.mac_address)
                && interface_mac != ip_address_mac
            {
                return Err(ValidationError::new(
                    "ip_address_id references an Interface with a different MAC address",
                )
                .into());
            }
        }

        Ok(())
    }

    /// Lookup interfaces whose ip_address_id is in the given set.
    /// Used by subnet_vlans reconciliation to aggregate native_vlan_id observations.
    pub async fn get_by_ip_address_ids(&self, ids: &[Uuid]) -> Result<Vec<Interface>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        // SCD2: only live rows.
        let filter =
            StorableFilter::<Interface>::new_from_uuids_column("ip_address_id", ids).live();
        self.storage.get_all(filter).await
    }

    /// Create or update an interface during discovery, matching on a tiered identity:
    ///
    /// 1. `(host_id, if_name)` when incoming `if_name.is_some()` — strong identifier
    ///    from ifXTable, survives reboots/config reloads
    /// 2. `(host_id, if_index)` — fallback for legacy devices without ifXTable, and
    ///    for pre-existing rows written before the `if_name` column was added (first
    ///    post-upgrade rescan finds those rows by `if_index` and writes `if_name`,
    ///    after which tier 1 owns the match)
    /// 3. `(host_id, mac_address)` with single-MAC guard — last resort for ports
    ///    that got both renamed and renumbered but kept their NIC
    ///
    /// On match, preserves id + created_at + mac_address + the ifTable-shaped fields (if_name,
    /// if_index, if_type, admin/oper status, if_descr) wherever the incoming payload has none of
    /// its own — via `preserve_immutable_fields` — and overwrites the rest with the incoming
    /// payload. Skips relationship validation (data from trusted SNMP source).
    ///
    /// `claimed` holds the ids of existing rows already matched (or created) by
    /// earlier interfaces in the *same* discovery batch. A row may be claimed by
    /// at most one incoming interface per scan — without this, a host that
    /// reports many ifTable entries sharing one weak identity (e.g. an L2 switch
    /// whose IP-less ports all carry the chassis MAC and no ifName) would see
    /// every port re-match and overwrite the first row via tier-3, collapsing the
    /// whole ifTable onto a single interface (issue #614).
    pub async fn create_or_update_from_discovery(
        &self,
        entry: Interface,
        claimed: &HashSet<Uuid>,
        index_ties: &IndexTies,
        collected: InterfaceDataComplete,
        authentication: AuthenticatedEntity,
    ) -> Result<Interface> {
        let mut entry = entry;
        entry.normalize_blank_identity();
        // A pre-#701 daemon's scalar LLDP/CDP submission has already been folded in here by
        // `DiscoveryInterface` at the API boundary, so this path sees one shape only.
        // Captured before `entry` moves into `create`/`update` below — the candidates this scan
        // submitted for this port, independent of which branch persists the interface itself.
        let submitted_candidates = std::mem::take(&mut entry.base.neighbor_candidates);

        let existing = self
            .find_matching_existing(&entry, claimed, index_ties)
            .await?;

        let persisted = if let Some(existing_entry) = existing {
            let mut updated = entry;
            updated.id = existing_entry.id;
            updated.merge_discovered(&existing_entry, collected);
            self.update(
                &mut updated,
                authentication,
                UpdateReason::EntityRediscovered,
            )
            .await?
        } else {
            // SCD2 origin: no match found, this is a new insert. Stamp
            // created_at + valid_from to the entity's already-refreshed
            // `last_seen_at` (set by the discovery handler) so all four
            // temporal columns line up at one canonical scan_time.
            use crate::server::shared::storage::snapshot::DiscoveryTracked;
            let mut entry = entry;
            entry.originate_scan_timestamps(entry.last_seen_at);
            self.create(entry, authentication).await?
        };

        // Replace this port's candidate rows now that it has a real, persisted id. Per-group
        // completeness (a walk cut short by timeout) is honored inside the service the same way
        // `preserve_uncollected_data` above honors it for `fdb_macs`/VLAN membership.
        self.interface_neighbor_service
            .replace_candidates_from_discovery(
                persisted.base.site_id,
                persisted.id,
                submitted_candidates,
                collected,
            )
            .await?;

        Ok(persisted)
    }

    /// Tiered lookup: if_name → if_index → mac_address with single-MAC guard.
    /// Loads the host's live interfaces once, then delegates the decision to the
    /// pure [`match_existing_interface`] so the tier logic stays unit-testable.
    async fn find_matching_existing(
        &self,
        entry: &Interface,
        claimed: &HashSet<Uuid>,
        index_ties: &IndexTies,
    ) -> Result<Option<Interface>> {
        let host_id = entry.base.host_id;

        // Load host's interfaces once for all three tiers. `claimed` excludes rows
        // already matched/created earlier in this batch so siblings sharing a weak
        // identity (chassis MAC, NULL if_name) can't collapse onto one row.
        let existing = self.get_for_host(&host_id).await?;

        let matched_id = match_existing_interface(entry, &existing, claimed, index_ties);

        Ok(matched_id.and_then(|id| existing.into_iter().find(|e| e.id == id)))
    }
}

/// Pure tiered identity match used by discovery dedup.
///
/// Returns the id of the existing row the incoming `entry` should update, or
/// `None` to insert a new row. Tiers, in order:
/// 1. `(host_id, if_name)` when incoming `if_name` is present — strongest, from
///    ifXTable; survives reboots/config reloads.
/// 2. `(host_id, if_index)` — legacy devices without ifXTable and pre-`if_name`
///    rows.
/// 3. `(host_id, mac_address)` with single-MAC guard — last resort for a port
///    that was both renamed and renumbered but kept its NIC.
///
/// Any row whose id is in `claimed` (already matched/created by an earlier
/// interface in the same batch) is skipped at every tier, so two distinct
/// ifTable entries can never collapse onto one row (issue #614). The single-MAC
/// guard is applied after the `claimed` filter: a MAC shared by more than one
/// *unclaimed* existing row stays ambiguous (VLAN sub-interfaces / bond members)
/// and yields no match.
pub(crate) fn match_existing_interface(
    entry: &Interface,
    existing: &[Interface],
    claimed: &HashSet<Uuid>,
    index_ties: &IndexTies,
) -> Option<Uuid> {
    let available = |e: &&Interface| !claimed.contains(&e.id);

    // Tier 1: (host_id, if_name) — strong identifier when present
    if let Some(ref if_name) = entry.base.if_name
        && let Some(found) = existing
            .iter()
            .filter(available)
            .find(|e| e.base.if_name.as_deref() == Some(if_name.as_str()))
    {
        return Some(found.id);
    }

    // Tier 2: (host_id, if_index), and only for a row that has one.
    //
    // The `Some` matters more than it looks. `if_index` is nullable — a port learned from a
    // neighbour's advertisement has none — and a bare `==` would make `None == None` true, so
    // every such port on a host would match the first other index-less row and overwrite it.
    // That is GH #614's collapse (a whole ifTable folding onto one row) reintroduced by a
    // comparison that still compiles.
    //
    // Two probes number a device's ports in their own namespaces, so the tier only ties rows
    // `index_ties` says share one (GH #890).
    if let Some(if_index) = entry.base.if_index
        && let Some(found) = existing
            .iter()
            .filter(available)
            .find(|e| e.base.if_index == Some(if_index) && index_ties.allow(entry, e))
    {
        return Some(found.id);
    }

    // Tier 3: (host_id, mac_address) with single-MAC guard. A MAC shared by
    // multiple unclaimed existing rows indicates VLAN sub-interfaces or bond
    // members and must not collapse into a single match — only accept a 1:1
    // MAC pairing.
    //
    // A reading that is only a MAC has no other tier, so it goes to the row that already stands for
    // it. Inserted instead, it was a new row on every scan for the port merge to delete.
    if let Some(mac) = mac_of(&entry.base.mac_address) {
        let carrying: Vec<&Interface> = existing
            .iter()
            .filter(available)
            .filter(|e| mac_of(&e.base.mac_address) == Some(mac))
            .collect();
        if let [only] = carrying.as_slice() {
            return Some(only.id);
        }
        if entry.is_known_only_by_mac() {
            return row_known_by_mac(&carrying).map(|row| row.id);
        }
    }

    None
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
        _ => mac_only.into_iter().min_by_key(|i| (i.created_at, i.id)),
    }
}

/// Which stored rows the index tier of [`match_existing_interface`] may tie an incoming row to.
///
/// An index means something only within the namespace of the probe that read it. A UniFi
/// controller numbers a device's ports by `port_idx` (the front-panel label), SNMP by ifIndex.
/// On a USW Pro Max the two agree. On a USG-Pro-4 ifIndex 1 is `lo` and the controller's port 1
/// is `lan`, so tying by index merged a loopback into a LAN port (GH #890).
///
/// Rows read by the same probe, and rows with no probe (unattributed, inferred or entered by a
/// person), tie by index as before. Rows read by a different probe tie only when the device shows
/// the two numberings agree: the incoming batch's set of port indexes equals that probe's set of
/// port indexes on the stored rows. One port out of place breaks the agreement, and those rows
/// then tie only by name or by MAC.
#[derive(Debug, Default)]
pub struct IndexTies {
    agreeing: HashSet<ClientProbe>,
}

impl IndexTies {
    /// Compare the numbering of the incoming batch with each other probe's rows on the device.
    pub fn between(incoming: &[Interface], existing: &[Interface]) -> Self {
        let incoming_ports = port_indexes(incoming.iter());
        let incoming_probes: HashSet<ClientProbe> = incoming
            .iter()
            .filter_map(|i| i.base.interface_source.probe())
            .collect();
        let stored_probes: HashSet<ClientProbe> = existing
            .iter()
            .filter_map(|i| i.base.interface_source.probe())
            .filter(|probe| !incoming_probes.contains(probe))
            .collect();
        let agreeing = stored_probes
            .into_iter()
            .filter(|probe| {
                let stored_ports = port_indexes(
                    existing
                        .iter()
                        .filter(|i| i.base.interface_source.probe() == Some(*probe)),
                );
                !stored_ports.is_empty() && stored_ports == incoming_ports
            })
            .collect();
        Self { agreeing }
    }

    fn allow(&self, incoming: &Interface, stored: &Interface) -> bool {
        match (
            incoming.base.interface_source.probe(),
            stored.base.interface_source.probe(),
        ) {
            (Some(a), Some(b)) => a == b || self.agreeing.contains(&b),
            _ => true,
        }
    }
}

/// The indexes of the rows that are ports: a known ifType outside the virtual families.
fn port_indexes<'a>(interfaces: impl Iterator<Item = &'a Interface>) -> HashSet<i32> {
    interfaces
        .filter(|i| {
            i.base
                .if_type
                .is_some_and(|t| !if_type::EXCLUDED_IF_TYPES.contains(&t))
        })
        .filter_map(|i| i.base.if_index)
        .collect()
}

/// Group `interfaces` under each of `vlan_ids` they serve, as native VLAN or member VLAN, keeping
/// the input order. An interface listing a VLAN both ways appears under it once; VLANs outside
/// `vlan_ids` are ignored.
fn group_ids_by_vlan(interfaces: &[Interface], vlan_ids: &[Uuid]) -> HashMap<Uuid, Vec<Uuid>> {
    let wanted: HashSet<Uuid> = vlan_ids.iter().copied().collect();
    let mut result: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for interface in interfaces {
        let served: HashSet<Uuid> = interface
            .base
            .native_vlan_id
            .iter()
            .chain(interface.base.vlan_ids.iter().flatten())
            .copied()
            .filter(|id| wanted.contains(id))
            .collect();
        for vlan_id in served {
            result.entry(vlan_id).or_default().push(interface.id);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
    use crate::server::services::r#impl::patterns::ClientProbe;
    use crate::server::shared::attribution::AttributeSource;
    use crate::server::shared::storage::traits::Entity;

    /// What a credentialed SNMP walk claims for a MAC it read off the device itself.
    const SNMP_MAC: AttributeSource = AttributeSource::Probe(ClientProbe::Snmp);
    use crate::server::interfaces::r#impl::base::InterfaceBase;
    use mac_address::MacAddress;

    fn make_iface(if_index: i32, if_name: Option<&str>, mac: Option<&str>) -> Interface {
        let mut entry = make_indexless_iface(if_name, mac);
        entry.base.if_index = Some(if_index);
        entry.base.if_descr = Some(format!("ifIndex {if_index}"));
        entry
    }

    /// A port with no ifIndex — the shape a neighbour advertisement produces, where the far end
    /// names its port and nothing has read that device's ifTable.
    fn make_indexless_iface(if_name: Option<&str>, mac: Option<&str>) -> Interface {
        Interface::new(InterfaceBase {
            host_id: Uuid::nil(),
            if_descr: if_name.map(str::to_string),
            if_name: if_name.map(String::from),
            mac_address: mac
                .map(|s| s.parse::<MacAddress>().unwrap())
                .map(|m| MacEvidence::new(MacEvidenceValue(m), SNMP_MAC)),
            ..Default::default()
        })
    }

    /// Replay a discovery batch through the real tiered matcher, mirroring
    /// `create_or_update_from_discovery` + the `create_with_children` loop:
    /// a `None` match inserts a new row, a `Some(id)` match overwrites that row
    /// in place (preserving immutable fields, exactly like the update path).
    /// When `batch_aware` is false the `claimed` set is never consulted,
    /// reproducing the pre-fix behaviour.
    fn run_batch_from(
        mut persisted: Vec<Interface>,
        incoming: Vec<Interface>,
        batch_aware: bool,
    ) -> Vec<Interface> {
        let mut claimed: HashSet<Uuid> = HashSet::new();
        let empty: HashSet<Uuid> = HashSet::new();
        for mut entry in incoming {
            entry.normalize_blank_identity();
            let claim_set = if batch_aware { &claimed } else { &empty };
            match match_existing_interface(&entry, &persisted, claim_set, &IndexTies::default()) {
                Some(id) => {
                    let pos = persisted.iter().position(|e| e.id == id).unwrap();
                    let mut updated = entry;
                    updated.id = id;
                    updated.preserve_immutable_fields(&persisted[pos]);
                    persisted[pos] = updated;
                    claimed.insert(id);
                }
                None => {
                    claimed.insert(entry.id);
                    persisted.push(entry);
                }
            }
        }
        persisted
    }

    fn omada_iftable() -> Vec<Interface> {
        // ifIndex 1: management interface (has ifName + chassis MAC + an IP).
        // ifIndex 49153..=49168: 16 physical switch ports — no ifName (device
        // omits ifXTable) and all reporting the same chassis ifPhysAddress, no IP.
        let chassis_mac = "00:11:22:33:44:55";
        let mut ifaces = vec![make_iface(1, Some("Vlan-interface1"), Some(chassis_mac))];
        for if_index in 49153..=49168 {
            ifaces.push(make_iface(if_index, None, Some(chassis_mac)));
        }
        assert_eq!(ifaces.len(), 17);
        ifaces
    }

    /// Issue #614 characterization: all 17 ifTable entries must persist as
    /// distinct rows on first discovery.
    #[test]
    fn omada_switch_all_17_interfaces_persist() {
        let persisted = run_batch_from(Vec::new(), omada_iftable(), true);
        assert_eq!(persisted.len(), 17, "all 17 interfaces must persist");

        let mut indexes: Vec<Option<i32>> = persisted.iter().map(|e| e.base.if_index).collect();
        indexes.sort();
        let mut expected: Vec<Option<i32>> =
            std::iter::once(1).chain(49153..=49168).map(Some).collect();
        expected.sort();
        assert_eq!(indexes, expected, "every ifIndex must be represented once");
    }

    /// Regression witness: WITHOUT the batch-aware `claimed` exclusion the 16
    /// IP-less ports collapse via tier-3 onto the management interface (which
    /// keeps its original ifName via `preserve_immutable_fields`), leaving a
    /// single row — the exact "17 collected → 1 persisted" defect.
    #[test]
    fn pre_fix_behaviour_collapses_to_one() {
        let collapsed = run_batch_from(Vec::new(), omada_iftable(), false);
        assert_eq!(collapsed.len(), 1, "demonstrates the issue #614 collapse");
        assert_eq!(
            collapsed[0].base.if_name.as_deref(),
            Some("Vlan-interface1"),
            "the lone survivor retains the management interface's name"
        );
    }

    /// Some switches answer ifXTable `ifName` with a zero-length string on every port. That is
    /// "this device has no name for this port", but it arrives as `Some("")` and would otherwise
    /// be treated as a real, shared name: every such port claims the same tier-1 identity, so a
    /// rescan pairs incoming ports with whichever blank-named row happens to be unclaimed rather
    /// than with their own. (In Postgres the same false identity collides with the partial unique
    /// index on `(host_id, if_name)`.) Blank is absence, so each port falls through to its
    /// ifIndex.
    #[test]
    fn blank_if_names_do_not_become_a_shared_identity() {
        let chassis_mac = "00:11:22:33:44:55";
        let blank_named: Vec<Interface> = (49153..=49156)
            .map(|if_index| make_iface(if_index, Some(""), Some(chassis_mac)))
            .collect();

        let first = run_batch_from(Vec::new(), blank_named.clone(), true);
        assert_eq!(first.len(), 4, "every port must persist as its own row");

        // Rescan in a different order than the first walk — a device is under no obligation to
        // enumerate its ifTable identically, and identity must not depend on ordering.
        let mut reordered = blank_named;
        reordered.reverse();
        let second = run_batch_from(first.clone(), reordered, true);

        assert_eq!(second.len(), 4, "rescan must not create duplicate rows");
        for iface in &second {
            let original = first
                .iter()
                .find(|e| e.base.if_index == iface.base.if_index)
                .expect("every ifIndex is still represented");
            assert_eq!(
                iface.id, original.id,
                "ifIndex {:?} must keep its own row across a rescan",
                iface.base.if_index
            );
        }
    }

    /// Re-scanning the same device updates the existing 17 rows in place rather
    /// than duplicating or collapsing them — tier-2 (if_index) handles the
    /// nameless ports, tier-1 (if_name) the management interface.
    #[test]
    fn rescan_updates_existing_rows_without_duplication() {
        let first = run_batch_from(Vec::new(), omada_iftable(), true);
        assert_eq!(first.len(), 17);

        let second = run_batch_from(first.clone(), omada_iftable(), true);
        assert_eq!(second.len(), 17, "re-scan must not create duplicates");

        let first_ids: HashSet<Uuid> = first.iter().map(|e| e.id).collect();
        let second_ids: HashSet<Uuid> = second.iter().map(|e| e.id).collect();
        assert_eq!(first_ids, second_ids, "re-scan must reuse the same row ids");
    }

    /// Two existing rows sharing one MAC (VLAN sub-interfaces / bond members)
    /// stay ambiguous: the single-MAC guard refuses to match, so a nameless
    /// incoming port with that MAC and a new if_index inserts rather than
    /// hijacking either sibling.
    #[test]
    fn shared_mac_across_multiple_rows_does_not_match() {
        let mac = "aa:bb:cc:dd:ee:ff";
        let persisted = vec![
            make_iface(10, Some("bond0.10"), Some(mac)),
            make_iface(11, Some("bond0.11"), Some(mac)),
        ];
        let incoming = make_iface(12, None, Some(mac));
        assert_eq!(
            match_existing_interface(
                &incoming,
                &persisted,
                &HashSet::new(),
                &IndexTies::default()
            ),
            None,
            "ambiguous shared MAC must not collapse onto a sibling"
        );
    }

    /// Two ports that never had an ifIndex read do not collapse onto each other.
    ///
    /// The index tier compares `entry.base.if_index` against each candidate's, and `if_index` is
    /// nullable — a port learned from an LLDP or CDP advertisement has none. A bare `==` makes
    /// `None == None` true, so the first index-less row on a host would swallow every other one:
    /// GH #614's collapse (a whole ifTable folding onto a single row) reintroduced by a
    /// comparison that still compiles and still passes every existing test.
    ///
    /// The names differ, so the name tier cannot save this — reaching the index tier at all is
    /// the bug.
    #[test]
    fn ports_with_no_if_index_do_not_collapse_onto_one_another() {
        // Both already stored and neither claimed by this batch, so the newcomer reaches the index
        // tier with unclaimed index-less rows in front of it — which is the only way the defect
        // bites, and the reason a batch whose names all match cannot expose it.
        let persisted = vec![
            make_indexless_iface(Some("Ten-GigabitEthernet1/0/1"), None),
            make_indexless_iface(Some("GigabitEthernet1/0/8"), None),
        ];
        let incoming = vec![make_indexless_iface(Some("eth0"), None)];

        let persisted = run_batch_from(persisted, incoming, true);

        let mut names: Vec<&str> = persisted
            .iter()
            .filter_map(|e| e.base.if_name.as_deref())
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            vec!["GigabitEthernet1/0/8", "Ten-GigabitEthernet1/0/1", "eth0"],
            "a third advertised port must not overwrite the first index-less row"
        );
    }

    /// An advertised port is upgraded in place when the device is finally walked, rather than
    /// duplicated beside the real ifTable row.
    ///
    /// This is why the minted row is keyed on the name the far end published: an SNMP walk of that
    /// device returns the same string as `ifName`, so the name tier matches and the row gains its
    /// ifIndex, type and statuses instead of the host ending up with two ports called `eth0`.
    #[test]
    fn a_real_walk_upgrades_the_port_a_neighbour_advertised() {
        let persisted = vec![make_indexless_iface(Some("eth0"), None)];
        let inferred_id = persisted[0].id;

        let persisted = run_batch_from(persisted, vec![make_iface(3, Some("eth0"), None)], true);

        assert_eq!(persisted.len(), 1, "the walk must not add a second eth0");
        assert_eq!(persisted[0].id, inferred_id, "same row, upgraded");
        assert_eq!(persisted[0].base.if_index, Some(3));
    }

    /// The acceptance bar for the PROFINET DCP item: "a host DCP also saw does not lose its
    /// SNMP-discovered interfaces." A DCP submission carries no `if_name`/`if_index` at all — it
    /// has neither, unlike the LLDP-minted shape `make_indexless_iface` was written for, which at
    /// least has a name — so Tiers 1 and 2 both skip and only Tier 3 (MAC) can place it. If it
    /// matched nothing it would insert as a *second* row for the same physical port; if the
    /// existing row's Tier 1/2 identity were lost in the merge that would be its own bug. Neither
    /// happens: the incoming MAC-only entry resolves onto the existing SNMP row, which keeps its
    /// name and index.
    #[test]
    fn a_mac_only_dcp_submission_matches_the_snmp_row_sharing_its_mac_rather_than_duplicating_it() {
        let mac = "aa:bb:cc:dd:ee:ff";
        let snmp_row = make_iface(7, Some("Gi1/0/7"), Some(mac));
        let existing_id = snmp_row.id;

        let dcp_entry = make_indexless_iface(None, Some(mac));
        let persisted = run_batch_from(vec![snmp_row], vec![dcp_entry], true);

        assert_eq!(
            persisted.len(),
            1,
            "must resolve onto the existing row, not add a second one"
        );
        assert_eq!(persisted[0].id, existing_id);
        assert_eq!(
            persisted[0].base.if_name.as_deref(),
            Some("Gi1/0/7"),
            "the SNMP row's identity must survive the merge"
        );
        assert_eq!(persisted[0].base.if_index, Some(7));
    }

    #[test]
    fn interfaces_group_under_native_and_member_vlans_once_each() {
        let (vlan_a, vlan_b, unrequested) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

        // Native A, also listing A and an unrequested VLAN as members.
        let mut trunk = make_iface(1, Some("Gi1/0/1"), None);
        trunk.base.native_vlan_id = Some(vlan_a);
        trunk.base.vlan_ids = Some(vec![vlan_a, vlan_b, unrequested]);
        // Access port on B only.
        let mut access = make_iface(2, Some("Gi1/0/2"), None);
        access.base.native_vlan_id = Some(vlan_b);
        // Serves nothing requested.
        let mut other = make_iface(3, Some("Gi1/0/3"), None);
        other.base.native_vlan_id = Some(unrequested);

        let grouped = group_ids_by_vlan(&[trunk.clone(), access.clone(), other], &[vlan_a, vlan_b]);

        assert_eq!(grouped.get(&vlan_a), Some(&vec![trunk.id]));
        assert_eq!(grouped.get(&vlan_b), Some(&vec![trunk.id, access.id]));
        assert!(!grouped.contains_key(&unrequested));
    }

    /// GH #890: two probes reporting one device, replayed scan by scan.
    mod two_probes {
        use super::*;
        use crate::server::interfaces::r#impl::base::{FdbMacs, FdbMacsValue, if_type};

        const SNMP: AttributeSource = AttributeSource::Probe(ClientProbe::Snmp);
        const UNIFI: AttributeSource = AttributeSource::Probe(ClientProbe::UnifiController);
        const CLIENT_PORT: AttributeSource =
            AttributeSource::ClientPort(ClientProbe::UnifiController);

        /// One scan through the matcher and the discovery merge, as `create_with_children` runs
        /// it: index ties settled once for the batch, then each row matched and merged.
        fn scan(mut stored: Vec<Interface>, incoming: Vec<Interface>) -> Vec<Interface> {
            let ties = IndexTies::between(&incoming, &stored);
            let mut claimed = HashSet::new();
            for mut entry in incoming {
                entry.normalize_blank_identity();
                match match_existing_interface(&entry, &stored, &claimed, &ties) {
                    Some(id) => {
                        let pos = stored.iter().position(|e| e.id == id).unwrap();
                        entry.id = id;
                        entry.merge_discovered(&stored[pos], InterfaceDataComplete::default());
                        stored[pos] = entry;
                        claimed.insert(id);
                    }
                    None => {
                        claimed.insert(entry.id);
                        stored.push(entry);
                    }
                }
            }
            stored
        }

        fn row(
            source: AttributeSource,
            if_index: i32,
            if_name: &str,
            if_descr: &str,
            if_type: i32,
        ) -> Interface {
            Interface::new(InterfaceBase {
                if_index: Some(if_index),
                if_name: Some(if_name.to_string()),
                if_descr: Some(if_descr.to_string()),
                if_type: Some(if_type),
                interface_source: source,
                vlan_membership_source: source,
                ..Default::default()
            })
        }

        fn mac(row: Interface, mac: &str, source: AttributeSource) -> Interface {
            let mut row = row;
            row.base.mac_address = Some(MacEvidence::new(
                MacEvidenceValue(mac.parse::<MacAddress>().unwrap()),
                source,
            ));
            row
        }

        fn named<'a>(rows: &'a [Interface], if_name: &str) -> &'a Interface {
            rows.iter()
                .find(|r| r.base.if_name.as_deref() == Some(if_name))
                .unwrap_or_else(|| panic!("no row named {if_name}"))
        }

        /// The USG-Pro-4's ifTable: `lo` at ifIndex 1, then eth0 to eth3.
        fn usg_snmp() -> Vec<Interface> {
            let mut rows = vec![row(SNMP, 1, "lo", "lo", if_type::SOFTWARE_LOOPBACK)];
            for n in 0..4 {
                let name = format!("eth{n}");
                rows.push(mac(
                    row(SNMP, n + 2, &name, &name, if_type::ETHERNET_CSMA_CD),
                    &format!("02:00:00:00:00:0{n}"),
                    SNMP,
                ));
            }
            rows
        }

        /// The controller's `port_table` for the same gateway, as `port_to_interface` maps it:
        /// `port_idx` 1 to 4, labels in `if_alias`, and the kernel name as `if_name` when the
        /// controller sends `ifname`.
        fn usg_unifi(with_ifname: bool) -> Vec<Interface> {
            ["lan", "lan2", "wan", "wan2"]
                .into_iter()
                .zip(0..)
                .map(|(label, n)| {
                    let ifname = format!("eth{n}");
                    let if_name = if with_ifname { ifname.as_str() } else { label };
                    let mut port = mac(
                        row(UNIFI, n + 1, if_name, label, if_type::ETHERNET_CSMA_CD),
                        &format!("02:00:00:00:00:0{n}"),
                        UNIFI,
                    );
                    port.base.if_alias = Some(label.to_string());
                    port
                })
                .collect()
        }

        fn assert_usg_ports_pair_by_name(rows: &[Interface]) {
            assert_eq!(
                rows.len(),
                5,
                "lo and four ports, nothing merged or duplicated"
            );
            let lo = named(rows, "lo");
            assert_eq!(
                lo.base.if_alias, None,
                "the loopback took no controller label"
            );
            assert_eq!(lo.base.if_type, Some(if_type::SOFTWARE_LOOPBACK));
            for (label, n) in ["lan", "lan2", "wan", "wan2"].into_iter().zip(0..) {
                let port = named(rows, &format!("eth{n}"));
                assert_eq!(port.base.if_alias.as_deref(), Some(label));
                assert_eq!(port.base.if_index, Some(n + 2), "SNMP's ifIndex stands");
            }
        }

        #[test]
        fn a_gateways_controller_ports_pair_with_its_kernel_interfaces_in_either_order() {
            let snmp_first = scan(scan(scan(vec![], usg_snmp()), usg_unifi(true)), usg_snmp());
            assert_usg_ports_pair_by_name(&scan(snmp_first, usg_unifi(true)));

            let unifi_first = scan(scan(vec![], usg_unifi(true)), usg_snmp());
            assert_usg_ports_pair_by_name(&scan(unifi_first, usg_unifi(true)));
        }

        /// A controller that sends no `ifname` still sends each gateway port's own MAC, which
        /// the device's ifPhysAddress carries too.
        #[test]
        fn without_a_kernel_name_gateway_ports_pair_by_mac_and_never_by_index() {
            let rows = scan(scan(vec![], usg_snmp()), usg_unifi(false));
            assert_eq!(rows.len(), 5);
            assert_eq!(named(&rows, "lo").base.if_alias, None);
            assert_eq!(named(&rows, "eth0").base.if_alias.as_deref(), Some("lan"));
        }

        /// The USW Pro Max: ifIndex N is front-panel port N, `0/N` by ifName and `Port N` by
        /// ifDescr. The controller numbers the same ports 1 to 18 and names port 9 `NAS`.
        fn usw_snmp() -> Vec<Interface> {
            (1..=18)
                .map(|n| {
                    row(
                        SNMP,
                        n,
                        &format!("0/{n}"),
                        &format!("Port {n}"),
                        if_type::ETHERNET_CSMA_CD,
                    )
                })
                .collect()
        }

        fn usw_unifi(native_vlan: Uuid) -> Vec<Interface> {
            (1..=18)
                .map(|n| {
                    let label = if n == 9 {
                        "NAS".to_string()
                    } else {
                        format!("Port {n}")
                    };
                    let mut port = row(UNIFI, n, &label, &label, if_type::ETHERNET_CSMA_CD);
                    port.base.if_alias = Some(label);
                    port.base.native_vlan_id = Some(native_vlan);
                    port
                })
                .collect()
        }

        #[test]
        fn a_switch_port_keeps_its_name_and_vlan_whichever_probe_ran_last() {
            let native = Uuid::new_v4();
            let mut rows = scan(vec![], usw_snmp());
            for _ in 0..2 {
                rows = scan(rows, usw_unifi(native));
                rows = scan(rows, usw_snmp());
                assert_eq!(rows.len(), 18, "one row per port");
                let port = named(&rows, "0/9");
                assert_eq!(port.base.if_descr.as_deref(), Some("Port 9"));
                assert_eq!(port.base.if_alias.as_deref(), Some("NAS"));
                assert_eq!(port.base.native_vlan_id, Some(native));
                assert_eq!(port.base.vlan_membership_source, UNIFI);
                assert_eq!(port.base.interface_source, SNMP);
            }
        }

        #[test]
        fn a_probe_clears_vlan_membership_it_recorded_itself() {
            let native = Uuid::new_v4();
            let rows = scan(scan(vec![], usw_snmp()), usw_unifi(native));
            let untagged = usw_unifi(native)
                .into_iter()
                .map(|mut p| {
                    p.base.native_vlan_id = None;
                    p
                })
                .collect();
            let rows = scan(rows, untagged);
            assert_eq!(named(&rows, "0/9").base.native_vlan_id, None);
        }

        /// GH #889: the controller lists the server on port 9. An SNMP scan of the same switch
        /// that places no forwarding entry on the port must not clear that list.
        #[test]
        fn a_controllers_client_list_survives_a_walk_with_nothing_on_the_port() {
            let server_mac = "02:00:00:00:00:99".to_string();
            let with_client = usw_unifi(Uuid::new_v4())
                .into_iter()
                .map(|mut p| {
                    if p.base.if_index == Some(9) {
                        p.base.fdb_macs = Some(FdbMacs::new(
                            FdbMacsValue(vec![server_mac.clone()]),
                            CLIENT_PORT,
                        ));
                    }
                    p
                })
                .collect();
            let rows = scan(scan(scan(vec![], usw_snmp()), with_client), usw_snmp());
            let port = named(&rows, "0/9");
            assert_eq!(port.base.fdb_macs(), Some([server_mac].as_slice()));
            assert_eq!(
                port.base.fdb_macs.as_ref().map(|f| f.source()),
                Some(CLIENT_PORT)
            );
        }

        /// Only a source that read the device's own address table knows which port is IP-configured,
        /// so a lower-ranked source reporting the same port can't clear it.
        #[test]
        fn a_lower_ranked_reading_leaves_the_port_ip_configured() {
            let mut walked = usw_snmp();
            walked[0].base.ip_configured = true;
            let name = walked[0].base.if_name.clone().unwrap();
            let reported = row(
                AttributeSource::ForwardingTable,
                1,
                &name,
                &name,
                if_type::ETHERNET_CSMA_CD,
            );
            let rows = scan(scan(vec![], walked), vec![reported]);
            assert!(named(&rows, &name).base.ip_configured);
        }
    }
}

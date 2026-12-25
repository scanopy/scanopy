//! LLDP and FDB link resolution.
use super::*;

use crate::daemon::discovery::types::warnings::{
    DiscoveryWarning, UnmatchedNeighbour, UnresolvedPort,
};
use crate::server::daemons::r#impl::api::ScannedEntityIds;
use crate::server::shared::services::traits::ObservationRefresher;
use crate::server::shared::storage::snapshot::DiscoveryTracked;

/// Ports merged or recorded before the site's host lock is given back. Each takes up to about a
/// dozen queries, and a host submission waits at most [`DEFAULT_LOCK_TIMEOUT`] for the lock.
///
/// [`DEFAULT_LOCK_TIMEOUT`]: crate::server::shared::storage::lock::DEFAULT_LOCK_TIMEOUT
const WRITES_PER_HOST_LOCK: usize = 25;

/// What makes two advertised ports on one far end the same port: the name when one was advertised,
/// the MAC otherwise. Stored rows key the same way, so a pass and the rows it already wrote agree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum AdvertisedPortKey {
    Name(String),
    Mac(MacAddress),
}

impl AdvertisedPortKey {
    fn of(name: Option<&str>, mac: Option<MacAddress>) -> Option<Self> {
        match (name, mac) {
            (Some(name), _) => Some(Self::Name(name.to_string())),
            (None, Some(mac)) => Some(Self::Mac(mac)),
            (None, None) => None,
        }
    }
}

/// Why a far end could not be placed, carried alongside the identifiers that were tried.
///
/// The distinction is the whole point of naming these at all: `NotFound` is a gap in what has been
/// scanned and the operator can close it, `Ambiguous` is a device that *is* scanned but reports one
/// identifier for many ports, and `NoStrategy` is a gap on our side. Reporting all three as "did
/// not resolve" is what made a device-level edge un-triagable without a customer snmpwalk (GH #668).
#[derive(Debug, Clone, PartialEq, Eq)]
enum UnresolvedReason {
    NoStrategy,
    NotFound,
    /// With what the identifier matched: hosts for a far-end device, interfaces for a port.
    Ambiguous(Vec<Uuid>),
}

impl UnresolvedReason {
    /// `None` for a resolution that succeeded — there is nothing to report.
    fn from_resolution(resolution: &IdentityResolution) -> Option<Self> {
        match resolution {
            IdentityResolution::Resolved(_) => None,
            IdentityResolution::NoStrategy => Some(Self::NoStrategy),
            IdentityResolution::NotFound => Some(Self::NotFound),
            IdentityResolution::Ambiguous(ids) => Some(Self::Ambiguous(ids.clone())),
        }
    }
}

/// The warning for a far end no strategy could place, or `None` when it is not worth reporting.
///
/// `NoStrategy` is deliberately silent on the host side: it counts the `cdp_address`-only rows the
/// resolver itself calls "nothing here to resolve", and a warning per one of those would bury the
/// two that mean something.
///
/// What each warning carries is what it takes to decide whether an unresolved neighbour is a
/// device that should have been scanned or one that never will be: which of our devices saw it, on
/// which port, and the identifier the far end advertised. That evidence used to exist only in a
/// log line, where the operator who needed it could not read it.
///
/// GH #701: takes the candidate's own [`InterfaceNeighborEvidence`] rather than reading it off
/// `interface` — one warning per candidate now, not per interface.
fn unmatched_neighbour_warning(
    interface: &Interface,
    evidence: &InterfaceNeighborEvidence,
    identifier: String,
    sys_name: Option<String>,
    reason: &UnresolvedReason,
) -> Option<DiscoveryWarning> {
    // The hosts an ambiguous identifier named, which come from the site-scoped snapshot.
    let candidate_host_ids = match reason {
        UnresolvedReason::Ambiguous(ids) => ids.clone(),
        UnresolvedReason::NotFound | UnresolvedReason::NoStrategy => Vec::new(),
    };
    let detail = UnmatchedNeighbour {
        host_id: Some(interface.base.host_id),
        if_descr: interface.base.if_descr.clone().unwrap_or_default(),
        identifier,
        sys_name,
        address: evidence
            .advertised_identity()
            .address
            .map(|addr| addr.to_string()),
        candidate_host_ids,
    };
    match reason {
        UnresolvedReason::NotFound => Some(DiscoveryWarning::LldpNeighbourNotFound(detail)),
        UnresolvedReason::Ambiguous(_) => Some(DiscoveryWarning::LldpNeighbourAmbiguous(detail)),
        UnresolvedReason::NoStrategy => None,
    }
}

/// The far end behind a `NotFound` warning.
///
/// Derived at exactly the sites that warn, so what an operator is told and what is minted can never
/// be two different populations. `Ambiguous` is excluded on purpose: it means the identifier names
/// several hosts this site already holds, so the problem is duplicate records, not a missing
/// device.
///
/// An address is *not* required. Most far ends publish none — a chassis id and nothing else is the
/// common shape — and one is still a device nothing has contacted, which is the whole of what
/// `EntitySource::Inferred` claims. An address only decides whether the minted host can be placed
/// in a subnet, and that question belongs to range inference rather than to this gate.
fn unplaced_far_end(
    interface: &Interface,
    evidence: &InterfaceNeighborEvidence,
    reason: &UnresolvedReason,
) -> Option<UnplacedFarEnd> {
    if *reason != UnresolvedReason::NotFound {
        return None;
    }
    // The chassis id for LLDP, the device id for CDP. Both are what the far end calls itself, and
    // both are stored the way a scanned device's own identity is, so either can be the hinge the
    // minted host later merges on.
    let chassis_id = evidence
        .lldp_chassis_id
        .as_ref()
        .map(|id| id.identifier())
        .or_else(|| evidence.cdp_device_id.clone())
        .filter(|id| !id.trim().is_empty())?;

    let far_end_port = evidence.advertised_far_end_port();
    Some(UnplacedFarEnd {
        host_id: interface.base.host_id,
        if_descr: interface.base.if_descr.clone().unwrap_or_default(),
        sys_name: evidence
            .lldp_sys_name
            .clone()
            .or_else(|| evidence.cdp_device_id.clone()),
        chassis_id,
        address: evidence.advertised_identity().address,
        port_name: far_end_port.name.map(str::to_string),
        port_mac: far_end_port.mac.map(str::to_string),
        vlan_id: interface.base.native_vlan_id,
        evidence_source: evidence.evidence_source,
    })
}

/// The warning for a neighbour whose far-end *device* is known but whose port is not.
///
/// This is the row that draws a device-level edge instead of a port-to-port one — the "attached to
/// the whole switch" outcome, and the harder case to reason about from a counter alone: both
/// devices are on the map and the operator has nothing left to scan. All three reasons are
/// reported, because each names a different fix.
fn unresolved_port_warning(
    interface: &Interface,
    evidence: &InterfaceNeighborEvidence,
    remote_host_id: Uuid,
    port_id: Option<String>,
    reason: UnresolvedReason,
) -> DiscoveryWarning {
    let detail = UnresolvedPort {
        host_id: Some(interface.base.host_id),
        if_descr: interface.base.if_descr.clone().unwrap_or_default(),
        remote_host_id: Some(remote_host_id),
        port_id,
        // `lldpRemPortDesc`, the last-resort tier. Carried because "the id failed and the
        // description was empty" and "both were tried and neither matched" call for different
        // fixes.
        port_desc: evidence.lldp_port_desc.clone(),
    };
    match reason {
        UnresolvedReason::NoStrategy => DiscoveryWarning::LldpPortNoStrategy(detail),
        UnresolvedReason::NotFound => DiscoveryWarning::LldpPortNotFound(detail),
        UnresolvedReason::Ambiguous(_) => DiscoveryWarning::LldpPortAmbiguous(detail),
    }
}

/// Who names whom across a site's LLDP/CDP adjacencies, and the port pairs that follow from it.
///
/// Built once per resolution pass from *every* candidate in the site — not just the unresolved
/// ones. The count of ports joining two devices is the whole basis of the reciprocal tier, and
/// counting only the unresolved half would pair one leg of a LAG whose other leg happened to
/// resolve, which is exactly the arbitrary-port outcome the shared-MAC guard exists to prevent.
struct NeighborAdjacency {
    /// Every interface in the site with at least one live candidate, in whatever resolution
    /// state.
    interfaces: Vec<Interface>,
    /// Each interface's own candidates, loaded once here and reused by the resolution pass so it
    /// is not re-queried per interface.
    candidates: HashMap<Uuid, Vec<InterfaceNeighborCandidate>>,
    /// The far-end *device* verdict per candidate (keyed on the candidate's own id), computed once
    /// here and reused by the resolution pass so the chassis ladder is not run twice for the same
    /// row.
    host_of: HashMap<Uuid, IdentityResolution>,
    /// `(local_interface_id, remote_host_id) -> remote_interface_id`, for pairs where each side
    /// names the other on exactly one port. See `reciprocal.rs`'s module docs for why this is keyed
    /// on the pair rather than on the local interface alone.
    reciprocal: HashMap<(Uuid, Uuid), Uuid>,
}

/// What one resolution pass concluded.
struct NeighbourPass {
    stats: LldpResolutionStats,
    warnings: Vec<DiscoveryWarning>,
    /// Far ends that published an address and still matched nothing — the evidence the inference
    /// runs on, and empty on the second pass for anything the first one caused to be minted.
    unplaced: Vec<UnplacedFarEnd>,
    /// Ports recorded on far ends from what their neighbours advertised. Each one is a port the next
    /// pass can bind a neighbour to, which is why a pass that recorded any is followed by another.
    recorded_port_ids: Vec<Uuid>,
    /// Hosts a neighbour seen by *this* scan resolved to: the far ends it re-observed. Only
    /// candidates on interfaces the scan walked count, because candidates on other interfaces were
    /// read by an earlier scan and carry no evidence about this one.
    resolved_far_ends: HashSet<Uuid>,
    /// Far-end ports those neighbours resolved to, or re-advertised when already recorded. A port
    /// recorded from an advertisement has no walk to refresh it; this is its only evidence.
    re_observed_ports: HashSet<Uuid>,
    /// Management addresses those neighbours advertised. The range holding one is a range the scan
    /// found evidence in, even when no address row of the far end is filed under it.
    re_advertised_addresses: HashSet<IpAddr>,
}

mod connected_devices;
mod duplicate_ports;
mod forwarding_table;
mod inference;
mod reciprocal;

use crate::server::hosts::r#impl::attributes::HostOsValue;
use crate::server::hosts::r#impl::os::{HostOs, recog::RecogDatabase};
use crate::server::interface_neighbors::r#impl::base::{
    InterfaceNeighborCandidate, InterfaceNeighborEvidence, InterfaceNeighborRow, Neighbor,
};
use crate::server::interface_neighbors::service::DesiredNeighbor;
use crate::server::interfaces::r#impl::base::InterfaceBase;
use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
use crate::server::subnets::r#impl::inference::{UnplacedFarEnd, placeable_subnet};

use reciprocal::PortBinding;

/// Ports neighbours advertised for one far end: each port's name and MAC, whichever were sent.
type AdvertisedPorts = Vec<(Option<String>, Option<MacAddress>, AttributeSource)>;

/// A port a neighbour advertised on a far end resolved to a device but to no port of it: the far
/// end's host, the port's advertised name and MAC, whether a neighbour this scan walked advertised
/// it, and what heard the advertisement.
type AdvertisedPort = (Uuid, Option<String>, Option<String>, bool, AttributeSource);

impl HostService {
    // =========================================================================
    // LLDP link resolution
    // =========================================================================

    /// Resolve LLDP links for all interfaces in a site.
    ///
    /// Called by DiscoveryService when a discovery session completes successfully.
    /// This resolves LLDP neighbor data (chassis ID, port ID) to actual database
    /// entity references via the Neighbor enum.
    ///
    /// Resolution states:
    /// - Full resolution: Both host and port identified → `Neighbor::Interface(id)`
    /// - Partial resolution: Only host identified → `Neighbor::Host(id)`
    ///
    /// Returns the statistics and the operator-facing summary of what could not be placed.
    /// Resolve every neighbour once, and report the far ends nothing could place.
    ///
    /// Split out from [`Self::resolve_lldp_links`] so it can be run a second time after far-end
    /// subnets and hosts have been minted: those hosts are resolvable the moment they exist, and
    /// re-running here is the difference between a link appearing now and appearing after the next
    /// scan.
    ///
    /// GH #701: a port can carry several candidates now, so this loops per candidate (grouped by
    /// interface where interface-level context — existing bindings, `fdb_macs`, host id — is
    /// needed) and writes every interface's desired adjacency set in one
    /// `reconcile_neighbors` call, rather than one `interface.base.neighbor` field write each.
    async fn resolve_neighbours_once(
        &self,
        site_id: Uuid,
        scan_time: DateTime<Utc>,
        run_interface_ids: &HashSet<Uuid>,
    ) -> Result<NeighbourPass> {
        let resolver = self.lldp_inventory_snapshot(site_id).await?;

        // The instant before which neighbour evidence counts as stale, from the site's own
        // window — the same helper the `?stale=` list filter uses, so a link and a host cannot
        // disagree about what stale means. A site that no longer exists yields no cutoff, and
        // the fallback makes every row read current: an orphaned FK must never tear bindings down.
        let evidence_cutoff = self
            .site_service
            .stale_cutoffs(&[site_id])
            .await?
            .into_iter()
            .find(|(id, _)| *id == site_id)
            .map(|(_, cutoff)| cutoff)
            .unwrap_or(DateTime::<Utc>::MIN_UTC);

        // Who names whom, and which of those pairs are unambiguous in both directions. Computed
        // before anything is written, because it is the authority both for the reciprocal tier
        // below and for deciding whether an existing MAC-matched binding still stands.
        let adjacency = self
            .build_neighbor_adjacency(site_id, &resolver, evidence_cutoff)
            .await?;
        let reciprocal = adjacency.reciprocal;
        let host_of = adjacency.host_of;
        let candidates_by_interface = adjacency.candidates;
        let interfaces = adjacency.interfaces;

        // Existing resolved rows, batched once for the whole pass rather than per interface.
        let interface_ids: Vec<Uuid> = interfaces.iter().map(|i| i.id).collect();
        let mut existing_by_interface = self
            .interface_neighbor_service
            .resolved_for_interfaces(&interface_ids)
            .await?;

        // Every already-bound far-end port, in one query rather than one each: its host is what
        // `reciprocal`/`re_examine_port_binding` key on, and its MAC is what the latter checks.
        let bound_ids: Vec<Uuid> = existing_by_interface
            .values()
            .flatten()
            .filter_map(|row| row.neighbor.interface_id())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let mut bound_ports: HashMap<Uuid, Interface> = HashMap::new();
        if !bound_ids.is_empty() {
            let filter = StorableFilter::<Interface>::new_from_entity_ids(&bound_ids).live();
            for bound in self.interface_service.get_all(filter).await? {
                bound_ports.insert(bound.id, bound);
            }
        }

        let mut stats = LldpResolutionStats::default();
        let mut warnings: Vec<DiscoveryWarning> = Vec::new();
        // Far ends that told us where they live and still matched nothing. Pooled across the whole
        // site rather than per device: two switches naming far ends in one range must produce
        // one subnet, and only the server sees both.
        let mut unplaced: Vec<UnplacedFarEnd> = Vec::new();
        // (host, advertised port name, advertised port MAC) for far ends resolved to a device but
        // to no port of it. Collected here and acted on after the loop rather than mid-tier, so the
        // resolution pass stays a read of identities and a write of neighbours.
        let mut advertised_ports: Vec<AdvertisedPort> = Vec::new();
        // (host, the system description its LLDP advertisement carried), acted on after the loop for
        // the same reason.
        let mut advertised_os: Vec<(Uuid, String)> = Vec::new();
        let mut reopened = 0usize;
        let mut rebound = 0usize;
        let mut resolved_far_ends: HashSet<Uuid> = HashSet::new();
        let mut re_observed_ports: HashSet<Uuid> = HashSet::new();
        let mut re_advertised_addresses: HashSet<IpAddr> = HashSet::new();

        let mut resolved_links: HashMap<Uuid, Vec<DesiredNeighbor>> = HashMap::new();

        for interface in &interfaces {
            let candidates = candidates_by_interface
                .get(&interface.id)
                .cloned()
                .unwrap_or_default();
            let existing_rows = existing_by_interface
                .remove(&interface.id)
                .unwrap_or_default();

            // Seed with every currently-stored adjacency, keyed by remote host — "stale beats
            // deleted": a remote host this pass gets no chance to re-confirm (no live candidate
            // names it any more) is carried forward unchanged rather than dropped, the same
            // direction `create.rs`'s interface prune takes when a scan is incomplete.
            let mut desired: HashMap<Uuid, DesiredNeighbor> = HashMap::new();
            for row in &existing_rows {
                let remote_host_id = match row.neighbor {
                    Neighbor::Interface(id) => bound_ports.get(&id).map(|port| port.base.host_id),
                    Neighbor::Host(id) => Some(id),
                };
                if let Some(remote_host_id) = remote_host_id {
                    desired.insert(
                        remote_host_id,
                        DesiredNeighbor {
                            neighbor: row.neighbor,
                            seen_at: row.neighbor_seen_at,
                            source: row.source,
                        },
                    );
                }
            }

            // A row that already names a port is re-examined rather than resolved: it is not a
            // link that failed, it is one that may have been placed on a MAC the far end repeats
            // across every port, which looks authoritative and is not.
            // A person-set row is not this pass's to re-examine.
            for row in existing_rows
                .iter()
                .filter(|r| r.neighbor.is_full_resolution() && r.source != AttributeSource::Manual)
            {
                let bound_id = row.neighbor.interface_id().expect("full resolution");
                let Some(bound) = bound_ports.get(&bound_id) else {
                    continue;
                };
                let remote_host_id = bound.base.host_id;
                match self
                    .re_examine_port_binding(interface, bound, &candidates, &reciprocal, &resolver)
                    .await?
                {
                    PortBinding::Stands => {}
                    PortBinding::Rebind(paired) => {
                        rebound += 1;
                        desired.insert(
                            remote_host_id,
                            DesiredNeighbor {
                                neighbor: Neighbor::Interface(paired),
                                seen_at: row.neighbor_seen_at,
                                source: row.source,
                            },
                        );
                    }
                    // Downgraded to the far-end device, which was never in doubt, and then run
                    // through the tiers below in this same pass so a tier that *can* name a port
                    // gets its turn immediately rather than a scan later.
                    PortBinding::Reopen(remote_host_id) => {
                        reopened += 1;
                        desired.insert(
                            remote_host_id,
                            DesiredNeighbor {
                                neighbor: Neighbor::Host(remote_host_id),
                                seen_at: row.neighbor_seen_at,
                                source: row.source,
                            },
                        );
                    }
                }
            }

            // Resolve every candidate independently. Two candidates naming the same remote host
            // (an LLDP entry and a CDP entry for one device) both contribute to the *same*
            // adjacency — `desired` is keyed by remote host, so the second one to resolve wins the
            // slot, which is fine: they describe one link, not two.
            for candidate in &candidates {
                let evidence = &candidate.base.evidence;
                if evidence.lldp_chassis_id.is_none()
                    && evidence.cdp_device_id.is_none()
                    && evidence.cdp_address.is_none()
                {
                    continue;
                }

                stats.total += 1;

                let resolved_neighbor = if let Some(ref chassis_id) = evidence.lldp_chassis_id {
                    let host = host_of
                        .get(&candidate.id)
                        .cloned()
                        .unwrap_or(IdentityResolution::NoStrategy);
                    if let Some(reason) = UnresolvedReason::from_resolution(&host) {
                        warnings.extend(unmatched_neighbour_warning(
                            interface,
                            evidence,
                            chassis_id.identifier(),
                            evidence.lldp_sys_name.clone(),
                            &reason,
                        ));
                        unplaced.extend(unplaced_far_end(interface, evidence, &reason));
                    }
                    match stats.record_host(host) {
                        None => None,
                        Some(host_id) => {
                            let port = match evidence.lldp_port_id {
                                Some(ref port_id) => {
                                    port_id.resolve_interface_id(&resolver, host_id).await
                                }
                                None => IdentityResolution::NoStrategy,
                            };
                            // Last resort: the port *description*.
                            let port = match port {
                                IdentityResolution::Resolved(id) => {
                                    IdentityResolution::Resolved(id)
                                }
                                unresolved => match evidence.lldp_port_desc.as_deref() {
                                    Some(desc) if !desc.trim().is_empty() => {
                                        match resolver.find_interface_by_name(desc, host_id).await {
                                            Some(id) => IdentityResolution::Resolved(id),
                                            None => unresolved,
                                        }
                                    }
                                    _ => unresolved,
                                },
                            };
                            let port = match HostService::pair_reciprocally(
                                &port,
                                interface.id,
                                host_id,
                                &reciprocal,
                            ) {
                                Some(paired) => {
                                    stats.ports_resolved_reciprocal += 1;
                                    paired
                                }
                                None => port,
                            };
                            if let Some(reason) = UnresolvedReason::from_resolution(&port) {
                                warnings.push(unresolved_port_warning(
                                    interface,
                                    evidence,
                                    host_id,
                                    evidence.lldp_port_id.as_ref().map(|p| format!("{p:?}")),
                                    reason,
                                ));
                            }
                            Some((host_id, stats.record_port(port, host_id)))
                        }
                    }
                } else if let Some(ref device_id) = evidence.cdp_device_id {
                    let host = host_of
                        .get(&candidate.id)
                        .cloned()
                        .unwrap_or(IdentityResolution::NoStrategy);
                    if let Some(reason) = UnresolvedReason::from_resolution(&host) {
                        warnings.extend(unmatched_neighbour_warning(
                            interface,
                            evidence,
                            device_id.clone(),
                            None,
                            &reason,
                        ));
                        unplaced.extend(unplaced_far_end(interface, evidence, &reason));
                    }
                    match stats.record_host(host) {
                        None => None,
                        Some(host_id) => {
                            let port = match evidence.cdp_port_id {
                                Some(ref port_id) => IdentityResolution::found(
                                    resolver.find_interface_by_name(port_id, host_id).await,
                                ),
                                None => IdentityResolution::NoStrategy,
                            };
                            let port = match HostService::pair_reciprocally(
                                &port,
                                interface.id,
                                host_id,
                                &reciprocal,
                            ) {
                                Some(paired) => {
                                    stats.ports_resolved_reciprocal += 1;
                                    paired
                                }
                                None => port,
                            };
                            if let Some(reason) = UnresolvedReason::from_resolution(&port) {
                                warnings.push(unresolved_port_warning(
                                    interface,
                                    evidence,
                                    host_id,
                                    evidence
                                        .cdp_port_id
                                        .as_ref()
                                        .map(|id| format!("CdpPortId({id:?})")),
                                    reason,
                                ));
                            }
                            Some((host_id, stats.record_port(port, host_id)))
                        }
                    }
                } else {
                    // Admitted by the loop only because `cdp_address` is set. It is a management
                    // address, so it names no *port* — but it does name a device.
                    let host = host_of
                        .get(&candidate.id)
                        .cloned()
                        .unwrap_or(IdentityResolution::NoStrategy);
                    if let Some(reason) = UnresolvedReason::from_resolution(&host) {
                        warnings.extend(unmatched_neighbour_warning(
                            interface,
                            evidence,
                            evidence
                                .cdp_address
                                .map(|addr| addr.to_string())
                                .unwrap_or_default(),
                            None,
                            &reason,
                        ));
                        unplaced.extend(unplaced_far_end(interface, evidence, &reason));
                    }
                    stats
                        .record_host(host)
                        .map(|host_id| (host_id, Neighbor::Host(host_id)))
                };

                if let Some((host_id, neighbor)) = resolved_neighbor {
                    let in_run = run_interface_ids.contains(&interface.id);
                    if in_run {
                        resolved_far_ends.insert(host_id);
                        if let Some(port_id) = neighbor.interface_id() {
                            re_observed_ports.insert(port_id);
                        }
                        re_advertised_addresses.extend(
                            evidence
                                .lldp_mgmt_addr
                                .into_iter()
                                .chain(evidence.cdp_address),
                        );
                    }
                    // Evidence freshness for this adjacency = when this candidate's evidence was
                    // last confirmed by a scan (its `created_at` — see
                    // `InterfaceNeighborService::replace_candidates_from_discovery`).
                    let seen_at = Some(candidate.created_at);
                    // The neighbour names the device and none of its ports, and the forwarding table
                    // still places the device on the stored one. Replaced with the device, the link
                    // was written back to the port by the forwarding-table pass on every scan.
                    let placed_by_table = desired.get(&host_id).filter(|stored| {
                        !neighbor.is_full_resolution()
                            && stored.source == AttributeSource::ForwardingTable
                            && stored
                                .neighbor
                                .interface_id()
                                .and_then(|id| bound_ports.get(&id))
                                .is_some_and(|port| interface.has_learned(port))
                    });
                    let link = match placed_by_table {
                        Some(stored) => DesiredNeighbor {
                            seen_at: stored.seen_at.max(seen_at),
                            ..*stored
                        },
                        None => DesiredNeighbor {
                            neighbor,
                            seen_at,
                            source: evidence.evidence_source,
                        },
                    };
                    desired.insert(host_id, link);

                    if let Some(sys_desc) = &evidence.lldp_sys_desc {
                        advertised_os.push((host_id, sys_desc.clone()));
                    }

                    // Resolved to a device but to no port of it. The advertisement still names
                    // that port, and for a device nothing can walk that is the only description
                    // of it there will ever be.
                    if let Neighbor::Host(host_id) = neighbor {
                        let port = evidence.advertised_far_end_port();
                        if port.name.is_some() || port.mac.is_some() {
                            advertised_ports.push((
                                host_id,
                                port.name.map(str::to_string),
                                port.mac.map(str::to_string),
                                in_run,
                                evidence.evidence_source,
                            ));
                        }
                    }
                }
            }

            resolved_links.insert(interface.id, desired.into_values().collect());
        }
        self.interface_neighbor_service
            .reconcile_neighbors(site_id, &resolved_links, scan_time, None)
            .await?;

        let (recorded_port_ids, re_advertised_ports) = self
            .record_advertised_far_end_ports(site_id, advertised_ports, scan_time)
            .await;
        re_observed_ports.extend(re_advertised_ports);
        self.record_advertised_far_end_os(advertised_os).await;

        tracing::info!(
            site_id = %site_id,
            total = stats.total,
            hosts_resolved = stats.hosts_resolved,
            ports_resolved = stats.ports_resolved,
            ports_resolved_reciprocal = stats.ports_resolved_reciprocal,
            // The five per-reason failure counters this line used to carry are now exactly the
            // count of their `DiscoveryWarning`s, and two sources for one number can only
            // disagree. `host_no_strategy` stays because nothing warns on it: it counts the
            // `cdp_address`-only rows there was never anything to resolve in.
            host_no_strategy = stats.host_no_strategy,
            reopened,
            rebound,
            recorded_ports = recorded_port_ids.len(),
            "LLDP/CDP link resolution complete"
        );

        Ok(NeighbourPass {
            stats,
            warnings,
            unplaced,
            recorded_port_ids,
            resolved_far_ends,
            re_observed_ports,
            re_advertised_addresses,
        })
    }

    /// Resolve LLDP links for all interfaces in a site, inferring what is missing.
    ///
    /// Three passes at most. The first resolves what it can and collects the far ends that told us
    /// where they live and still matched nothing; those become subnets and hosts. A pass runs again
    /// whenever the one before it created something to resolve against: hosts minted from it, or
    /// ports recorded on a far end from its neighbours' advertisements (GH #717). Without that, a
    /// neighbour naming a port recorded at the end of a pass drew to the device rather than the
    /// port until the next scan. A minted far end takes all three: minted, then its other
    /// advertised ports recorded, then bound.
    ///
    /// The last pass's findings *replace* the earlier ones rather than adding to them. A far end
    /// that resolves once its host exists is no longer an unmatched neighbour, and reporting both
    /// would tell an operator that the same devices are missing and were just added.
    pub async fn resolve_lldp_links(
        &self,
        site_id: Uuid,
        scan_time: DateTime<Utc>,
        run: &ScannedEntityIds,
    ) -> Result<LldpResolutionOutcome> {
        /// Re-runs never mint, and a port is recorded once, so passes settle on their own. The cap
        /// bounds the request should one not; a port it leaves unbound binds on the next scan.
        const MAX_RERUNS: usize = 2;

        let mut run_interface_ids: HashSet<Uuid> = run.interface_ids.iter().copied().collect();

        // First, so a port stored twice is one row when the passes below resolve links onto it.
        let mut merged_ports: Vec<Uuid> = Vec::new();
        for merge in self.merge_duplicate_ports(site_id).await {
            if run_interface_ids.contains(&merge.duplicate) {
                run_interface_ids.insert(merge.kept);
                merged_ports.push(merge.kept);
            }
        }

        let mut first = self
            .resolve_neighbours_once(site_id, scan_time, &run_interface_ids)
            .await?;

        // The plan's host limit, built the way the daemon batch path builds it
        // (`DaemonService::process_discovery_entities`). Minting runs outside both existing gates,
        // so without this it would quietly outrun the limit while still counting towards the number
        // a customer is shown on their dashboard and in their usage email.
        let limit_ctx = self.host_limit_context(site_id).await;

        let unplaced = std::mem::take(&mut first.unplaced);
        let inferred = self
            .infer_far_end_subnets(site_id, unplaced, limit_ctx.as_ref(), scan_time)
            .await?;

        let mut observed = inferred.observed;
        observed.merge(ScannedEntityIds {
            interface_ids: merged_ports,
            ..Default::default()
        });
        // A pass that created nothing has nothing new to resolve against, whatever the standing
        // report says about ranges awaiting confirmation.
        let mut rerun = !observed.host_ids.is_empty() || !first.recorded_port_ids.is_empty();
        // Unioned across passes: a far end minted above first resolves in a re-run.
        let mut resolved_far_ends = std::mem::take(&mut first.resolved_far_ends);
        let mut re_observed_ports = std::mem::take(&mut first.re_observed_ports);
        let mut re_advertised_addresses = std::mem::take(&mut first.re_advertised_addresses);
        observed.merge(ScannedEntityIds {
            interface_ids: std::mem::take(&mut first.recorded_port_ids),
            ..Default::default()
        });
        let mut last = first;
        for _ in 0..MAX_RERUNS {
            if !rerun {
                break;
            }
            last = self
                .resolve_neighbours_once(site_id, scan_time, &run_interface_ids)
                .await?;
            rerun = !last.recorded_port_ids.is_empty();
            resolved_far_ends.extend(std::mem::take(&mut last.resolved_far_ends));
            re_observed_ports.extend(std::mem::take(&mut last.re_observed_ports));
            re_advertised_addresses.extend(std::mem::take(&mut last.re_advertised_addresses));
            observed.merge(ScannedEntityIds {
                interface_ids: std::mem::take(&mut last.recorded_port_ids),
                ..Default::default()
            });
        }

        // Far-end ports this scan's neighbours bound to or advertised again. A port recorded from
        // an advertisement has no walk to refresh it, so this is the only way it is ever seen.
        if !re_observed_ports.is_empty() {
            let ports: Vec<Uuid> = re_observed_ports.into_iter().collect();
            let refreshed = self
                .interface_service
                .refresh_observed(
                    StorableFilter::<Interface>::new_from_entity_ids(&ports),
                    scan_time,
                )
                .await?;
            observed.merge(ScannedEntityIds {
                interface_ids: refreshed.iter().map(|i| i.id).collect(),
                ..Default::default()
            });
        }

        // The ranges holding the management addresses this scan's neighbours advertised. A far end
        // can carry no address row of its own (minted before its range existed), and the range is
        // still where the scan found it.
        if !re_advertised_addresses.is_empty() {
            let live = self
                .subnet_service
                .get_all(StorableFilter::<Subnet>::new_from_site_ids(&[site_id]).live())
                .await?;
            let ranges: Vec<Uuid> = re_advertised_addresses
                .into_iter()
                .filter_map(|address| placeable_subnet(&live, address).map(|s| s.id))
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if !ranges.is_empty() {
                let refreshed = self
                    .subnet_service
                    .refresh_observed(
                        StorableFilter::<Subnet>::new_from_entity_ids(&ranges),
                        scan_time,
                    )
                    .await?;
                observed.merge(ScannedEntityIds {
                    found_subnet_ids: refreshed.iter().map(|s| s.id).collect(),
                    ..Default::default()
                });
            }
        }

        // Far ends this scan's neighbours re-advertised. Hosts the daemon submitted are already
        // refreshed and reported, and those minted above are already in `observed`.
        let re_observed: Vec<Uuid> = resolved_far_ends
            .into_iter()
            .filter(|id| !run.host_ids.contains(id) && !observed.host_ids.contains(id))
            .collect();
        observed.merge(
            self.refresh_re_observed_far_ends(&re_observed, scan_time)
                .await?,
        );

        let mut warnings = last.warnings;
        warnings.extend(inferred.warnings);
        Ok(LldpResolutionOutcome {
            stats: last.stats,
            warnings,
            observed,
        })
    }

    /// Advance Last seen on the Inferred far ends a neighbour re-advertised this scan, with their
    /// ports and addresses, and report them all as touched.
    ///
    /// Inferred only: a device the daemon scanned is refreshed by its own submission, and one it
    /// failed to reach is not "seen" because a switch still lists it. Children with the host,
    /// because the digest judges each child of an observed host by its own Last seen, and a
    /// refreshed host with stale ports would be reported as losing them.
    async fn refresh_re_observed_far_ends(
        &self,
        host_ids: &[Uuid],
        scan_time: DateTime<Utc>,
    ) -> Result<ScannedEntityIds> {
        if host_ids.is_empty() {
            return Ok(ScannedEntityIds::default());
        }
        let far_end_ids: Vec<Uuid> = self
            .get_all(StorableFilter::<Host>::new_from_entity_ids(host_ids).live())
            .await?
            .into_iter()
            .filter(|host| matches!(host.base.source, EntitySource::Inferred { .. }))
            .map(|host| host.id)
            .collect();
        if far_end_ids.is_empty() {
            return Ok(ScannedEntityIds::default());
        }

        ObservationRefresher::<Host>::refresh_observed(
            self,
            StorableFilter::<Host>::new_from_entity_ids(&far_end_ids),
            scan_time,
        )
        .await?;
        let interfaces = self
            .interface_service
            .refresh_observed(
                StorableFilter::<Interface>::new_from_host_ids(&far_end_ids),
                scan_time,
            )
            .await?;
        let ip_addresses = self
            .ip_address_service
            .refresh_observed(
                StorableFilter::<IPAddress>::new_from_host_ids(&far_end_ids),
                scan_time,
            )
            .await?;
        let ports = self
            .port_service
            .refresh_observed(
                StorableFilter::<Port>::new_from_host_ids(&far_end_ids),
                scan_time,
            )
            .await?;

        Ok(ScannedEntityIds {
            host_ids: far_end_ids,
            interface_ids: interfaces.iter().map(|i| i.id).collect(),
            ip_address_ids: ip_addresses.iter().map(|i| i.id).collect(),
            port_ids: ports.iter().map(|p| p.id).collect(),
            ..Default::default()
        })
    }

    /// Advance Last seen on the subnets holding an address this scan touched, and return them.
    ///
    /// A daemon reports the address but not the range it is filed under, so a range found only
    /// through its addresses (an IPv6 prefix, a neighbour-inferred range) never refreshed and never
    /// carried the scan's discovery FKs. The caller files these as found, not swept.
    pub async fn refresh_subnets_of_addresses(
        &self,
        ip_address_ids: &[Uuid],
        scan_time: DateTime<Utc>,
    ) -> Result<Vec<Uuid>> {
        if ip_address_ids.is_empty() {
            return Ok(Vec::new());
        }
        let subnet_ids: Vec<Uuid> = self
            .ip_address_service
            .get_all(StorableFilter::<IPAddress>::new_from_entity_ids(ip_address_ids).live())
            .await?
            .into_iter()
            .map(|ip| ip.base.subnet_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if subnet_ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .subnet_service
            .refresh_observed(
                StorableFilter::<Subnet>::new_from_entity_ids(&subnet_ids),
                scan_time,
            )
            .await?
            .into_iter()
            .map(|subnet| subnet.id)
            .collect())
    }

    /// Give a far end every port its neighbours advertised, where nothing else has ever described
    /// one.
    ///
    /// A device that answers only its system MIB has no ifTable to read, so it draws in L2 as a
    /// container with nothing in it — a box with a name and no ports, which reads as a rendering
    /// fault rather than as "this device tells us nothing about itself". The neighbours that named
    /// it *did* say which port each answers on, and for such a device those are the only
    /// descriptions of its ports there will ever be. All of them, not the first: a port list of one
    /// out of six reads as "this device has one port" (GH #717).
    ///
    /// **Only while the host has no walked port**, meaning no live row with an `if_index`. A walked
    /// row is the device describing itself, and an advertisement beside it risks a phantom: a
    /// device that advertises `1` while its own ifTable calls the port `Gi0/1`. Rows this function
    /// (or far-end minting) wrote carry no `if_index`, so they do not stop a later pass adding a
    /// port a new neighbour names.
    ///
    /// Deduplicated per host by port name, or by MAC for a port advertised only by MAC, both within
    /// the pass and against rows already stored. That makes repeat passes idempotent, and keeps a
    /// second insert off the live `(host_id, if_name)` unique index.
    ///
    /// Should the device later be walked properly, the walk updates each synthesised row whose
    /// `if_name` it reports, and the authoritative-walk prune in `create_with_children` removes the
    /// rest, however many there are.
    ///
    /// Distinct from the minting path, which builds these for a host that did not exist. Here the
    /// host is real and already resolved; only its ports are missing.
    ///
    /// Returns the ports it recorded, and the already-recorded ports this scan's neighbours
    /// advertised again (`in_run`). The caller reports both as touched by this scan; only recorded
    /// ones mean another pass has something new to bind.
    async fn record_advertised_far_end_ports(
        &self,
        site_id: Uuid,
        advertised: Vec<AdvertisedPort>,
        scan_time: DateTime<Utc>,
    ) -> (Vec<Uuid>, Vec<Uuid>) {
        let mut recorded_ids = Vec::new();
        let mut re_advertised_ids = Vec::new();
        let mut by_host: HashMap<Uuid, AdvertisedPorts> = HashMap::new();
        // Ports a neighbour this scan walked advertised, per host: evidence the port is still there.
        let mut in_run_keys: HashMap<Uuid, HashSet<AdvertisedPortKey>> = HashMap::new();
        for (host_id, name, mac, in_run, source) in advertised {
            let mac = mac.as_deref().and_then(|m| m.parse::<MacAddress>().ok());
            if name.is_some() || mac.is_some() {
                if in_run && let Some(key) = AdvertisedPortKey::of(name.as_deref(), mac) {
                    in_run_keys.entry(host_id).or_default().insert(key);
                }
                by_host
                    .entry(host_id)
                    .or_default()
                    .push((name, mac, source));
            }
        }

        let far_ends: Vec<Uuid> = by_host.keys().copied().collect();
        let mut stored = match self.interface_service.get_for_hosts(&far_ends, None).await {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(
                    site_id = %site_id,
                    error = %e,
                    "Could not tell which far ends already have ports; recording none"
                );
                return (recorded_ids, re_advertised_ids);
            }
        };

        for (host_id, ports) in by_host {
            let existing = stored.remove(&host_id).unwrap_or_default();
            // The device has described itself, which beats any advertisement about it.
            if existing.iter().any(|row| row.base.if_index.is_some()) {
                continue;
            }

            if let Some(keys) = in_run_keys.get(&host_id) {
                re_advertised_ids.extend(
                    existing
                        .iter()
                        .filter(|row| {
                            AdvertisedPortKey::of(
                                row.base.if_name.as_deref(),
                                mac_of(&row.base.mac_address),
                            )
                            .is_some_and(|key| keys.contains(&key))
                        })
                        .map(|row| row.id),
                );
            }

            let mut recorded: HashSet<AdvertisedPortKey> = existing
                .iter()
                .filter_map(|row| {
                    AdvertisedPortKey::of(
                        row.base.if_name.as_deref(),
                        mac_of(&row.base.mac_address),
                    )
                })
                .collect();

            for (name, mac_address, source) in ports {
                let Some(key) = AdvertisedPortKey::of(name.as_deref(), mac_address) else {
                    continue;
                };
                let descr = match &key {
                    AdvertisedPortKey::Name(name) => name.clone(),
                    AdvertisedPortKey::Mac(mac) => mac.to_string(),
                };
                if !recorded.insert(key) {
                    continue;
                }

                let mut interface = Interface::new(InterfaceBase {
                    site_id,
                    host_id,
                    if_descr: Some(descr),
                    if_name: name,
                    // The port id a neighbour advertised for itself. Announced on a link anything
                    // could have spoken on, not something we asked the far end for.
                    mac_address: mac_address.map(|m| {
                        MacEvidence::new(MacEvidenceValue(m), AttributeSource::LldpChassisId)
                    }),
                    interface_source: source,
                    ..Default::default()
                });
                // The scan's timestamp, not the wall clock, so the port falls inside the window
                // of the scan that recorded it, as every other entity of that scan does.
                interface.refresh_scan_timestamps(scan_time);
                interface.originate_scan_timestamps(scan_time);

                match self
                    .interface_service
                    .create(interface, AuthenticatedEntity::System)
                    .await
                {
                    Ok(created) => recorded_ids.push(created.id),
                    Err(e) => tracing::warn!(
                        host_id = %host_id,
                        error = %e,
                        "Could not record the port a neighbour named for a far end"
                    ),
                }
            }
        }

        (recorded_ids, re_advertised_ids)
    }

    /// Name an OS for each far end from the system description its LLDP advertisement carried.
    ///
    /// `lldpRemSysDesc` is the device's own sysDescr, but it was announced on a link anything could
    /// have spoken on and the OS is our match of it, so it lands at the inferred tier: an OS read off
    /// the device itself keeps its value. A host this cannot read or update is logged and skipped;
    /// the next pass offers the same description again.
    async fn record_advertised_far_end_os(&self, advertised: Vec<(Uuid, String)>) {
        let mut by_host: HashMap<Uuid, HostOs> = HashMap::new();
        for (host_id, sys_desc) in advertised {
            if let Some(os) = RecogDatabase::SnmpSysDescr.os(&sys_desc) {
                by_host.entry(host_id).or_insert(os);
            }
        }

        for (host_id, os) in by_host {
            let mut host = match self.get_by_id(&host_id).await {
                Ok(Some(host)) => host,
                Ok(None) => continue,
                Err(e) => {
                    tracing::warn!(host_id = %host_id, error = %e, "Could not read a far end to record its advertised OS");
                    continue;
                }
            };
            let offered = Attributed::new(HostOsValue(os), AttributeSource::LldpSysDescMatch);
            if !Attributed::apply(&mut host.base.os, offered) {
                continue;
            }
            if let Err(e) = self
                .update(
                    &mut host,
                    AuthenticatedEntity::System,
                    UpdateReason::HostOsAdvertisedOverLldp,
                )
                .await
            {
                tracing::warn!(host_id = %host_id, error = %e, "Could not record the OS a far end advertised over LLDP");
            }
        }
    }

    /// Read this site's identity columns once, for the pass to resolve against.
    ///
    /// The pass asks the same few questions per neighbour-bearing interface, and answering each
    /// with its own query made it scale with round-trips: ~330 ms on 145 interfaces, and the
    /// completion request is what waits for it. Three loads replace thousands of round-trips.
    ///
    /// Safe to hold across the whole pass because every lookup keys on an identity column, and
    /// resolution now writes to `interface_neighbor_interfaces`/`interface_neighbor_hosts` rather
    /// than to any column this snapshot reads.
    async fn lldp_inventory_snapshot(&self, site_id: Uuid) -> Result<LldpInventorySnapshot> {
        let site = [site_id];
        let hosts = self
            .get_all(StorableFilter::<Host>::new_from_site_ids(&site).live())
            .await?;
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&site).live())
            .await?;
        let addresses = self
            .ip_address_service
            .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&site).live())
            .await?;

        Ok(LldpInventorySnapshot::new(&hosts, &interfaces, &addresses))
    }

    /// How many interfaces on this site advertise a neighbour.
    ///
    /// Only for the warning raised when resolution is cut short, which is why it costs a query
    /// rather than being threaded out of the pass: on every other completion the pass returns
    /// normally and nothing asks. Best-effort — a warning that cannot say "how many" is still
    /// worth raising, so a failure here reports zero rather than suppressing the warning.
    pub async fn neighbour_bearing_interface_count(&self, site_id: Uuid) -> u32 {
        self.interface_neighbor_service
            .candidates_for_site(site_id)
            .await
            .map(|candidates| {
                candidates
                    .iter()
                    .map(|c| c.base.interface_id)
                    .collect::<HashSet<_>>()
                    .len() as u32
            })
            .unwrap_or(0)
    }

    /// Interfaces with an unresolved single-MAC FDB entry — cheaper than `resolve_fdb_links`
    /// itself since it never fetches or hydrates a row. Only for the warning raised when
    /// resolution is cut short, the same reasoning as `neighbour_bearing_interface_count` above.
    pub async fn unresolved_fdb_interface_count(&self, site_id: Uuid) -> u32 {
        self.interface_service
            .storage()
            .count(StorableFilter::<Interface>::new_for_unresolved_fdb_in_site(
                site_id,
            ))
            .await
            .unwrap_or(0) as u32
    }

    /// Resolve FDB (bridge forwarding database) single-MAC ports to neighbor links.
    /// Called after resolve_lldp_links — only processes ports without LLDP/CDP data
    /// that have exactly one learned MAC address (direct physical connection).
    pub async fn resolve_fdb_links(&self, site_id: Uuid, scan_time: DateTime<Utc>) -> Result<u32> {
        // First, so a device known only to its switch is a host this pass can place.
        self.mint_forwarding_table_hosts(site_id, scan_time).await?;
        // Then a port on each known device the table reaches without one, so links end on a port.
        self.mint_forwarding_table_ports(site_id, scan_time).await?;

        let resolver = LldpResolverImpl::new(
            self.interface_service.clone(),
            self.ip_address_service.clone(),
            self.storage.clone(),
        );

        // Where the topology places each MAC. A single-MAC port that is not that place gets no
        // stored link, so it is not drawn twice: once from the row and once from the port the
        // topology chose (a controller's client list, or the port with the fewest MACs).
        let interfaces = self
            .interface_service
            .get_all(StorableFilter::<Interface>::new_from_site_ids(&[site_id]).live())
            .await?;
        let placed = crate::server::topology::service::fdb::placed_ports(&interfaces);
        self.clear_displaced_fdb_links(site_id, &interfaces, &placed, scan_time)
            .await?;

        let filter = StorableFilter::<Interface>::new_for_unresolved_fdb_in_site(site_id);
        let unresolved = self.interface_service.get_all(filter).await?;

        let mut links: HashMap<Uuid, Vec<DesiredNeighbor>> = HashMap::new();

        for interface in unresolved {
            // The SQL filter above already restricts to exactly one learned MAC
            // (`jsonb_array_length(fdb_col) = 1`); this re-check is defense-in-depth against a
            // future filter regression, not a path a passing filter can reach.
            let mac = match interface.base.fdb_macs() {
                Some([mac]) => mac,
                _ => continue,
            };
            if mac
                .parse::<mac_address::MacAddress>()
                .ok()
                .and_then(|parsed| placed.get(&parsed))
                != Some(&interface.id)
            {
                continue;
            }

            // Try to find host by MAC. A MAC on more than one device names none of them, so an
            // ambiguous verdict leaves the row unresolved rather than picking a side.
            let IdentityResolution::Resolved(host_id) =
                resolver.find_host_by_mac(mac, site_id).await
            else {
                continue;
            };

            // Try full resolution (specific port). A far end that repeats one MAC across its ports
            // names no single port, so the link stays at device level rather than being attached to
            // whichever port the database returned first.
            let neighbor = match resolver.find_interface_by_mac(mac, host_id).await {
                IdentityResolution::Resolved(interface_id) => Neighbor::Interface(interface_id),
                _ => Neighbor::Host(host_id),
            };

            links.insert(
                interface.id,
                vec![DesiredNeighbor {
                    neighbor,
                    seen_at: Some(scan_time),
                    source: AttributeSource::ForwardingTable,
                }],
            );
        }
        self.interface_neighbor_service
            .reconcile_neighbors(site_id, &links, scan_time, None)
            .await?;
        let resolved_count = links.len() as u32;

        if resolved_count > 0 {
            tracing::debug!(
                site_id = %site_id,
                resolved = resolved_count,
                "FDB link resolution complete"
            );
        }

        Ok(resolved_count)
    }

    /// Delete the forwarding-table links an earlier pass stored on a single-MAC port that is no
    /// longer where its MAC is placed: an upstream uplink that learned only a client the
    /// controller has since listed on the downstream switch's port.
    ///
    /// Only a port whose every stored link this pass wrote (`ForwardingTable`) and which carries no
    /// LLDP/CDP evidence: links another pass resolved are that pass's to keep. A person-set link is
    /// never deleted (`reconcile_neighbors`).
    async fn clear_displaced_fdb_links(
        &self,
        site_id: Uuid,
        interfaces: &[Interface],
        placed: &HashMap<mac_address::MacAddress, Uuid>,
        scan_time: DateTime<Utc>,
    ) -> Result<()> {
        let mut rows_by_port: HashMap<Uuid, Vec<InterfaceNeighborRow>> = HashMap::new();
        for row in self
            .interface_neighbor_service
            .resolved_for_site(site_id, None)
            .await?
        {
            rows_by_port.entry(row.interface_id).or_default().push(row);
        }
        rows_by_port.retain(|_, rows| {
            rows.iter()
                .filter(|r| r.source != AttributeSource::Manual)
                .all(|r| r.source == AttributeSource::ForwardingTable)
                && rows
                    .iter()
                    .any(|r| r.source == AttributeSource::ForwardingTable)
        });
        if rows_by_port.is_empty() {
            return Ok(());
        }

        let with_evidence: HashSet<Uuid> = self
            .interface_neighbor_service
            .candidates_for_site(site_id)
            .await?
            .into_iter()
            .map(|c| c.base.interface_id)
            .collect();

        let by_id: HashMap<Uuid, &Interface> = interfaces.iter().map(|i| (i.id, i)).collect();
        let mut displaced: HashMap<Uuid, Vec<DesiredNeighbor>> = HashMap::new();
        for (port_id, _) in rows_by_port {
            if with_evidence.contains(&port_id) {
                continue;
            }
            let Some(port) = by_id.get(&port_id) else {
                continue;
            };
            let Some([mac]) = port.base.fdb_macs() else {
                continue;
            };
            let Some(placed_port) = mac
                .parse::<mac_address::MacAddress>()
                .ok()
                .and_then(|parsed| placed.get(&parsed))
            else {
                continue;
            };
            if *placed_port != port_id {
                displaced.insert(port_id, Vec::new());
            }
        }
        self.interface_neighbor_service
            .reconcile_neighbors(site_id, &displaced, scan_time, None)
            .await
    }
}

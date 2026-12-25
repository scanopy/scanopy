use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::shared::events::traits::{EntityEventFlags, EntityScope, Event};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    bindings::r#impl::base::{Binding, BindingType},
    credentials::service::CredentialService,
    daemons::{r#impl::base::Daemon, service::DaemonService},
    hosts::r#impl::{
        api::{
            BindingInput, ConflictBehavior, CreateHostRequest, HostResponse, IPAddressInput,
            InterfaceInput, InterfaceNeighboursInput, PortInput, ServiceInput, UpdateHostRequest,
        },
        attributes::{
            HostAssetTagValue, HostChassisIdValue, HostHostnameValue, HostManagementUrlValue,
            HostManufacturerValue, HostMatchedDeviceTypeAttributed, HostMatchedDeviceTypeValue,
            HostModelValue, HostOsValue, HostSerialNumberValue, HostSysContactValue,
            HostSysDescrValue, HostSysLocationValue, HostSysNameValue, HostSysObjectIdValue,
        },
        base::{Host, HostBase},
        name::{HostName, HostNameSources},
        virtualization::HostVirtualization,
    },
    interface_neighbors::{r#impl::base::Neighbor, service::InterfaceNeighborService},
    interfaces::{
        r#impl::base::{Interface, InterfaceDataComplete},
        service::InterfaceService,
    },
    ip_addresses::{
        r#impl::base::{IPAddress, mac_of},
        service::IPAddressService,
    },
    lldp::{
        IdentityResolution, LldpInventorySnapshot, LldpResolver,
        resolver::{LldpResolverImpl, port_named_by_mac},
    },
    organizations::service::OrganizationService,
    ports::{r#impl::base::Port, service::PortService},
    services::{
        r#impl::{base::Service, definitions::ServiceDefinitionExt},
        service::ServiceService,
    },
    shared::attribution::{self, AttributeSource, Attributed},
    shared::{
        entities::{ChangeTriggersTopologyStaleness, EntityDiscriminants},
        events::{
            bus::EventBus,
            types::{DeletionReason, EntityOperation, HostMatchedBy, UpdateReason},
        },
        position::resolve_and_validate_input_positions,
        services::traits::{CrudService, EventBusService},
        storage::{
            filter::StorableFilter,
            generic::GenericPostgresStorage,
            lock::{DEFAULT_LOCK_TIMEOUT, LockKey, MERGE_LOCK_TIMEOUT},
            traits::{Entity, PaginatedResult, Storable, Storage},
        },
        types::{
            api::ValidationError,
            entities::{EntitySource, EntitySourceDiscriminants, InferredVia},
        },
    },
    sites::service::SiteService,
    subnets::{r#impl::base::Subnet, service::SubnetService},
    tags::entity_tags::EntityTagService,
    vlans::service::VlanService,
};
use anyhow::{Error, Result, anyhow};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use mac_address::MacAddress;
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::Arc,
};
use strum::IntoDiscriminant;
use uuid::Uuid;

pub struct HostLimitContext {
    pub limit: u64,
    pub org_id: Uuid,
    pub org_site_ids: Vec<Uuid>,
    pub plan: crate::server::billing::types::base::BillingPlan,
}

pub struct HostService {
    storage: Arc<GenericPostgresStorage<Host>>,
    ip_address_service: Arc<IPAddressService>,
    port_service: Arc<PortService>,
    service_service: Arc<ServiceService>,
    interface_service: Arc<InterfaceService>,
    interface_neighbor_service: Arc<InterfaceNeighborService>,
    pub daemon_service: Arc<DaemonService>,
    credential_service: Arc<CredentialService>,
    subnet_service: Arc<SubnetService>,
    vlan_service: Arc<VlanService>,
    /// Reads the site's staleness window, which is what decides whether a link's neighbour
    /// evidence still counts. Via the service, never the storage layer.
    site_service: Arc<SiteService>,
    /// Reads the plan a site's organization is on, so minting a host for an unplaceable far end
    /// is gated by the same limit every other creation path is. Via the service, never storage.
    organization_service: Arc<OrganizationService>,
    event_bus: Arc<EventBus>,
    entity_tag_service: Arc<EntityTagService>,
    /// Reads the Network Tier tags, for the tier rows the host list computes.
    tag_service: Arc<crate::server::tags::service::TagService>,
    /// Reads the scan warnings that say which scan found an unconfirmed host.
    warning_service: Arc<crate::server::discovery_warnings::service::DiscoveryWarningService>,
}

impl EventBusService<Host> for HostService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, entity: &Host) -> Option<Uuid> {
        Some(entity.base.site_id)
    }
    fn get_organization_id(&self, _entity: &Host) -> Option<Uuid> {
        None
    }
}

#[async_trait]
impl CrudService<Host> for HostService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<Host>> {
        &self.storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        Some(&self.entity_tag_service)
    }

    /// Through [`Self::delete_host`], so a host deleted from the API deletes its services one by
    /// one: each publishes `Deleted` and deletes what it virtualizes.
    async fn delete(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<()> {
        self.delete_host(id, authentication, reason).await
    }

    /// Each host through [`Self::delete_host`]. One that an earlier delete in the batch already
    /// took with it (a guest of a deleted node) is skipped.
    async fn delete_many(
        &self,
        ids: &[Uuid],
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<usize> {
        let mut deleted = 0;
        for id in ids {
            if self.get_by_id(id).await?.is_some() {
                self.delete_host(id, authentication.clone(), reason.clone())
                    .await?;
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// Create a new host, or upsert if a matching host exists.
    ///
    /// This method uses `Host::eq` (ID comparison) to find existing hosts.
    /// For discovery workflows, `create_with_children` sets the incoming host's ID
    /// to match an existing host found via IP-address comparison, so this method
    /// will find the match and trigger `upsert_host()`.
    ///
    /// Upsert conditions:
    /// - Both hosts are from discovery (merges discovery metadata)
    /// - OR the IDs already match (handles re-discovery of known hosts)
    async fn create(&self, host: Host, authentication: AuthenticatedEntity) -> Result<Host> {
        // DB-level lock, scoped to the site: serializes the dedup in
        // `create_unlocked` across all backend instances. Keyed by site
        // (not host id) because two concurrent submissions of the same NEW
        // device carry distinct fresh UUIDs. Error paths release via Drop.
        //
        // NOTE: this ID-based dedup alone cannot catch two fresh-UUID
        // submissions of the same physical device — the IP/MAC natural-key
        // match lives in `create_with_children`, which holds this same lock
        // across match + create + IP insertion and therefore calls
        // `create_unlocked` directly.
        let dedup_guard = self
            .storage()
            .session_lock(
                LockKey::HostDedup {
                    site_id: host.base.site_id,
                },
                DEFAULT_LOCK_TIMEOUT,
            )
            .await?;
        let created = self.create_unlocked(host, authentication, None).await?;
        dedup_guard.release().await?;
        Ok(created)
    }

    async fn update(
        &self,
        updates: &mut Host,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<Host, Error> {
        let lock_guard = self
            .storage()
            .session_lock(LockKey::Host(updates.id), DEFAULT_LOCK_TIMEOUT)
            .await?;

        let current_host = self
            .get_by_id(&updates.id)
            .await?
            .ok_or_else(|| anyhow!("Host '{}' not found", updates.id))?;

        let updated = self.storage().update(updates).await?;
        self.publish_updated(&current_host, &updated, authentication, reason)
            .await;

        lock_guard.release().await?;
        Ok(updated)
    }
}

mod container_reports;
mod create;
mod delete;
mod detach;
mod discovery;
mod lifecycle;
pub(crate) mod mac_identity;
mod merge;
mod open_ports;
mod recreated_containers;
mod removed_guests;
mod same_device;
mod self_report;
mod stale_ports;
mod stored_services;
pub(crate) mod subnet_vlans;
mod tiers;
mod topology;
mod update;
mod virtualization_tree;

pub(crate) use same_device::{
    SameDevice, hosts_proven_same_device, inferred_hosts_sharing_chassis_id,
};
pub(crate) use tiers::TierMatches;

/// Statistics from LLDP link resolution.
///
/// What survives here are the counters no warning covers: the successes, and the one failure mode
/// that is not worth a warning. The five per-reason failure counters this used to carry are now
/// exactly the count of their `DiscoveryWarning`s, and keeping both would leave two sources for
/// one number that can silently disagree — with the warnings being the ones an operator can
/// actually read, since they reach the scan record rather than only the container log.
#[derive(Default, Debug)]
pub struct LldpResolutionStats {
    /// Total number of interfaces with unresolved LLDP data
    pub total: usize,
    /// Number of interfaces where remote host was resolved
    pub hosts_resolved: usize,
    /// Number of interfaces where remote port (interface) was resolved
    pub ports_resolved: usize,
    /// How many of `ports_resolved` were placed by the reciprocal-LLDP tier rather than by an
    /// identifier the far end advertised.
    ///
    /// Separated because it is the tier that carries the switch families reporting one chassis MAC
    /// across every port: a figure of zero on a network full of such devices says the pairing is
    /// not firing, which no other counter distinguishes from "nothing needed it".
    pub ports_resolved_reciprocal: usize,
    /// Neighbor advertised no identifier any strategy can look up.
    ///
    /// The only failure counter left, because it is the only one with no warning behind it: it
    /// counts the `cdp_address`-only rows there was never anything to resolve in, and a warning
    /// per one of those would bury the ones that mean something.
    pub host_no_strategy: usize,
}

/// A host as discovery stored it, plus the subnets that submission touched.
///
/// Server-side only, never on the wire. The daemon reports the entities it learns ids for, but
/// the subnets riding in a host request (container bridges, whose owner only resolves inside that
/// request) and the ranges the server places addresses into are stored here, out of its sight. The
/// caller latches these ids against the daemon so the scan's terminal update can stamp them with
/// the run's discovery FKs like every other entity it touched.
pub struct DiscoveredHost {
    pub host: HostResponse,
    /// Stored ids of the subnets this submission created, matched or placed addresses into.
    pub subnet_ids: Vec<Uuid>,
}

/// What one LLDP/CDP resolution pass produced.
///
/// The stats go to the summary log line; the warnings go onto the scan record the operator reads,
/// because a self-hosted operator has no other way to see why the physical view is sparse.
pub struct LldpResolutionOutcome {
    pub stats: LldpResolutionStats,
    /// One coded warning per far end that could not be placed, carrying the evidence needed to
    /// triage it. Coded like the daemon's, so both producers reach the same metric.
    pub warnings: Vec<DiscoveryWarning>,
    /// What this pass stored or re-observed for far ends nothing had scanned: minted hosts with
    /// their ports and addresses, far ends neighbours re-advertised (Last seen already advanced),
    /// the ports recorded from advertisements, and the ranges all of those sit in.
    ///
    /// The caller folds these into the session's scanned set before the scan record is written, so
    /// they pick up the discovery FKs and the digest entry every other entity of that scan gets.
    pub observed: crate::server::daemons::r#impl::api::ScannedEntityIds,
}

impl LldpResolutionStats {
    /// Record a remote-host resolution outcome, returning the host id when there is one.
    pub fn record_host(&mut self, host: IdentityResolution) -> Option<Uuid> {
        match host {
            IdentityResolution::Resolved(host_id) => {
                self.hosts_resolved += 1;
                Some(host_id)
            }
            IdentityResolution::NoStrategy => {
                self.host_no_strategy += 1;
                None
            }
            // Both reach the operator as a warning apiece rather than as a counter — see
            // `LldpNeighbourNotFound` and `LldpNeighbourAmbiguous`, which call for opposite
            // things: an identifier matching nothing is a device that was never discovered,
            // while one matching two is a device we have, twice over.
            IdentityResolution::NotFound | IdentityResolution::Ambiguous(_) => None,
        }
    }

    /// Record a remote-port resolution outcome against an already-known host, returning the
    /// neighbor to persist. Falling back to `Neighbor::Host` keeps the identification we do have.
    pub fn record_port(&mut self, port: IdentityResolution, host_id: Uuid) -> Neighbor {
        match port {
            IdentityResolution::Resolved(interface_id) => {
                self.ports_resolved += 1;
                Neighbor::Interface(interface_id)
            }
            // Each of the three is its own `LldpPort*` warning, which is where the distinction
            // between them now lives. Falling back to `Neighbor::Host` keeps the identification
            // we do have.
            IdentityResolution::NoStrategy
            | IdentityResolution::NotFound
            | IdentityResolution::Ambiguous(_) => Neighbor::Host(host_id),
        }
    }
}

/// Check whether a claimer's `(port_id, ip_address_id)` overlaps with an
/// Open Ports binding's `(port_id, ip_address_id)`.
/// Uses the same semantics as `partition_conflicting_bindings`:
/// None (all ip_addresses) overlaps with anything, Some(a) overlaps Some(a).
fn bindings_overlap(claim_iface: &Option<Uuid>, op_iface: &Option<Uuid>) -> bool {
    match (claim_iface, op_iface) {
        (None, _) | (_, None) => true,
        (Some(a), Some(b)) => a == b,
    }
}

/// Detect VRRP/CARP/HSRP virtual router MAC addresses by their well-known prefixes.
///
/// Virtual router protocols assign deterministic MACs shared across physical router peers.
/// These must never anchor *MAC-based* host identity, or two physical routers in the same
/// redundancy group would dedup into a single host. They remain usable for address-based
/// identity — see `select_matching_host`.
///
/// The VRRP/HSRP group ID is encoded in the last byte(s) of the MAC itself, so detection
/// requires only the MAC prefix — no SNMP MIB query needed.
///
/// Widening this predicate also widens the MAC exclusion in pass 1 of `select_matching_host`,
/// so a newly covered range must always ship together with the pass-2 address fallback —
/// otherwise hosts wearing that range lose MAC matching without gaining anything back.
pub(crate) fn is_virtual_router_mac(mac: &MacAddress) -> bool {
    let bytes = mac.bytes();
    // VRRP IPv4 (RFC 5798 §7.3): 00:00:5e:00:01:XX where XX = VRID (0-255).
    // FreeBSD/OPNsense CARP reuses this range, keyed by vhid.
    (bytes[0..5] == [0x00, 0x00, 0x5e, 0x00, 0x01])
    // VRRP IPv6 (RFC 5798 §7.3): 00:00:5e:00:02:XX where XX = VRID (0-255)
    || (bytes[0..5] == [0x00, 0x00, 0x5e, 0x00, 0x02])
    // HSRP v1 (Cisco): 00:00:0c:07:ac:XX where XX = HSRP group ID (0-255)
    || (bytes[0..5] == [0x00, 0x00, 0x0c, 0x07, 0xac])
    // HSRP v2 (Cisco): 00:00:0c:9f:fX:XX where X:XX = HSRP group ID (0-4095)
    || (bytes[0..4] == [0x00, 0x00, 0x0c, 0x9f] && (bytes[4] & 0xf0) == 0xf0)
}

/// True when this row's MAC is a shared virtual-router MAC (VRRP/CARP/HSRP).
fn has_virtual_router_mac(ip: &IPAddress) -> bool {
    mac_of(&ip.base.mac_address)
        .map(|m| is_virtual_router_mac(&m))
        .unwrap_or(false)
}

/// True when this row pins identity to physical hardware: a MAC that is present and is
/// *not* a shared virtual-router MAC. A row with no MAC is not physical evidence.
fn has_real_mac(ip: &IPAddress) -> bool {
    mac_of(&ip.base.mac_address)
        .map(|m| !is_virtual_router_mac(&m))
        .unwrap_or(false)
}

/// Rows excluded from pass-1 (physical device) matching, on both the incoming and the
/// existing side.
///
/// - Loopbacks: every host has 127.0.0.1, so they would falsely match all hosts.
/// - Virtual router MACs: shared across physical routers, would falsely merge peers.
fn should_skip_for_matching(ip: &IPAddress) -> bool {
    ip.base.ip_address.is_loopback() || has_virtual_router_mac(ip)
}

/// Count IP addresses per MAC within a *single incoming payload*, to detect VLAN
/// sub-interfaces. Shared MAC (count > 1) means VLAN/bridge/bond sub-interfaces that must
/// not trigger MAC-based host matching. Unique MAC (count == 1) means a standalone IP
/// address safe for MAC matching (e.g., a Docker container whose IP changed via DHCP).
fn mac_counts_for_payload<'a>(
    payload: impl IntoIterator<Item = &'a IPAddress>,
) -> HashMap<MacAddress, usize> {
    payload
        .into_iter()
        .filter_map(|i| mac_of(&i.base.mac_address))
        .fold(HashMap::new(), |mut acc, mac| {
            *acc.entry(mac).or_insert(0) += 1;
            acc
        })
}

/// Decide which existing host — if any — an incoming payload's IP addresses identify.
///
/// `candidates` is `(host_id, all live IP rows for that host)` ordered **oldest-first**;
/// the caller owns that ordering. Pure so the HA topologies below are unit-testable.
///
/// Two passes, only ever one of which runs:
///
/// **Pass 1 — the payload has a physical identity** (at least one non-loopback row whose MAC
/// is absent or real). Matches those rows against existing rows via `ip_addresses_match`,
/// skipping virtual-router and loopback rows on both sides. This is the long-standing
/// behavior and is deliberately untouched: it is what keeps the two physical peers of an
/// HA pair apart, since a peer that reports the shared VIP can never match on that row.
///
/// **Pass 2 — the payload is *only* a floating virtual IP** (issue #661). An ARP-discovered
/// CARP/VRRP VIP is a single row carrying the shared virtual MAC, so pass 1 has nothing to
/// work with and the VIP was recreated as a new host on every scan. Here the address itself
/// is the identity: match on IP + subnet only, never MAC.
///
/// A candidate qualifies for pass 2 only if **no** non-loopback row of that host carries a
/// real MAC. The qualification is host-level, not row-level, because `create_with_children`
/// attaches every incoming row to the matched host — so a peer host can itself accumulate a
/// virtual-MAC VIP row, and a row-level test would let the VIP submission be absorbed into
/// that peer. Requiring the whole host to be MAC-less-or-virtual excludes every peer (they
/// always carry a real-MAC management row) while still matching a VIP host whose row was
/// first seen off-L2 with no MAC at all (MACs are immutable once set).
///
/// Pass 2 walks candidates newest-first: in steady state exactly one host qualifies, but
/// where duplicates already accumulated this makes the freshest one canonical.
///
/// **Known limitation.** Two devices sharing an IP+subnet where the daemon reports no real
/// MAC for either are indistinguishable and will match. That is the same address-collision
/// exposure pass 1 has always had.
///
/// **Pass 1b — the chassis id**, consulted only once addresses have failed. `hosts.chassis_id` is
/// the LLDP identity a device asserts about itself, stored in one canonical form precisely so a
/// neighbour's advertisement and a device's own `lldpLocChassisId` can be compared — yet dedup
/// never looked at it, so a device that changed address between scans, or one minted from a
/// neighbour's report into a range later scanned under a different subnet id, duplicated instead
/// of merging. Addresses still win: an IP on a subnet is a direct observation of the same logical
/// interface, while a chassis id identifies the *device* and is the right answer only when no
/// address agrees.
fn select_matching_host(
    incoming: &[IPAddress],
    incoming_chassis_id: Option<&str>,
    candidates: &[HostCandidate],
) -> Option<(Uuid, HostMatchedBy)> {
    if candidates.is_empty() {
        return None;
    }
    // A payload with no addresses at all can still be identified by what the device calls itself.
    if incoming.is_empty() {
        return match_by_chassis_id(incoming_chassis_id, candidates);
    }

    // Pass 1: physical identity.
    let physical_incoming: Vec<&IPAddress> = incoming
        .iter()
        .filter(|i| !should_skip_for_matching(i))
        .collect();

    if !physical_incoming.is_empty() {
        let incoming_mac_counts = mac_counts_for_payload(physical_incoming.iter().copied());

        // The same address (or row id) on any host first, the same MAC only after. Checked per
        // host, an older host's MAC match won before a newer host holding the exact address was
        // looked at: an ipvlan endpoint's address, swept into its own host, went to the VM whose
        // second NIC answers with the same MAC.
        let pairs = || {
            candidates.iter().flat_map(|candidate| {
                physical_incoming.iter().flat_map(move |incoming_ip| {
                    candidate
                        .ip_addresses
                        .iter()
                        .filter(|existing_ip| !should_skip_for_matching(existing_ip))
                        .map(move |existing_ip| (candidate, *incoming_ip, existing_ip))
                })
            })
        };
        let found = pairs()
            .find(|(_, incoming_ip, existing_ip)| {
                ip_addresses_coincide(incoming_ip, existing_ip)
                    && !answered_by_another_nic(incoming_ip, existing_ip)
            })
            .map(|(candidate, incoming_ip, _)| {
                (
                    candidate.id,
                    HostMatchedBy::IpAddress {
                        ip: incoming_ip.base.ip_address,
                    },
                )
            })
            .or_else(|| {
                pairs()
                    .find(|(candidate, incoming_ip, existing_ip)| {
                        candidate.macs_identify_host()
                            && macs_match(incoming_ip, existing_ip, &incoming_mac_counts)
                            && !candidate.lists_other_addresses_for(incoming_ip)
                            && !mac_of(&existing_ip.base.mac_address)
                                .is_some_and(|m| candidate.mac_is_foreign(&m))
                    })
                    .map(|(candidate, _, _)| (candidate.id, HostMatchedBy::Mac))
            });
        if found.is_some() {
            return found;
        }

        return match_by_chassis_id(incoming_chassis_id, candidates);
    }

    // Pass 2: floating virtual IP.
    let virtual_incoming: Vec<&IPAddress> = incoming
        .iter()
        .filter(|i| !i.base.ip_address.is_loopback() && has_virtual_router_mac(i))
        .collect();

    if virtual_incoming.is_empty() {
        return None;
    }

    for HostCandidate {
        id: host_id,
        ip_addresses: host_ip_addresses,
        ..
    } in candidates.iter().rev()
    {
        let host_is_physical = host_ip_addresses
            .iter()
            .any(|ip| !ip.base.ip_address.is_loopback() && has_real_mac(ip));
        if host_is_physical {
            continue;
        }

        for incoming_ip in &virtual_incoming {
            for existing_ip in host_ip_addresses {
                if existing_ip.base.ip_address.is_loopback() {
                    continue;
                }
                if ip_addresses_share_address(incoming_ip, existing_ip) {
                    return Some((
                        *host_id,
                        HostMatchedBy::VirtualRouterIp {
                            ip: incoming_ip.base.ip_address,
                        },
                    ));
                }
            }
        }
    }

    match_by_chassis_id(incoming_chassis_id, candidates)
}

/// The one candidate asserting this chassis id, or `None`.
///
/// Resolves on a single match only, for the same reason every other chassis lookup does: two hosts
/// carrying one identifier are a duplicate this cannot choose between, and picking either would
/// merge a scan into an arbitrary one of them.
fn match_by_chassis_id(
    chassis_id: Option<&str>,
    candidates: &[HostCandidate],
) -> Option<(Uuid, HostMatchedBy)> {
    let chassis_id = chassis_id.map(str::trim).filter(|id| !id.is_empty())?;
    let mut matched = candidates
        .iter()
        .filter(|c| c.chassis_id.as_deref() == Some(chassis_id));
    let first = matched.next()?;
    if matched.next().is_some() {
        tracing::debug!(
            chassis_id = %chassis_id,
            "Chassis id names more than one host; leaving dedup to the address tiers"
        );
        return None;
    }
    Some((
        first.id,
        HostMatchedBy::ChassisId {
            chassis_id: chassis_id.to_string(),
        },
    ))
}

/// The host a payload matched, with its **full, unfiltered** live IP rows (discovery derives
/// `previous_subnets` from them, so loopback and virtual-router rows stay in), and the other hosts
/// the payload proves are the same device.
pub(crate) struct HostMatch {
    pub host: Host,
    /// Which identity matched it, for the upsert's `HostRediscovered` reason.
    pub matched_by: HostMatchedBy,
    pub ip_addresses: Vec<IPAddress>,
    pub same_device: Vec<SameDevice>,
    /// Inferred hosts carrying the chassis id the payload reports for itself
    /// ([`inferred_hosts_sharing_chassis_id`]). Merged only when the payload is a scan.
    pub inferred_twins: Vec<SameDevice>,
}

/// A host dedup may match against, and the identities it can be matched on.
pub(crate) struct HostCandidate {
    pub id: Uuid,
    /// The device's own LLDP chassis identity, where a scan or a neighbour recorded one.
    pub chassis_id: Option<String>,
    /// Its **full, unfiltered** live IP rows — loopback and virtual-router rows included, because
    /// the passes above decide for themselves which to skip.
    pub ip_addresses: Vec<IPAddress>,
    /// How it is virtualized, which says whether the MACs on its rows are its own.
    pub virtualization: Option<HostVirtualization>,
    /// The interface on another host that presents this one, for a network identity.
    pub virtualization_interface_id: Option<Uuid>,
    /// Whether it is an `EntitySource::Inferred` host: known from another device's report, never
    /// scanned itself.
    pub inferred: bool,
}

impl HostCandidate {
    /// Whether a MAC on one of its rows may identify it. An ipvlan container host answers with its
    /// runtime's MAC, so a MAC match there would merge the runtime into the container.
    pub(crate) fn macs_identify_host(&self) -> bool {
        self.virtualization
            .as_ref()
            .is_none_or(HostVirtualization::macs_identify_host)
    }

    /// Whether a hypervisor listed this host's addresses for the incoming address's MAC, and the
    /// incoming address is not among them.
    ///
    /// A guest's addresses filed with `HypervisorConfig` came from its hypervisor matching the
    /// guest agent's interfaces (or its static config) to a NIC from the guest's config, so they
    /// are that NIC's addresses. Another address seen behind the same MAC belongs to something
    /// sharing the NIC (an ipvlan endpoint, a VIP, a shim), not to the guest. With no such list
    /// for the MAC (no agent, a non-hypervisor host), nothing is excluded.
    pub(crate) fn lists_other_addresses_for(&self, incoming: &IPAddress) -> bool {
        let Some(mac) = mac_of(&incoming.base.mac_address) else {
            return false;
        };
        let mut listed = self.ip_addresses.iter().filter(|row| {
            mac_of(&row.base.mac_address) == Some(mac)
                && row
                    .base
                    .mac_address
                    .as_ref()
                    .is_some_and(|e| e.source() == AttributeSource::HypervisorConfig)
        });
        let first = listed.next();
        first.is_some()
            && first
                .into_iter()
                .chain(listed)
                .all(|row| row.base.ip_address != incoming.base.ip_address)
    }

    /// Whether `mac`, stored on one of this host's rows, is a MAC its hypervisor did not give it.
    ///
    /// A guest's NIC MACs are the ones filed with `HypervisorConfig`: its hypervisor's config
    /// declares them, whichever hypervisor it is. Once any is known, every other MAC on the guest
    /// belongs to something inside or behind it (a macvlan link, a network identity, a proxy-ARP
    /// answer), and the MAC tier must not name the guest by it. A host with no config MAC (a
    /// physical host, a guest no integration has reported) has nothing to judge by.
    pub(crate) fn mac_is_foreign(&self, mac: &MacAddress) -> bool {
        let mut nic_macs = self.ip_addresses.iter().filter_map(|row| {
            row.base
                .mac_address
                .as_ref()
                .filter(|e| e.source() == AttributeSource::HypervisorConfig)
                .map(|e| e.value().0)
        });
        let first = nic_macs.next();
        first.is_some() && first.into_iter().chain(nic_macs).all(|nic| nic != *mac)
    }
}

/// Same IP on the same subnet — the same logical interface.
fn ip_addresses_share_address(a: &IPAddress, b: &IPAddress) -> bool {
    a.base.ip_address == b.base.ip_address && a.base.subnet_id == b.base.subnet_id
}

/// Compare two ip_addresses for host dedup matching.
///
/// Three match branches, checked in order:
/// 1. **IP+subnet** (primary): same IP on the same subnet = same logical interface
/// 2. **ID** (secondary): same non-nil database UUID = known same record
/// 3. **MAC** (tertiary, conditional): same MAC address, but only when the MAC is unique
///    among incoming ip_addresses (count == 1). Shared MACs (count > 1) indicate VLAN
///    sub-interfaces, bridge members, or bond members — distinct ip_addresses that must
///    not be collapsed. Unique MACs indicate a standalone interface (e.g., a Docker
///    container whose IP changed via DHCP) where MAC is a valid identity anchor. Never when
///    `existing` belongs to a host whose MACs do not identify it
///    ([`HostCandidate::macs_identify_host`]), such as an ipvlan container answering with its
///    runtime's MAC.
#[cfg(test)]
fn ip_addresses_match(
    incoming: &IPAddress,
    existing: &IPAddress,
    incoming_mac_counts: &HashMap<MacAddress, usize>,
    macs_identify_host: bool,
) -> bool {
    ip_addresses_coincide(incoming, existing)
        || (macs_identify_host && macs_match(incoming, existing, incoming_mac_counts))
}

/// The same row: the same IP on the same subnet, or the same non-nil id.
fn ip_addresses_coincide(incoming: &IPAddress, existing: &IPAddress) -> bool {
    ip_addresses_share_address(incoming, existing)
        || (incoming.id == existing.id && incoming.id != Uuid::nil() && existing.id != Uuid::nil())
}

/// Whether a different NIC answered for an address a daemon reported as its own.
///
/// A daemon reads its own NICs, so the MAC it files with an address is that address's MAC and
/// nothing else's. When something answers for the same address with another MAC (an ARP reply,
/// or any source that binds the claim to the device), that is another device holding the address:
/// the LAN router at 192.168.4.1 while a VM network on the daemon's machine was also numbered
/// 192.168.4.1. The router's payload must not land on the daemon's host.
fn answered_by_another_nic(incoming: &IPAddress, existing: &IPAddress) -> bool {
    let (Some(incoming_mac), Some(own)) = (&incoming.base.mac_address, &existing.base.mac_address)
    else {
        return false;
    };
    own.source() == AttributeSource::DaemonSelfReport
        && incoming.base.ip_address_source != AttributeSource::DaemonSelfReport
        && incoming_mac.source().method().binds_claim_to_subject()
        && incoming_mac.value().0 != own.value().0
}

/// The same NIC by MAC, gated on the MAC being unique in the incoming payload.
///
/// On the *value*, never on the evidence. `mac_address` carries its provenance since §7, and
/// `Attributed` compares both halves — so a bare `==` on the field silently demanded that the
/// two scans have learned the address the same way before it would call them the same NIC. A
/// MAC first read from a router's forwarding table and later confirmed by our own ARP reply is
/// one NIC, and the branch is asking whether it is the same hardware, not the same paperwork.
fn macs_match(
    incoming: &IPAddress,
    existing: &IPAddress,
    incoming_mac_counts: &HashMap<MacAddress, usize>,
) -> bool {
    match (
        mac_of(&incoming.base.mac_address),
        mac_of(&existing.base.mac_address),
    ) {
        (Some(incoming_mac), Some(existing_mac)) => {
            incoming_mac == existing_mac
                && incoming_mac_counts.get(&incoming_mac).copied().unwrap_or(0) == 1
        }
        _ => false,
    }
}

impl HostService {
    /// Live, confirmed hosts on these sites: what the dashboard counts. An unconfirmed host is a
    /// report awaiting a person, not a device in the inventory yet.
    pub async fn confirmed_count_for_sites(&self, site_ids: &[Uuid]) -> Result<u64> {
        self.storage
            .count(
                StorableFilter::<Host>::new_from_site_ids(site_ids)
                    .live()
                    .unconfirmed(false),
            )
            .await
    }

    /// Every live host, counted per site. A site with none is absent.
    pub async fn live_count_by_site(&self) -> Result<HashMap<Uuid, u64>> {
        let live = StorableFilter::<Host>::new_for_server_wide_job().live();
        let counts = self.count_by_id(live, "hosts.site_id").await?;
        Ok(counts.into_iter().collect())
    }

    /// Live hosts waiting for a person to confirm, merge or dismiss them, counted per site of
    /// these. A site with none is absent.
    pub async fn unconfirmed_count_by_site(&self, site_ids: &[Uuid]) -> Result<Vec<(Uuid, u64)>> {
        self.count_by_id(
            StorableFilter::<Host>::new_from_site_ids(site_ids)
                .live()
                .not_dismissed()
                .unconfirmed(true),
            "hosts.site_id",
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::hosts::r#impl::virtualization::{
        ContainerHostVirtualization, ContainerNetworkType,
    };
    use crate::server::ip_addresses::r#impl::base::IPAddressBase;
    use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
    use crate::server::services::r#impl::patterns::ClientProbe;

    fn make_interface(ip: IpAddr, subnet_id: Uuid, mac: Option<MacAddress>) -> IPAddress {
        IPAddress {
            id: Uuid::new_v4(),
            base: IPAddressBase {
                ip_address: ip,
                subnet_id,
                mac_address: mac
                    .map(|m| MacEvidence::new(MacEvidenceValue(m), AttributeSource::ArpReply)),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    // --- is_virtual_router_mac tests ---

    #[test]
    fn vrrp_mac_detected() {
        // VRRP (RFC 5798): 00:00:5e:00:01:XX
        let mac = MacAddress::new([0x00, 0x00, 0x5e, 0x00, 0x01, 0x01]);
        assert!(is_virtual_router_mac(&mac), "VRRP MAC should be detected");
    }

    #[test]
    fn hsrp_v1_mac_detected() {
        // HSRP v1: 00:00:0c:07:ac:XX
        let mac = MacAddress::new([0x00, 0x00, 0x0c, 0x07, 0xac, 0x0a]);
        assert!(
            is_virtual_router_mac(&mac),
            "HSRP v1 MAC should be detected"
        );
    }

    #[test]
    fn hsrp_v2_mac_detected() {
        // HSRP v2: 00:00:0c:9f:fX:XX
        let mac = MacAddress::new([0x00, 0x00, 0x0c, 0x9f, 0xf0, 0x0a]);
        assert!(
            is_virtual_router_mac(&mac),
            "HSRP v2 MAC should be detected"
        );
    }

    #[test]
    fn normal_mac_not_virtual_router() {
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        assert!(
            !is_virtual_router_mac(&mac),
            "Regular MAC should not be detected as virtual router"
        );
    }

    // --- ip_addresses_match tests ---

    #[test]
    fn match_by_ip_subnet() {
        let subnet = Uuid::new_v4();
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let a = make_interface(ip, subnet, None);
        let b = make_interface(ip, subnet, None);
        let counts = HashMap::new();
        assert!(ip_addresses_match(&a, &b, &counts, true));
    }

    #[test]
    fn no_match_different_ip_subnet() {
        let a = make_interface("10.0.0.1".parse().unwrap(), Uuid::new_v4(), None);
        let b = make_interface("20.0.0.1".parse().unwrap(), Uuid::new_v4(), None);
        let counts = HashMap::new();
        assert!(!ip_addresses_match(&a, &b, &counts, true));
    }

    #[test]
    fn mac_match_when_unique_in_batch() {
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        let a = make_interface("10.0.0.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        let b = make_interface("20.0.0.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        // MAC appears only once in the incoming batch — standalone ip_address, safe to match
        let counts = HashMap::from([(mac, 1)]);
        assert!(
            ip_addresses_match(&a, &b, &counts, true),
            "Unique MAC in batch should allow MAC matching (Docker/DHCP case)"
        );
    }

    #[test]
    fn mac_no_match_when_shared_in_batch() {
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        let a = make_interface("10.0.0.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        let b = make_interface("20.0.0.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        // MAC appears 3 times in the incoming batch — VLAN sub-interfaces, must not match
        let counts = HashMap::from([(mac, 3)]);
        assert!(
            !ip_addresses_match(&a, &b, &counts, true),
            "Shared MAC in batch (VLANs) must not match"
        );
    }

    // --- #600 characterization: multi-IP host on a single MAC ---
    //
    // These document the *actual* dedup decision for a host that responds on multiple
    // IP addresses behind one MAC (multi-homed server, IP aliases). They are evidence,
    // not a fix: they pin down what the current heuristic does so we can tell whether
    // the reported "tied to lowest IP" behavior is a real defect or expected dedup.

    #[test]
    fn mac_match_same_subnet_when_unique_in_batch() {
        // Multi-homed / IP-alias case: two IPs on the SAME subnet sharing one MAC.
        // Primary (ip+subnet) branch fails (different IP); MAC branch (count==1) must
        // carry the match so both IPs collapse onto one host.
        let subnet = Uuid::new_v4();
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        let a = make_interface("192.168.1.10".parse().unwrap(), subnet, Some(mac));
        let b = make_interface("192.168.1.11".parse().unwrap(), subnet, Some(mac));
        let counts = HashMap::from([(mac, 1)]);
        assert!(
            ip_addresses_match(&a, &b, &counts, true),
            "Same MAC + same subnet, unique in batch, should match (IP-alias multi-homing)"
        );
    }

    #[test]
    fn multi_homed_host_separate_payloads_merge() {
        // The real discovery flow: each scanned IP arrives as its own single-IP payload,
        // so `incoming_mac_counts` for that payload is always {MAC: 1}. Therefore the
        // VLAN guard never trips across payloads, and the second IP merges into the host
        // created by the first — one Host, multiple IPAddress children. This is the
        // model-(a) outcome, contradicting "a separate host per IP".
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x02]);

        // Payload 1: first IP (different subnet to exercise the MAC branch, not ip+subnet)
        let first = make_interface("192.168.1.50".parse().unwrap(), Uuid::new_v4(), Some(mac));
        // Payload 2: second IP, scanned independently
        let second = make_interface("10.0.0.50".parse().unwrap(), Uuid::new_v4(), Some(mac));

        // Counts are per-payload; each single-IP payload yields {mac: 1}.
        let counts_for_second = mac_counts_for_payload(std::slice::from_ref(&second));
        assert_eq!(counts_for_second.get(&mac), Some(&1));

        assert!(
            ip_addresses_match(&second, &first, &counts_for_second, true),
            "Independently scanned same-MAC IPs must merge into one host (model a)"
        );
    }

    #[test]
    fn multi_ip_single_payload_does_not_mac_merge() {
        // Contrast: when one payload carries BOTH same-MAC IPs (count==2), the MAC branch
        // is intentionally disabled (treated as VLAN/bridge sub-interfaces). They are not
        // merged *via MAC*; they remain distinct IPAddress rows under whatever host owns
        // them. Guards the existing behavior so a future fix can't regress it silently.
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x03]);
        let a = make_interface("172.16.0.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        let b = make_interface("172.16.5.1".parse().unwrap(), Uuid::new_v4(), Some(mac));
        let counts = mac_counts_for_payload(&[a.clone(), b.clone()]);
        assert_eq!(counts.get(&mac), Some(&2));
        assert!(
            !ip_addresses_match(&a, &b, &counts, true),
            "Two same-MAC IPs in one payload must not MAC-merge (VLAN sub-interface guard)"
        );
    }

    // --- #661: CARP/VRRP virtual IPs in an OPNsense HA pair ---
    //
    // Topology under test: two physical firewalls, each with its own management IP on a
    // real NIC MAC, plus a floating CARP VIP that the scanner also sees standalone via ARP
    // (a single row carrying the shared virtual MAC). Both peers may additionally report
    // the VIP themselves. The VIP must re-match its own host across scans; the two peers
    // must never collapse into one.

    /// The shared virtual MAC an HA pair advertises for VRID/vhid 10.
    fn vrrp_mac() -> MacAddress {
        MacAddress::new([0x00, 0x00, 0x5e, 0x00, 0x01, 0x0a])
    }

    fn candidate(host_id: Uuid, ip_addresses: Vec<IPAddress>) -> HostCandidate {
        HostCandidate {
            id: host_id,
            chassis_id: None,
            ip_addresses,
            virtualization: None,
            virtualization_interface_id: None,
            inferred: false,
        }
    }

    /// A candidate that asserts an LLDP chassis identity as well as its addresses.
    fn candidate_with_chassis(
        host_id: Uuid,
        chassis_id: &str,
        ip_addresses: Vec<IPAddress>,
    ) -> HostCandidate {
        HostCandidate {
            id: host_id,
            chassis_id: Some(chassis_id.to_string()),
            ip_addresses,
            virtualization: None,
            virtualization_interface_id: None,
            inferred: false,
        }
    }

    /// A device that changed address between scans, or one minted from a neighbour's report into
    /// a range later scanned under a different subnet id. Every address tier fails — the IP is new
    /// and the subnet id differs — and without the chassis tier the scan creates a second host for
    /// a device this site already holds.
    #[test]
    fn a_device_that_changed_address_still_matches_on_its_chassis_id() {
        let known = Uuid::new_v4();
        let candidates = vec![candidate_with_chassis(
            known,
            "00:ad:24:89:cc:f0",
            vec![make_interface(
                "10.20.30.11".parse().unwrap(),
                Uuid::new_v4(),
                None,
            )],
        )];
        // Different address, different subnet — nothing an address tier can join.
        let incoming = vec![make_interface(
            "192.168.7.11".parse().unwrap(),
            Uuid::new_v4(),
            None,
        )];

        assert_eq!(
            select_matching_host(&incoming, Some("00:ad:24:89:cc:f0"), &candidates)
                .map(|(id, _)| id),
            Some(known)
        );
    }

    /// Addresses outrank the chassis id: an IP on a subnet is a direct observation of the same
    /// logical interface, while a chassis id only identifies the device. Where they disagree the
    /// address has to win, or a payload would be absorbed by whichever host happens to assert a
    /// matching identity.
    #[test]
    fn an_address_match_outranks_a_chassis_id_match() {
        let by_address = Uuid::new_v4();
        let subnet = Uuid::new_v4();
        let ip = "10.20.30.11".parse().unwrap();

        let candidates = vec![
            candidate_with_chassis(
                Uuid::new_v4(),
                "00:ad:24:89:cc:f0",
                vec![make_interface("10.20.30.99".parse().unwrap(), subnet, None)],
            ),
            candidate(by_address, vec![make_interface(ip, subnet, None)]),
        ];
        let incoming = vec![make_interface(ip, subnet, None)];

        assert_eq!(
            select_matching_host(&incoming, Some("00:ad:24:89:cc:f0"), &candidates)
                .map(|(id, _)| id),
            Some(by_address)
        );
    }

    /// Two hosts carrying one chassis id are a duplicate this cannot choose between, and merging a
    /// scan into an arbitrary one of them is worse than creating a row somebody can merge.
    /// The same single-match rule every other chassis lookup applies.
    #[test]
    fn a_chassis_id_held_by_two_hosts_matches_neither() {
        let candidates = vec![
            candidate_with_chassis(Uuid::new_v4(), "00:ad:24:89:cc:f0", vec![]),
            candidate_with_chassis(Uuid::new_v4(), "00:ad:24:89:cc:f0", vec![]),
        ];
        let incoming = vec![make_interface(
            "192.168.7.11".parse().unwrap(),
            Uuid::new_v4(),
            None,
        )];

        assert_eq!(
            select_matching_host(&incoming, Some("00:ad:24:89:cc:f0"), &candidates)
                .map(|(id, _)| id),
            None
        );
    }

    #[test]
    fn vip_only_payload_rematches_existing_vip_host() {
        // #661: the standalone ARP view of the VIP is nothing but a virtual-MAC row, so it
        // had no matchable identity at all and was recreated on every scan.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();
        let vip_host = Uuid::new_v4();

        let candidates = vec![candidate(
            vip_host,
            vec![make_interface(vip, subnet, Some(vrrp_mac()))],
        )];
        let incoming = vec![make_interface(vip, subnet, Some(vrrp_mac()))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(vip_host),
            "A rediscovered CARP/VRRP VIP must update its existing host, not create a new one"
        );
    }

    #[test]
    fn ha_peers_reporting_the_shared_vip_stay_separate() {
        // Peer B's first-ever payload: its own management IP on its own NIC, plus the VIP
        // it advertises. Peer A already exists and reports the same VIP. Matching on the
        // shared virtual MAC or on the shared VIP address would merge the two firewalls.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();
        let peer_a = Uuid::new_v4();

        let candidates = vec![candidate(
            peer_a,
            vec![
                make_interface(
                    "192.168.1.2".parse().unwrap(),
                    subnet,
                    Some(MacAddress::new([0xAA, 0xBB, 0xCC, 0x00, 0x00, 0x01])),
                ),
                make_interface(vip, subnet, Some(vrrp_mac())),
            ],
        )];
        let incoming = vec![
            make_interface(
                "192.168.1.3".parse().unwrap(),
                subnet,
                Some(MacAddress::new([0xAA, 0xBB, 0xCC, 0x00, 0x00, 0x02])),
            ),
            make_interface(vip, subnet, Some(vrrp_mac())),
        ];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            None,
            "Two physical HA peers advertising the same VIP must remain separate hosts"
        );
    }

    #[test]
    fn vip_payload_does_not_absorb_a_physical_peer() {
        // The VIP arrives before its own host exists and both peers are already known,
        // each carrying a VIP row. Matching either would hand the peer's identity and
        // services to the floating address.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();

        let peer = |mgmt: &str, mac: u8| {
            candidate(
                Uuid::new_v4(),
                vec![
                    make_interface(
                        mgmt.parse().unwrap(),
                        subnet,
                        Some(MacAddress::new([0xAA, 0xBB, 0xCC, 0x00, 0x00, mac])),
                    ),
                    make_interface(vip, subnet, Some(vrrp_mac())),
                ],
            )
        };
        let candidates = vec![peer("192.168.1.2", 0x01), peer("192.168.1.3", 0x02)];
        let incoming = vec![make_interface(vip, subnet, Some(vrrp_mac()))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            None,
            "A VIP payload must not match a host that has real-MAC hardware identity"
        );
    }

    #[test]
    fn vip_prefers_its_own_host_over_a_peer_advertising_it() {
        // Both a peer and the standalone VIP host hold a row at the VIP address. The peer
        // is older, so an order-driven match would pick it; hardware identity must win out.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();
        let peer_a = Uuid::new_v4();
        let vip_host = Uuid::new_v4();

        let candidates = vec![
            candidate(
                peer_a,
                vec![
                    make_interface(
                        "192.168.1.2".parse().unwrap(),
                        subnet,
                        Some(MacAddress::new([0xAA, 0xBB, 0xCC, 0x00, 0x00, 0x01])),
                    ),
                    make_interface(vip, subnet, Some(vrrp_mac())),
                ],
            ),
            candidate(
                vip_host,
                vec![make_interface(vip, subnet, Some(vrrp_mac()))],
            ),
        ];
        let incoming = vec![make_interface(vip, subnet, Some(vrrp_mac()))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(vip_host),
            "The VIP must resolve to its own host, not to a peer that advertises it"
        );
    }

    #[test]
    fn vip_host_first_seen_without_a_mac_still_rematches() {
        // First sighting was off-L2 (SNMP/port scan, no ARP), so the stored row has no MAC
        // at all — and MACs are immutable once set, so it never gains one. A later on-L2
        // sighting carrying the virtual MAC must still land on that host.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();
        let vip_host = Uuid::new_v4();

        let candidates = vec![candidate(vip_host, vec![make_interface(vip, subnet, None)])];
        let incoming = vec![make_interface(vip, subnet, Some(vrrp_mac()))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(vip_host),
            "A VIP host first recorded without a MAC must still be re-found"
        );
    }

    #[test]
    fn two_vips_in_one_group_stay_distinct() {
        // Several VIPs can share one VRID, hence one virtual MAC. Only the address
        // distinguishes them, so the shared MAC must never carry a match.
        let subnet = Uuid::new_v4();
        let first_vip = Uuid::new_v4();

        let candidates = vec![candidate(
            first_vip,
            vec![make_interface(
                "192.168.1.1".parse().unwrap(),
                subnet,
                Some(vrrp_mac()),
            )],
        )];
        let incoming = vec![make_interface(
            "192.168.1.4".parse().unwrap(),
            subnet,
            Some(vrrp_mac()),
        )];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            None,
            "Distinct VIPs sharing a VRID must not collapse via their shared MAC"
        );
    }

    #[test]
    fn ipv6_vrrp_vip_rematches_existing_host() {
        // RFC 5798 §7.3 gives IPv6 VRRP its own MAC range (00:00:5e:00:02:XX); it gets the
        // same treatment as the IPv4 range rather than being read as real hardware.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "2001:db8::1".parse().unwrap();
        let ipv6_mac = MacAddress::new([0x00, 0x00, 0x5e, 0x00, 0x02, 0x0a]);
        let vip_host = Uuid::new_v4();

        let candidates = vec![candidate(
            vip_host,
            vec![make_interface(vip, subnet, Some(ipv6_mac))],
        )];
        let incoming = vec![make_interface(vip, subnet, Some(ipv6_mac))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(vip_host),
            "An IPv6 VRRP VIP must re-match like its IPv4 counterpart"
        );
    }

    #[test]
    fn loopback_only_payload_matches_nothing() {
        // Every host has 127.0.0.1; a payload with nothing else must not fall through into
        // the virtual-IP pass and match on it.
        let subnet = Uuid::new_v4();
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();

        let candidates = vec![candidate(
            Uuid::new_v4(),
            vec![make_interface(loopback, subnet, None)],
        )];
        let incoming = vec![make_interface(loopback, subnet, None)];

        assert_eq!(select_matching_host(&incoming, None, &candidates), None);
    }

    #[test]
    fn newest_duplicate_vip_host_wins() {
        // Hosts arrive oldest-first. Where #661 already minted duplicates, the freshest one
        // carries the most recent services and last_seen_at, so it becomes canonical.
        let subnet = Uuid::new_v4();
        let vip: IpAddr = "192.168.1.1".parse().unwrap();
        let oldest = Uuid::new_v4();
        let newest = Uuid::new_v4();

        let candidates = vec![
            candidate(oldest, vec![make_interface(vip, subnet, Some(vrrp_mac()))]),
            candidate(newest, vec![make_interface(vip, subnet, Some(vrrp_mac()))]),
        ];
        let incoming = vec![make_interface(vip, subnet, Some(vrrp_mac()))];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(newest),
            "Pre-existing VIP duplicates must collapse onto the most recently created host"
        );
    }

    #[test]
    fn physical_host_rematches_by_unique_mac_after_ip_change() {
        // Pass-1 parity: an ordinary host whose IP moved (DHCP) is still found by its MAC,
        // and a virtual-MAC row sitting on the candidate host doesn't disturb that.
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x11]);
        let host = Uuid::new_v4();

        let candidates = vec![candidate(
            host,
            vec![make_interface(
                "10.0.0.5".parse().unwrap(),
                Uuid::new_v4(),
                Some(mac),
            )],
        )];
        let incoming = vec![make_interface(
            "10.0.0.9".parse().unwrap(),
            Uuid::new_v4(),
            Some(mac),
        )];

        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(host)
        );
    }
    /// The same rematch, when the two scans learned the MAC from different sources.
    ///
    /// `mac_address` is `Option<Attributed<MacEvidenceValue>>` and `Attributed` compares value
    /// *and* source, so a bare `==` on the field makes the tertiary branch demand that a router's
    /// ARP cache and our own ARP reply agree about provenance before it will call them the same
    /// NIC. They are the same NIC. Every other test builds both sides with `ArpReply`, which is
    /// why none of them can see this.
    #[test]
    fn a_host_rematches_by_mac_even_when_the_two_scans_learned_it_differently() {
        let mac = MacAddress::new([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x22]);
        let host = Uuid::new_v4();

        // First scan: a router's ipNetToMediaTable told us about this MAC.
        let mut existing = make_interface("10.0.0.5".parse().unwrap(), Uuid::new_v4(), Some(mac));
        existing.base.mac_address = Some(MacEvidence::new(
            MacEvidenceValue(mac),
            AttributeSource::ForwardingTable,
        ));

        // Second scan, after DHCP moved it: we ARPed for it ourselves.
        let incoming = vec![make_interface(
            "10.0.0.9".parse().unwrap(),
            Uuid::new_v4(),
            Some(mac),
        )];

        assert_eq!(
            select_matching_host(&incoming, None, &[candidate(host, vec![existing])])
                .map(|(id, _)| id),
            Some(host),
            "a NIC is the same NIC however each scan came to hear about it"
        );
    }

    /// The lab's case: VM 103's ens19 MAC, which the ipvlan container also answers ARP with.
    fn parent_mac() -> MacAddress {
        MacAddress::new([0xbc, 0x24, 0x11, 0x9b, 0x24, 0x86])
    }

    fn row(ip: &str, subnet_id: Uuid, mac: MacAddress) -> IPAddress {
        IPAddress::new(IPAddressBase {
            ip_address: ip.parse().unwrap(),
            subnet_id,
            mac_address: Some(MacEvidence::new(
                MacEvidenceValue(mac),
                AttributeSource::ArpReply,
            )),
            ..Default::default()
        })
    }

    fn container_host(
        id: Uuid,
        row: IPAddress,
        network_type: ContainerNetworkType,
    ) -> HostCandidate {
        HostCandidate {
            id,
            chassis_id: None,
            ip_addresses: vec![row],
            virtualization: Some(HostVirtualization::Docker(ContainerHostVirtualization {
                state: Default::default(),
                container_name: Some("test".to_string()),
                container_id: Some("aec2a3e9".to_string()),
                orchestration: None,
                image: None,
                network_type,
            })),
            virtualization_interface_id: None,
            inferred: false,
        }
    }

    /// Another address answering with the parent's MAC is the runtime's, not the container's: an
    /// ipvlan host never takes it by MAC. Its own address still finds it.
    #[test]
    fn an_ipvlan_host_is_matched_by_its_address_never_by_its_parents_mac() {
        let lan = Uuid::new_v4();
        let ipvlan = Uuid::new_v4();
        let candidates = vec![container_host(
            ipvlan,
            row("192.168.7.231", lan, parent_mac()),
            ContainerNetworkType::IpVlan,
        )];

        let runtime_address = vec![row("192.168.4.63", lan, parent_mac())];
        assert_eq!(
            select_matching_host(&runtime_address, None, &candidates).map(|(id, _)| id),
            None
        );

        let own_address = vec![row("192.168.7.231", lan, parent_mac())];
        assert_eq!(
            select_matching_host(&own_address, None, &candidates).map(|(id, _)| id),
            Some(ipvlan)
        );
    }

    /// A macvlan endpoint's MAC is its own, so it keeps re-matching by MAC after an address change.
    #[test]
    fn a_macvlan_host_still_rematches_by_its_own_mac() {
        let lan = Uuid::new_v4();
        let macvlan = Uuid::new_v4();
        let own_mac = MacAddress::new([0x26, 0xb6, 0xd3, 0xde, 0x10, 0xb5]);
        let candidates = vec![container_host(
            macvlan,
            row("192.168.7.230", lan, own_mac),
            ContainerNetworkType::MacVlan,
        )];

        let moved = vec![row("192.168.7.240", lan, own_mac)];
        assert_eq!(
            select_matching_host(&moved, None, &candidates).map(|(id, _)| id),
            Some(macvlan)
        );
    }

    /// The MAC tier sees the same thing: a MAC carried by an ipvlan host and by its runtime
    /// resolves to the runtime alone, where without the guard two carriers would resolve to
    /// neither.
    #[test]
    fn the_mac_tier_never_resolves_to_an_ipvlan_host() {
        let lan = Uuid::new_v4();
        let ipvlan = Uuid::new_v4();
        let runtime = Uuid::new_v4();
        let mut ipvlan_row = row("192.168.7.231", lan, parent_mac());
        ipvlan_row.base.host_id = ipvlan;
        let mut runtime_row = row("192.168.4.126", lan, parent_mac());
        runtime_row.base.host_id = runtime;
        let candidates = vec![
            container_host(ipvlan, ipvlan_row.clone(), ContainerNetworkType::IpVlan),
            HostCandidate {
                id: runtime,
                chassis_id: None,
                ip_addresses: vec![runtime_row.clone()],
                virtualization: None,
                virtualization_interface_id: None,
                inferred: false,
            },
        ];

        let carriers = merge::mac_carriers(&[ipvlan_row, runtime_row], &[], &[], &candidates);
        let incoming = [MacEvidence::new(
            MacEvidenceValue(parent_mac()),
            AttributeSource::ArpReply,
        )];
        assert_eq!(
            mac_identity::select_matching_host_by_mac(&incoming, &carriers),
            Some(runtime)
        );
    }

    /// An exact address on any host beats a MAC on another: the lab's ipvlan endpoint, swept into
    /// its own host, went to the older VM whose second NIC answers with the same MAC.
    #[test]
    fn an_exact_address_on_a_newer_host_beats_a_mac_on_an_older_one() {
        let lan = Uuid::new_v4();
        let ens19 = MacAddress::new([0xbc, 0x24, 0x11, 0x9b, 0x24, 0x86]);
        let (older, newer) = (Uuid::new_v4(), Uuid::new_v4());
        let candidates = vec![
            candidate(
                older,
                vec![make_interface(
                    "192.168.4.63".parse().unwrap(),
                    lan,
                    Some(ens19),
                )],
            ),
            candidate(
                newer,
                vec![make_interface(
                    "192.168.7.231".parse().unwrap(),
                    lan,
                    Some(ens19),
                )],
            ),
        ];
        let incoming = vec![make_interface(
            "192.168.7.231".parse().unwrap(),
            lan,
            Some(ens19),
        )];
        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(newer)
        );
    }

    fn lab_ens19() -> MacAddress {
        MacAddress::new([0xbc, 0x24, 0x11, 0x9b, 0x24, 0x86])
    }

    /// VM 103's ens19 row as the Proxmox integration files it: the agent's address, the config's MAC.
    fn listed_by_hypervisor(host_id: Uuid, ip: &str, subnet: Uuid) -> IPAddress {
        let mut row = make_interface(ip.parse().unwrap(), subnet, Some(lab_ens19()));
        row.base.host_id = host_id;
        row.base.mac_address = Some(MacEvidence::new(
            MacEvidenceValue(lab_ens19()),
            AttributeSource::HypervisorConfig,
        ));
        row
    }

    /// The lab case: the hypervisor lists .63 for ens19, so .231 behind ens19's MAC is something
    /// sharing the NIC, and neither the MAC pass nor the MAC tier hands it to the VM.
    #[test]
    fn a_hypervisor_address_list_bounds_mac_matches_on_its_nic() {
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let listed = listed_by_hypervisor(vm, "192.168.4.63", lan);
        let candidates = vec![candidate(vm, vec![listed.clone()])];
        let incoming = vec![make_interface(
            "192.168.7.231".parse().unwrap(),
            lan,
            Some(lab_ens19()),
        )];

        assert_eq!(select_matching_host(&incoming, None, &candidates), None);

        let carriers = merge::mac_carriers(&[listed], &[], &incoming, &candidates);
        let macs = [MacEvidence::new(
            MacEvidenceValue(lab_ens19()),
            AttributeSource::ArpReply,
        )];
        assert_eq!(
            mac_identity::select_matching_host_by_mac(&macs, &carriers),
            None
        );
    }

    /// With the MAC known only from ARP there is no list, and the moved address follows the MAC.
    #[test]
    fn without_a_hypervisor_list_a_mac_still_matches() {
        let lan = Uuid::new_v4();
        let host = Uuid::new_v4();
        let candidates = vec![candidate(
            host,
            vec![make_interface(
                "192.168.4.63".parse().unwrap(),
                lan,
                Some(lab_ens19()),
            )],
        )];
        let incoming = vec![make_interface(
            "192.168.7.231".parse().unwrap(),
            lan,
            Some(lab_ens19()),
        )];
        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(host)
        );
    }

    /// An address the hypervisor listed for the NIC is the guest's, whichever subnet it arrives on.
    #[test]
    fn an_address_in_the_hypervisor_list_matches() {
        let (lan, other) = (Uuid::new_v4(), Uuid::new_v4());
        let vm = Uuid::new_v4();
        let candidates = vec![candidate(
            vm,
            vec![listed_by_hypervisor(vm, "192.168.4.63", lan)],
        )];
        let incoming = vec![make_interface(
            "192.168.4.63".parse().unwrap(),
            other,
            Some(lab_ens19()),
        )];
        assert_eq!(
            select_matching_host(&incoming, None, &candidates).map(|(id, _)| id),
            Some(vm)
        );
    }

    /// A payload with no addresses claims no address, so the list excludes nothing from the tier.
    #[test]
    fn a_payload_without_addresses_is_not_bounded_by_the_list() {
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let listed = listed_by_hypervisor(vm, "192.168.4.63", lan);
        let candidates = vec![candidate(vm, vec![listed.clone()])];
        let carriers = merge::mac_carriers(&[listed], &[], &[], &candidates);
        let macs = [MacEvidence::new(
            MacEvidenceValue(lab_ens19()),
            AttributeSource::ArpReply,
        )];
        assert_eq!(
            mac_identity::select_matching_host_by_mac(&macs, &carriers),
            Some(vm)
        );
    }

    // The snmp-test lab VM (Proxmox VM 107) as the dev DB held it on 2026-10-22.

    fn snmp_test_eth0() -> MacAddress {
        "02:e9:65:cc:7f:7b".parse().unwrap()
    }
    /// The sim's switch-bulkdrop-01, on the VM's `mv-snmp231` macvlan link.
    fn mv_snmp231() -> MacAddress {
        "42:d3:d4:77:c4:0f".parse().unwrap()
    }
    /// The VMware guest that answered at 192.168.6.1.
    fn vmware_guest() -> MacAddress {
        "00:0c:29:87:81:5d".parse().unwrap()
    }

    fn sourced(
        host_id: Uuid,
        ip: &str,
        subnet_id: Uuid,
        mac: MacAddress,
        source: AttributeSource,
    ) -> IPAddress {
        let mut row = row(ip, subnet_id, mac);
        row.base.host_id = host_id;
        row.base.mac_address = Some(MacEvidence::new(MacEvidenceValue(mac), source));
        row
    }

    fn proxmox_guest(id: Uuid, ip_addresses: Vec<IPAddress>) -> HostCandidate {
        use crate::server::hosts::r#impl::virtualization::{
            ProxmoxGuestType, ProxmoxVirtualization,
        };
        HostCandidate {
            id,
            chassis_id: None,
            ip_addresses,
            virtualization: Some(HostVirtualization::Proxmox(ProxmoxVirtualization {
                state: Default::default(),
                vm_name: Some("snmp-test".to_string()),
                vm_id: Some("107".to_string()),
                guest_type: Some(ProxmoxGuestType::Qemu),
            })),
            virtualization_interface_id: None,
            inferred: false,
        }
    }

    /// snmp-test's own NIC addresses as the Proxmox integration files them.
    fn snmp_test_nic_rows(vm: Uuid, lan: Uuid) -> Vec<IPAddress> {
        ["192.168.4.21", "192.168.5.96"]
            .into_iter()
            .map(|ip| {
                sourced(
                    vm,
                    ip,
                    lan,
                    snmp_test_eth0(),
                    AttributeSource::HypervisorConfig,
                )
            })
            .collect()
    }

    /// The host a payload resolves to, in the order `find_matching_host_by_ip_addresses` asks:
    /// the address tiers (whose pass 1 also compares MACs), then the stored rows carrying one of
    /// the payload's MACs.
    fn resolve_by_mac(
        incoming: &[IPAddress],
        ip_rows: &[IPAddress],
        interface_rows: &[crate::server::interfaces::r#impl::base::Interface],
        candidates: &[HostCandidate],
    ) -> Option<Uuid> {
        if let Some((id, _)) = select_matching_host(incoming, None, candidates) {
            return Some(id);
        }
        let carriers = merge::mac_carriers(ip_rows, interface_rows, incoming, candidates);
        mac_identity::select_matching_host_by_mac(
            &mac_identity::payload_macs(incoming, &[]),
            &carriers,
        )
    }

    /// Fault 2, 2026-10-22 19:12: the sweep's first ARP reply from .231 has no address match, and
    /// the MAC tier finds the VM's `mv-snmp231` link interface, filed from the guest agent. The
    /// link is the sim device's NIC inside the VM, not the VM's, so it must resolve to nothing.
    #[test]
    fn a_link_inside_a_guest_never_names_the_guest_through_its_interface_row() {
        use crate::server::interfaces::r#impl::base::{Interface, InterfaceBase};
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let candidates = vec![proxmox_guest(vm, snmp_test_nic_rows(vm, lan))];
        let link = Interface::new(InterfaceBase {
            host_id: vm,
            if_name: Some("mv-snmp231".to_string()),
            mac_address: Some(MacEvidence::new(
                MacEvidenceValue(mv_snmp231()),
                AttributeSource::Probe(ClientProbe::Proxmox),
            )),
            interface_source: AttributeSource::Probe(ClientProbe::Proxmox),
            ..Default::default()
        });
        let arp = vec![row("192.168.7.231", lan, mv_snmp231())];

        assert_eq!(resolve_by_mac(&arp, &[], &[link], &candidates), None);
    }

    /// Fault 2 through the address table: once the identity's guest-agent IPv6 row sits on the VM,
    /// it carries the link MAC as well, so the rule has to cover both tables.
    #[test]
    fn a_link_inside_a_guest_never_names_the_guest_through_an_address_row() {
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let link_v6 = sourced(
            vm,
            "fd0b:d38d:98f6:1:40d3:d4ff:fe77:c40f",
            Uuid::new_v4(),
            mv_snmp231(),
            AttributeSource::Probe(ClientProbe::Proxmox),
        );
        let mut rows = snmp_test_nic_rows(vm, lan);
        rows.push(link_v6.clone());
        let candidates = vec![proxmox_guest(vm, rows)];
        let arp = vec![row("192.168.7.231", lan, mv_snmp231())];

        assert_eq!(resolve_by_mac(&arp, &[link_v6], &[], &candidates), None);
    }

    /// Fault 1, characterized. On 2026-10-21 the VM was not yet a Proxmox guest and its 4.21 row
    /// was an ARP reply. If that reply carried the VMware guest's MAC, the 6.1 stub resolves to
    /// the VM by MAC and its row is inserted there under the stub's own id, with no move and no
    /// history: what the DB showed. The bad ARP datum itself can't be reproduced; this pins the
    /// path it took.
    #[test]
    fn a_stub_sharing_a_stored_arp_mac_lands_on_that_host() {
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let candidates = vec![candidate(
            vm,
            vec![sourced(
                vm,
                "192.168.4.21",
                lan,
                vmware_guest(),
                AttributeSource::ArpReply,
            )],
        )];
        let stub = vec![row("192.168.6.1", lan, vmware_guest())];

        assert_eq!(
            select_matching_host(&stub, None, &candidates),
            Some((vm, HostMatchedBy::Mac))
        );
    }

    /// Fault 1, characterized: with 6.1 on the VM, every later 6.1 payload matches the VM by
    /// address, though the VM's config lists only eth0, until something takes the row off it.
    #[test]
    fn a_stray_row_on_a_guest_keeps_attracting_its_address() {
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let mut rows = snmp_test_nic_rows(vm, lan);
        rows.push(sourced(
            vm,
            "192.168.6.1",
            lan,
            vmware_guest(),
            AttributeSource::ArpReply,
        ));
        let candidates = vec![proxmox_guest(vm, rows)];
        let deep_scan = vec![row("192.168.6.1", lan, vmware_guest())];

        assert_eq!(
            select_matching_host(&deep_scan, None, &candidates).map(|(id, _)| id),
            Some(vm)
        );
    }

    /// Fault 3: the Mac daemon host self-reported 192.168.4.1 on a VMware bridge (`bridge102`).
    /// The LAN router answers ARP for the same address with its own MAC. The daemon's NIC MACs are
    /// its own reading, so a different MAC answering there is a different device, and the router's
    /// payload must not land on the daemon host.
    #[test]
    fn an_arp_reply_from_another_mac_never_matches_a_daemons_own_address() {
        let lan = Uuid::new_v4();
        let mac_host = Uuid::new_v4();
        let candidates = vec![candidate(
            mac_host,
            vec![
                sourced(
                    mac_host,
                    "192.168.5.93",
                    lan,
                    "34:66:91:ec:6c:2f".parse().unwrap(),
                    AttributeSource::DaemonSelfReport,
                ),
                sourced(
                    mac_host,
                    "192.168.4.1",
                    lan,
                    "36:66:91:ce:e9:66".parse().unwrap(),
                    AttributeSource::DaemonSelfReport,
                ),
            ],
        )];
        let router = vec![row(
            "192.168.4.1",
            lan,
            "c4:f1:74:2f:56:f2".parse().unwrap(),
        )];

        assert_eq!(select_matching_host(&router, None, &candidates), None);
    }

    /// The daemon's own address still matches its own report, and an ARP reply carrying the
    /// daemon's own MAC (another daemon sweeping this one) still finds it.
    #[test]
    fn a_daemons_address_still_matches_its_own_nic() {
        let lan = Uuid::new_v4();
        let mac_host = Uuid::new_v4();
        let en0: MacAddress = "34:66:91:ec:6c:2f".parse().unwrap();
        let candidates = vec![candidate(
            mac_host,
            vec![sourced(
                mac_host,
                "192.168.5.93",
                lan,
                en0,
                AttributeSource::DaemonSelfReport,
            )],
        )];
        let self_report = vec![sourced(
            Uuid::nil(),
            "192.168.5.93",
            lan,
            en0,
            AttributeSource::DaemonSelfReport,
        )];
        let swept = vec![row("192.168.5.93", lan, en0)];
        for payload in [self_report, swept] {
            assert_eq!(
                select_matching_host(&payload, None, &candidates).map(|(id, _)| id),
                Some(mac_host)
            );
        }
    }

    /// A guest's own NIC still names it by MAC (a payload with no address, such as a DCP
    /// responder), whichever hypervisor filed the config MAC.
    #[test]
    fn a_guests_config_mac_still_names_the_guest() {
        use crate::server::hosts::r#impl::virtualization::VCenterVirtualization;
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let mut guest = proxmox_guest(vm, snmp_test_nic_rows(vm, lan));
        let proxmox = guest.virtualization.clone();
        let nic = [MacEvidence::new(
            MacEvidenceValue(snmp_test_eth0()),
            AttributeSource::ArpReply,
        )];
        for virtualization in [
            proxmox,
            Some(HostVirtualization::VCenter(VCenterVirtualization {
                vm_name: Some("snmp-test".to_string()),
                vm_id: Some("vm-107".to_string()),
            })),
        ] {
            guest.virtualization = virtualization;
            let carriers = merge::mac_carriers(
                &snmp_test_nic_rows(vm, lan),
                &[],
                &[],
                std::slice::from_ref(&guest),
            );
            assert_eq!(
                mac_identity::select_matching_host_by_mac(&nic, &carriers),
                Some(vm)
            );
        }
    }

    /// The rule needs the guest's NIC list: a vCenter guest with config MACs gives up its link
    /// MACs exactly as a Proxmox guest does, and a host no hypervisor reported keeps matching by
    /// whatever MAC it holds.
    #[test]
    fn foreign_macs_are_judged_only_against_a_known_nic_list() {
        use crate::server::hosts::r#impl::virtualization::VCenterVirtualization;
        let lan = Uuid::new_v4();
        let vm = Uuid::new_v4();
        let link_v6 = sourced(
            vm,
            "fd0b:d38d:98f6:1:40d3:d4ff:fe77:c40f",
            Uuid::new_v4(),
            mv_snmp231(),
            AttributeSource::Probe(ClientProbe::Proxmox),
        );
        let arp = vec![row("192.168.7.231", lan, mv_snmp231())];

        let mut rows = snmp_test_nic_rows(vm, lan);
        rows.push(link_v6.clone());
        let mut guest = proxmox_guest(vm, rows);
        guest.virtualization = Some(HostVirtualization::VCenter(VCenterVirtualization {
            vm_name: Some("snmp-test".to_string()),
            vm_id: Some("vm-107".to_string()),
        }));
        assert_eq!(
            resolve_by_mac(&arp, std::slice::from_ref(&link_v6), &[], &[guest]),
            None
        );

        let unreported = candidate(vm, vec![link_v6.clone()]);
        assert_eq!(
            resolve_by_mac(&arp, &[link_v6], &[], &[unreported]),
            Some(vm)
        );
    }
}

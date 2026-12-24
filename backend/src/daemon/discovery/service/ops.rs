//! Shared discovery operations used by both the pipeline and integrations.
//!
//! `DiscoveryOps` provides entity creation, service matching, and progress reporting
//! without requiring `DiscoveryRunner` or its associated traits.

use std::{collections::HashSet, net::IpAddr, sync::Arc, time::Duration};

use anyhow::{Error, anyhow};
use backon::{ExponentialBuilder, Retryable};
use chrono::Utc;
use mac_address::MacAddress;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    daemon::{
        discovery::{
            buffer::EntityBuffer,
            service::warnings,
            types::base::{
                DiscoveryCriticalError, DiscoveryPhase, DiscoverySessionInfo,
                DiscoverySessionUpdate, DiscoveryTerminalReason,
            },
            types::warnings::DiscoveryWarning,
        },
        shared::{
            api_client::{DaemonApiClient, ServerResponseError},
            config::ConfigStore,
        },
    },
    server::{
        credentials::r#impl::{
            mapping::CredentialQueryPayloadDiscriminants,
            run_results::{CredentialRunOutcome, CredentialRunResult},
            types::CredentialAssignment,
            types::CredentialIntegration,
        },
        daemons::r#impl::api::{DaemonDiscoveryRequest, DiscoveryUpdatePayload},
        discovery::r#impl::{
            collection::{
                CollectedData, Producer, present_in, report_undeclared_collection,
                undeclared_collection, undeclared_in_submitted_host,
            },
            types::{DiscoveryType, HostNamingFallback},
        },
        hosts::r#impl::{
            api::{DiscoveryHostRequest, HostResponse},
            attributes::{
                HostAssetTagValue, HostChassisIdValue, HostFirmwareRevisionValue,
                HostHostnameAttributed, HostHostnameValue, HostManagementUrlValue,
                HostManufacturerValue, HostMatchedDeviceTypeValue, HostModelValue,
                HostOsAttributed, HostOsValue, HostSerialNumberValue, HostSoftwareRevisionValue,
                HostSpanningTreeValue, HostSysContactValue, HostSysDescrValue,
                HostSysLocationValue, HostSysNameValue, HostSysObjectIdValue,
            },
            base::{Host, HostBase},
            name::{HostName, HostNameSources},
            os::{HostOs, recog::RecogMatch},
            spanning_tree::SpanningTree,
            virtualization::{HostVirtualization, undeclared_virtualization},
        },
        interfaces::{
            r#impl::base::{Interface, InterfaceDataComplete},
            service::{IndexTies, match_existing_interface},
        },
        ip_addresses::r#impl::base::{IPAddress, MacEvidence, MacEvidenceValue},
        ports::r#impl::{
            base::{Port, PortType},
            coverage::PortCoverage,
        },
        services::{
            definitions::ServiceDefinitionRegistry,
            r#impl::{
                base::{
                    DiscoverySessionServiceMatchParams, Service, ServiceMatchBaselineParams,
                    ServiceMatchServiceParams,
                },
                definitions::{ServiceDefinition, ServiceDefinitionExt},
                patterns::MatchConfidence,
            },
        },
        shared::{
            attribution::{AttributeMethod, AttributeSource, Attributed},
            types::api::ApiErrorResponse,
            types::entities::EntitySource,
            types::metadata::HasId,
        },
        subnets::r#impl::{base::Subnet, inference::is_inferrable_space},
    },
};

use super::base::DaemonDiscoveryService;
use crate::daemon::discovery::integration::{InterfaceSource, InterfaceViewScope};

/// Default number of retries for entity creation during discovery.
const ENTITY_CREATION_MAX_RETRIES: usize = 5;

/// Retry schedule for a run's final report: about 4 minutes of waiting in all, so a report that
/// gets through late still lands inside the server's 5-minute stall window.
const TERMINAL_REPORT_BACKOFF: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_secs(1))
    .with_max_delay(Duration::from_secs(30))
    .with_total_delay(Some(Duration::from_secs(240)))
    .without_max_times();

/// Send a run's final report until it lands or `backoff` runs out. A 4xx stops at once: the
/// server refused this body, and sending it again gets the same answer.
async fn send_terminal_report<F, Fut>(send: F, backoff: ExponentialBuilder) -> Result<(), Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), Error>>,
{
    send.retry(backoff)
        .when(|e| !ServerResponseError::is_rejection(e))
        .notify(|e, dur| tracing::warn!("Retrying the final discovery report after {dur:?}: {e}"))
        .await
}

/// Timeout for waiting for server confirmation in ServerPoll mode.
const SERVER_POLL_CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(120);

/// Minimum spacing between the *start* of consecutive DaemonPoll host-create
/// requests. Deep scans complete in near-simultaneous bursts; without this the
/// daemon fires many host-creates at once and they pile up on the server's
/// per-site `HostDedup` advisory lock, spiking the endpoint. ~40 req/s steady
/// ceiling — matched to the server's serialized create throughput, so this
/// flattens the arrival burst without costing real throughput.
const MIN_HOST_SUBMIT_INTERVAL: Duration = Duration::from_millis(25);

/// Reserve the next submission slot on `gate`, advancing it by `interval`, and
/// return the instant this caller may start. Concurrent callers each get a
/// distinct slot spaced `interval` apart. Reservation is O(1) under the lock —
/// a slow/retrying request that already reserved its slot never blocks later
/// callers from reserving theirs (they stagger the *start*, not the completion).
async fn reserve_submit_slot(
    gate: &tokio::sync::Mutex<tokio::time::Instant>,
    interval: Duration,
) -> tokio::time::Instant {
    let mut next = gate.lock().await;
    let at = (*next).max(tokio::time::Instant::now());
    *next = at + interval;
    at
}

/// Run `post` once a submission permit is free and its start slot on `gate` comes up. The permit
/// is held only while `post` runs, so a retry's backoff holds none.
async fn submit_bounded<T, Fut>(
    permits: &tokio::sync::Semaphore,
    gate: &tokio::sync::Mutex<tokio::time::Instant>,
    cancel: &CancellationToken,
    post: impl FnOnce() -> Fut,
) -> Result<T, Error>
where
    Fut: std::future::Future<Output = Result<T, Error>>,
{
    let _permit = tokio::select! {
        permit = permits.acquire() => permit.map_err(|_| anyhow!("Host submissions are closed"))?,
        _ = cancel.cancelled() => {
            return Err(anyhow!("Discovery cancelled while waiting to submit a host"));
        }
    };
    let scheduled = reserve_submit_slot(gate, MIN_HOST_SUBMIT_INTERVAL).await;
    tokio::time::sleep_until(scheduled).await;
    post().await
}

/// Posts this daemon's discovered hosts to the server (DaemonPoll), at most
/// [`CONCURRENT_HOST_SUBMISSIONS`] at once and starting [`MIN_HOST_SUBMIT_INTERVAL`] apart.
/// Early stubs, deep-scan results and integration hosts share the one cap. A sweep used to post
/// an early stub per live address with no cap, about 230 at once on a /24, and the server's
/// per-site `HostDedup` lock queued them past the client's 30 s timeout (2026-12-03).
///
/// [`CONCURRENT_HOST_SUBMISSIONS`]: crate::daemon::discovery::integration::controller::CONCURRENT_HOST_SUBMISSIONS
#[derive(Clone)]
pub struct HostSubmitter {
    permits: Arc<tokio::sync::Semaphore>,
    /// The earliest instant the next submission may start; each one reserves and advances it.
    gate: Arc<tokio::sync::Mutex<tokio::time::Instant>>,
}

impl Default for HostSubmitter {
    fn default() -> Self {
        Self {
            permits: Arc::new(tokio::sync::Semaphore::new(
                crate::daemon::discovery::integration::controller::CONCURRENT_HOST_SUBMISSIONS,
            )),
            gate: Arc::new(tokio::sync::Mutex::new(tokio::time::Instant::now())),
        }
    }
}

impl HostSubmitter {
    /// Post one host, once this daemon has a submission free.
    pub async fn post(
        &self,
        api_client: &DaemonApiClient,
        request: &DiscoveryHostRequest,
        context: &str,
        cancel: &CancellationToken,
    ) -> Result<HostResponse, Error> {
        submit_bounded(&self.permits, &self.gate, cancel, || {
            api_client.post("/api/v1/hosts/discovery", request, context)
        })
        .await
    }
}

/// Drop every address the server could place nowhere: a nil subnet id, which asks the server to
/// infer a range, on an address outside the space it infers ranges for (public IPv4, global IPv6).
/// The server's FK insert would otherwise fail the whole host.
///
/// The backstop for [`IPAddress::discovered`], the rule every integration builds its addresses
/// with: one that builds an address another way loses that address, not the host. An interface
/// that pointed at a dropped address keeps its other data and loses only that reference.
fn retain_submittable_addresses(ip_addresses: &mut Vec<IPAddress>, interfaces: &mut [Interface]) {
    let mut dropped = HashSet::new();
    ip_addresses.retain(|a| {
        let submittable = !a.base.subnet_id.is_nil() || is_inferrable_space(&a.base.ip_address);
        if !submittable {
            tracing::warn!(
                ip = %a.base.ip_address,
                "Dropping a discovered address no subnet holds and none may be inferred for"
            );
            dropped.insert(a.id);
        }
        submittable
    });
    for interface in interfaces {
        if interface
            .base
            .ip_address_id
            .is_some_and(|id| dropped.contains(&id))
        {
            interface.base.ip_address_id = None;
        }
    }
}

/// The port bindings a container runtime reported for its containers, as coverage.
///
/// The runtime's inventory is authoritative for these tuples: a host port is published to one
/// container at a time, so a container reported on one has it. It says nothing about any other
/// port, which is why only reported tuples are covered and nothing is ever released by them.
fn container_port_coverage(
    ip_addresses: &[IPAddress],
    ports: &[Port],
    services: &[Service],
) -> PortCoverage {
    let mut coverage = PortCoverage::default();
    let containers = services.iter().filter(|s| {
        s.base
            .virtualization_metadata
            .as_ref()
            .is_some_and(|v| v.container_id().is_some())
    });
    for binding in containers.flat_map(|s| s.base.bindings.iter()) {
        let Some(port) = binding
            .port_id()
            .and_then(|id| ports.iter().find(|p| p.id == id))
        else {
            continue;
        };
        let addresses: Vec<IpAddr> = match binding.ip_address_id() {
            Some(id) => ip_addresses
                .iter()
                .filter(|a| a.id == id)
                .map(|a| a.base.ip_address)
                .collect(),
            None => ip_addresses.iter().map(|a| a.base.ip_address).collect(),
        };
        let port_type = port.base.port_type;
        for address in addresses {
            coverage.add(address, port_type.protocol(), [port_type.number()]);
        }
    }
    coverage
}

/// Mutable host state passed to integration execute() methods.
/// Integrations enrich the host via builder methods.
///
/// `Clone` is load-bearing: `execute_with_progress_reporting` hands each integration a scratch
/// clone and merges it back only on success, so a timeout that drops the future cannot leave a
/// half-written host (GH #650). Deriving it rather than hand-listing the fields to copy means a
/// new field is covered without anyone remembering to add it.
#[derive(Clone)]
pub struct HostData {
    pub host: Host,
    pub services: Vec<Service>,
    pub ports: Vec<Port>,
    pub ip_addresses: Vec<IPAddress>,
    pub interfaces: Vec<Interface>,
    pub subnets: Vec<Subnet>,
    /// Whether `interfaces` is a complete, authoritative view of the host's ifTable. Set to false
    /// by the SNMP integration when the ifTable walk was cut short (timeout/error), so the server
    /// skips the stale-interface prune and cannot tear down L2 topology on a partial scan (#649).
    /// Defaults to true — integrations that don't walk the ifTable report an authoritative (usually
    /// empty) interface set, and the empty set is guarded server-side regardless.
    pub interfaces_complete: bool,
    /// Which groups of per-interface data (LLDP, CDP, FDB, VLAN membership) this scan read in
    /// full. A group read only partially must not overwrite what the server already holds — an
    /// empty result from a cut-short walk is indistinguishable from a device reporting nothing.
    pub interface_data_complete: InterfaceDataComplete,
    /// Every integration that has contributed interfaces to this host in this scan, newest last.
    ///
    /// Kept so a contributor can revise its own set without disturbing anyone else's, and so the
    /// merged completeness can be derived from who actually survived rather than from whoever
    /// wrote last. Not sent to the server — `interfaces`, `interfaces_complete` and
    /// `interface_data_complete` are the merged result.
    contributions: Vec<InterfaceContribution>,
    /// The first two full-ifTable integrations to collect this host, in the order they
    /// contributed. `HostData` has no route to the session's warning buffers, so the detection is
    /// held here and the runner records it where the host is submitted.
    equal_reach_integrations: Option<(
        CredentialQueryPayloadDiscriminants,
        CredentialQueryPayloadDiscriminants,
    )>,
    /// Set once two OS matches for this host named different families. Not sent to the server:
    /// it keeps a later match from writing an OS the earlier ones already contradicted.
    matched_os_conflict: bool,
    /// The same, for the hardware fields a fingerprint match names: set once two matches named a
    /// different manufacturer, model or device class.
    matched_hardware_conflict: MatchedHardwareConflict,
}

/// Which hardware fields two fingerprint matches disagreed on, so a third cannot write one back.
#[derive(Clone, Copy, Default)]
struct MatchedHardwareConflict {
    manufacturer: bool,
    model: bool,
    device_type: bool,
}

/// Offer an inferred value to `slot`, combining matches the way [`HostData::offer_os`] does: two
/// inferred values that differ mean at least one is wrong, so the slot empties and stays empty for
/// the rest of the scan. A value read off the host outranks every match and is never displaced.
fn offer_inferred<T>(
    slot: &mut Option<Attributed<T>>,
    candidate: Attributed<T>,
    conflict: &mut bool,
) where
    T: crate::server::shared::attribution::AttributeValue + Clone,
{
    if *conflict {
        return;
    }
    if let Some(held) = slot.as_ref()
        && held.source().method() == AttributeMethod::Inferred
        && held.value() != candidate.value()
    {
        *slot = None;
        *conflict = true;
        return;
    }
    Attributed::apply(slot, candidate);
}

/// One integration's interface set, as offered.
#[derive(Clone)]
struct InterfaceContribution {
    source: InterfaceSource,
    interfaces: Vec<Interface>,
    interfaces_complete: bool,
    data_complete: InterfaceDataComplete,
}

impl HostData {
    pub fn new(
        host: Host,
        services: Vec<Service>,
        ports: Vec<Port>,
        ip_addresses: Vec<IPAddress>,
        interfaces: Vec<Interface>,
        subnets: Vec<Subnet>,
    ) -> Self {
        Self {
            host,
            services,
            ports,
            ip_addresses,
            interfaces,
            subnets,
            interfaces_complete: true,
            interface_data_complete: InterfaceDataComplete::default(),
            contributions: Vec::new(),
            equal_reach_integrations: None,
            matched_os_conflict: false,
            matched_hardware_conflict: MatchedHardwareConflict::default(),
        }
    }

    // --- Field builders ---
    //
    // Each takes the source that read the value, and the applier decides whether it lands. These
    // used to gate on `is_none()`, so within a single scan whichever integration ran first owned
    // the field and a better reading arriving later was dropped — precedence was the order SNMP,
    // the controllers and the app probes happen to run in, which nothing stated and nothing
    // enforced.
    pub fn with_sys_descr(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.sys_descr,
            Attributed::new(HostSysDescrValue(v), source),
        );
        self
    }

    pub fn with_sys_name(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.sys_name,
            Attributed::new(HostSysNameValue(v), source),
        );
        self
    }

    pub fn with_sys_object_id(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.sys_object_id,
            Attributed::new(HostSysObjectIdValue(v), source),
        );
        self
    }

    pub fn with_sys_location(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.sys_location,
            Attributed::new(HostSysLocationValue(v), source),
        );
        self
    }

    pub fn with_sys_contact(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.sys_contact,
            Attributed::new(HostSysContactValue(v), source),
        );
        self
    }

    pub fn with_chassis_id(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.chassis_id,
            Attributed::new(HostChassisIdValue(v), source),
        );
        self
    }

    pub fn with_spanning_tree(&mut self, tree: SpanningTree, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.spanning_tree,
            Attributed::new(HostSpanningTreeValue(tree), source),
        );
        self
    }

    pub fn with_manufacturer(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.manufacturer,
            Attributed::new(HostManufacturerValue(v), source),
        );
        self
    }

    pub fn with_model(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.model,
            Attributed::new(HostModelValue(v), source),
        );
        self
    }

    pub fn with_serial_number(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.serial_number,
            Attributed::new(HostSerialNumberValue(v), source),
        );
        self
    }

    pub fn with_asset_tag(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.asset_tag,
            Attributed::new(HostAssetTagValue(v), source),
        );
        self
    }

    pub fn with_firmware_revision(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.firmware_revision,
            Attributed::new(HostFirmwareRevisionValue(v), source),
        );
        self
    }

    pub fn with_software_revision(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.software_revision,
            Attributed::new(HostSoftwareRevisionValue(v), source),
        );
        self
    }

    pub fn with_os(&mut self, os: HostOs, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.os,
            Attributed::new(HostOsValue(os), source),
        );
        self
    }

    /// Offer an OS for this host, combining matches rather than letting the first one win.
    ///
    /// A reading off the host (a script, the daemon itself, a protocol's own version field) applies
    /// by rank like any attribute. An OS matched in a string the host emitted (a banner, a header,
    /// an mDNS record) is weaker: two of them naming different families mean at least one is
    /// wrong and nothing says which, so the host gets no matched OS at all.
    pub fn offer_os(&mut self, os: HostOsAttributed) -> &mut Self {
        let source = os.source();
        if source.method() != AttributeMethod::Inferred {
            Attributed::apply(&mut self.host.base.os, os);
            return self;
        }
        if self.matched_os_conflict {
            return self;
        }
        if let Some(held) = &self.host.base.os
            && held.source().method() == AttributeMethod::Inferred
            && held.value().0.family != os.value().0.family
        {
            self.host.base.os = None;
            self.matched_os_conflict = true;
            return self;
        }
        Attributed::apply(&mut self.host.base.os, os);
        self
    }

    /// Offer everything a fingerprint match names: its OS through [`Self::offer_os`], and its
    /// manufacturer, model and device class by the same rule, each field on its own, so a camera's
    /// title and its certificate naming the same maker agree while naming different models empties
    /// only the model.
    pub fn offer_match(&mut self, matched: RecogMatch, source: AttributeSource) -> &mut Self {
        if let Some(os) = matched.os {
            self.offer_os(Attributed::new(HostOsValue(os), source));
        }
        let conflict = &mut self.matched_hardware_conflict;
        if let Some(manufacturer) = matched.manufacturer {
            offer_inferred(
                &mut self.host.base.manufacturer,
                Attributed::new(HostManufacturerValue(manufacturer), source),
                &mut conflict.manufacturer,
            );
        }
        if let Some(model) = matched.model {
            offer_inferred(
                &mut self.host.base.model,
                Attributed::new(HostModelValue(model), source),
                &mut conflict.model,
            );
        }
        if let Some(device_type) = matched.device_type {
            offer_inferred(
                &mut self.host.base.matched_device_type,
                Attributed::new(HostMatchedDeviceTypeValue(device_type), source),
                &mut conflict.device_type,
            );
        }
        self
    }

    /// Offer the weakest OS reading there is, one only a host nothing else names an OS for takes:
    /// a family guessed from the TCP/IP stack. Applied after every other offer, so it never
    /// contradicts a banner and never revives an OS two matches already contradicted.
    pub fn offer_fallback_os(&mut self, os: HostOsAttributed) -> &mut Self {
        if self.host.base.os.is_none() && !self.matched_os_conflict {
            self.host.base.os = Some(os);
        }
        self
    }

    pub fn with_management_url(&mut self, v: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.management_url,
            Attributed::new(HostManagementUrlValue(v), source),
        );
        self
    }

    pub fn with_virtualization(&mut self, v: HostVirtualization) -> &mut Self {
        if self.host.base.virtualization_metadata.is_none() {
            self.host.base.virtualization_metadata = Some(v);
        }
        self
    }

    /// Set MAC on the interface matching the given IP address.
    /// Used by SNMP to enrich MAC from ipAddrTable when ARP didn't provide one.
    pub fn with_mac_for_ip(
        &mut self,
        ip: IpAddr,
        mac: MacAddress,
        source: AttributeSource,
    ) -> &mut Self {
        if let Some(ip_address) = self
            .ip_addresses
            .iter_mut()
            .find(|i| i.base.ip_address == ip)
        {
            Attributed::apply(
                &mut ip_address.base.mac_address,
                MacEvidence::new(MacEvidenceValue(mac), source),
            );
        }
        self
    }

    // --- Append methods: multiple integrations can contribute ---

    pub fn add_service(&mut self, s: Service) -> &mut Self {
        self.services.push(s);
        self
    }

    pub fn add_port(&mut self, p: Port) -> &mut Self {
        self.ports.push(p);
        self
    }

    pub fn add_ip_address(&mut self, i: IPAddress) -> &mut Self {
        self.ip_addresses.push(i);
        self
    }

    /// Offer an interface set on behalf of one integration, merged with what others already gave.
    ///
    /// Several integrations can collect one host in a single scan against this one `HostData`.
    /// This used to be `replace_interfaces`, a plain setter, so the last writer won and the only
    /// brake was a hand-written `if !host_data.interfaces.is_empty()` in the two controller
    /// integrations — order-dependent, untested, and reading "richer" as "non-empty".
    ///
    /// **Nothing offered here is ever discarded.** Picking a winner is not safe even between two
    /// `FullIfTable` collectors: a device can answer SNMP with a thin or empty ifTable while
    /// answering gNMI with the real one, and with site-wide credentials which of them is asked
    /// first is arbitrary. So sets are unioned, and scope only decides which row wins where two
    /// contributors describe the *same* interface.
    ///
    /// Rules:
    /// - A contributor replaces its own previous offer. SNMP persists a bare interface set at a
    ///   checkpoint and swaps in the enriched one later; that is a revision, not a second opinion.
    /// - Interfaces are matched the way the server matches them — `if_name`, then `if_index`,
    ///   then a unique MAC — so the daemon cannot decide two rows are one interface where the
    ///   server would not, or the reverse.
    /// - Where two contributors describe one interface, the wider scope wins the whole row; on
    ///   equal scope the earlier contributor keeps it. Arbitrary, but bounded to one row.
    /// - Anything only a narrower contributor has is added.
    ///
    /// Completeness is then derived, never inherited: see `merge_contributions`.
    pub fn contribute_interfaces(
        &mut self,
        source: InterfaceSource,
        interfaces: Vec<Interface>,
        interfaces_complete: bool,
        data_complete: InterfaceDataComplete,
    ) -> &mut Self {
        let offer = InterfaceContribution {
            source,
            interfaces,
            interfaces_complete,
            data_complete,
        };

        match self
            .contributions
            .iter_mut()
            .find(|c| c.source.credential == source.credential)
        {
            Some(existing) => *existing = offer,
            None => {
                // Two integrations of equal reach on one host, such as SNMP and gNMI on one
                // switch, is a supported configuration. Two full-ifTable readers are surfaced to
                // the operator as an informational discovery warning.
                if let Some(peer) = self.contributions.iter().find(|c| {
                    c.source.scope == source.scope
                        && source.scope != InterfaceViewScope::NoInterfaces
                }) {
                    tracing::debug!(
                        host = %self.host.id,
                        first = ?peer.source.credential,
                        second = ?source.credential,
                        scope = ?source.scope,
                        "Two integrations of equal interface reach collected one host; their \
                         interface sets are merged"
                    );
                    if source.scope == InterfaceViewScope::FullIfTable
                        && self.equal_reach_integrations.is_none()
                    {
                        self.equal_reach_integrations =
                            Some((peer.source.credential, source.credential));
                    }
                }
                self.contributions.push(offer);
            }
        }

        self.merge_contributions();
        self
    }

    /// Fold every contribution into the interface set and the two completeness verdicts.
    ///
    /// The verdicts are the half that keeps merging safe, and both are deliberately pessimistic:
    ///
    /// - `interfaces_complete` — the flag that authorises the server to delete interfaces it holds
    ///   and no longer sees — is true only if a `FullIfTable` contributor said its own walk
    ///   finished *and* nobody else added a row beyond it. A row from outside the ifTable view is
    ///   proof the ifTable view was not the whole host, and pruning against it would delete the
    ///   very rows that proved it.
    /// - Each `InterfaceDataComplete` group is authoritative only if every contributor holding a
    ///   surviving row read that group in full. A contributor that never looks at CDP must not
    ///   lend its silence the authority to clear a CDP column somebody else collected.
    ///
    /// In the ordinary case — a controller's physical ports being a subset of an SNMP ifTable —
    /// nothing is added and both verdicts come out exactly as the ifTable contributor stated them.
    fn merge_contributions(&mut self) {
        let mut order: Vec<&InterfaceContribution> = self.contributions.iter().collect();
        // Widest view first, ties in arrival order, so the first writer of any row is the one
        // whose description of it stands.
        order.sort_by(|a, b| b.source.scope.cmp(&a.source.scope));

        let mut merged: Vec<Interface> = Vec::new();
        // Which contribution supplied each surviving row, positionally.
        let mut owners: Vec<InterfaceSource> = Vec::new();

        for contribution in &order {
            // Scoped to one contribution: two of *its* rows must not collapse onto one merged row
            // (the server's own #614 guard), but every merged row is a candidate again for the
            // next contributor.
            let mut claimed: HashSet<Uuid> = HashSet::new();
            let index_ties = IndexTies::between(&contribution.interfaces, &merged);
            for entry in &contribution.interfaces {
                if let Some(id) = match_existing_interface(entry, &merged, &claimed, &index_ties) {
                    // A wider view already described this interface, or an equal one got here
                    // first. Either way the row that stands is the one already in, and this view
                    // fills only what it left empty, such as a controller's port label.
                    claimed.insert(id);
                    if let Some(row) = merged.iter_mut().find(|row| row.id == id) {
                        let standing = row.base.clone();
                        row.base.merge_port_fields(&standing, &entry.base);
                    }
                    continue;
                }
                claimed.insert(entry.id);
                merged.push(entry.clone());
                owners.push(contribution.source);
            }
        }

        // Authority to delete belongs to an ifTable view, and only while it is the whole story: a
        // surviving row from a narrower contributor is proof that it was not.
        self.interfaces_complete = match order
            .iter()
            .find(|c| c.source.scope == InterfaceViewScope::FullIfTable)
        {
            Some(c) => {
                c.interfaces_complete
                    && !owners
                        .iter()
                        .any(|o| o.scope != InterfaceViewScope::FullIfTable)
            }
            None => false,
        };

        let surviving: HashSet<CredentialQueryPayloadDiscriminants> =
            owners.iter().map(|o| o.credential).collect();
        self.interface_data_complete = order
            .iter()
            .filter(|c| surviving.contains(&c.source.credential))
            .fold(InterfaceDataComplete::default(), |acc, c| {
                InterfaceDataComplete {
                    lldp: acc.lldp && c.data_complete.lldp,
                    cdp: acc.cdp && c.data_complete.cdp,
                    fdb: acc.fdb && c.data_complete.fdb,
                    vlan_membership: acc.vlan_membership && c.data_complete.vlan_membership,
                }
            });

        // Which source won each port, for whoever is chasing a missing edge: a link only the
        // losing contributor saw on a shared port is not drawn.
        if self.contributions.len() > 1 {
            let supplied: Vec<String> = order
                .iter()
                .map(|c| {
                    let rows: Vec<&Interface> = merged
                        .iter()
                        .zip(&owners)
                        .filter(|(_, owner)| owner.credential == c.source.credential)
                        .map(|(row, _)| row)
                        .collect();
                    let names: Vec<&str> = rows
                        .iter()
                        .filter_map(|row| row.base.if_name.as_deref())
                        .collect();
                    if names.len() == rows.len() {
                        format!("{:?}: [{}]", c.source.credential, names.join(", "))
                    } else {
                        format!("{:?}: {} interface(s)", c.source.credential, rows.len())
                    }
                })
                .collect();
            tracing::debug!(
                host = %self.host.id,
                supplied = %supplied.join("; "),
                "Merged interface contributions; each source lists the rows it supplied"
            );
        }

        self.interfaces = merged;
    }

    /// The first two full-ifTable integrations to collect this host, in contribution order, if
    /// two did.
    pub fn equal_reach_integrations(
        &self,
    ) -> Option<(
        CredentialQueryPayloadDiscriminants,
        CredentialQueryPayloadDiscriminants,
    )> {
        self.equal_reach_integrations
    }

    /// Every integration that has offered interfaces for this host, widest view first.
    ///
    /// The dispatch layer reads this to warn when two collectors of equal reach are pointed at one
    /// host — a configuration to tell the operator about, not a conflict to resolve here.
    pub fn interface_contributors(&self) -> Vec<InterfaceSource> {
        let mut sources: Vec<InterfaceSource> =
            self.contributions.iter().map(|c| c.source).collect();
        sources.sort_by(|a, b| b.scope.cmp(&a.scope));
        sources
    }

    /// Offer a subnet, ignoring one already present.
    ///
    /// Keyed on `Subnet`'s own equality (CIDR + site), which is the same natural key the
    /// server deduplicates on, so the two cannot drift apart. This was a bare push, and
    /// `container::execute` runs several times against one host — once per Docker/Podman
    /// socket/proxy credential type, and again for the sweep phase after the daemon-host phase —
    /// so the same bridge network was offered five or six times per scan (GH #650).
    pub fn add_subnet(&mut self, s: Subnet) -> &mut Self {
        if !self.subnets.contains(&s) {
            self.subnets.push(s);
        }
        self
    }

    pub fn add_credential_assignment(&mut self, ca: CredentialAssignment) -> &mut Self {
        self.host.base.credential_assignments.push(ca);
        self
    }

    /// Record a hostname an integration learned for the host being scanned, with its source.
    ///
    /// Ranked like every other attribute, so a controller's DHCP hostname fills in where the scan's
    /// own lookup found nothing and never displaces a stronger reading. A hostname is an identifier,
    /// not a name, so this leaves `name` alone (see the placement rule in `hosts::impl::name`).
    pub fn with_hostname(&mut self, hostname: String, source: AttributeSource) -> &mut Self {
        Attributed::apply(
            &mut self.host.base.hostname,
            Attributed::new(HostHostnameValue(hostname), source),
        );
        self
    }

    /// Apply a name an integration learned for the host being scanned.
    ///
    /// Integrations reach this through [`ControllerIdentity::enrich`]; it is here rather than
    /// inline in each integration so the precedence question is answered in one place.
    ///
    /// [`ControllerIdentity::enrich`]: crate::daemon::discovery::integration::controller::ControllerIdentity::enrich
    pub fn apply_name(&mut self, candidate: HostName) -> &mut Self {
        self.host.base.apply_name(candidate);
        self
    }

    /// The `(category, source)` pairs this host carries, for checking a producer's result against
    /// what it declares collecting.
    pub fn collected_data(&self) -> HashSet<(CollectedData, AttributeSource)> {
        present_in(
            &self.host,
            &self.ip_addresses,
            &self.ports,
            &self.services,
            &self.interfaces,
            &self.subnets,
        )
    }

    /// Check what credential-free discovery put on this host against what it declares. Run before
    /// any integration executes against the host, so everything on it came from the scan.
    pub fn check_credential_free_collection(&self) {
        report_undeclared_collection(
            Producer::CredentialFree,
            undeclared_collection(
                Producer::CredentialFree,
                &HashSet::new(),
                &self.collected_data(),
            ),
        );
    }
}

/// Shared discovery operations for both the pipeline and integrations.
///
/// Provides entity creation, service matching, and progress reporting
/// without requiring `DiscoveryRunner`.
pub struct DiscoveryOps {
    pub config_store: Arc<ConfigStore>,
    /// `None` on a ServerPoll daemon, which the server collects from.
    pub api_client: Option<Arc<DaemonApiClient>>,
    pub entity_buffer: Arc<EntityBuffer>,
    pub discovery_type: DiscoveryType,
    session: Arc<tokio::sync::RwLock<Option<super::base::DiscoverySession>>>,
    /// Stores the terminal state (Complete/Failed/Cancelled) for ServerPoll mode.
    /// In ServerPoll mode, the server polls for progress updates. If the session ends
    /// between polls, we need to retain the terminal state so the server can receive it.
    /// This is cleared when a new session starts.
    pub terminal_payload: Arc<RwLock<Option<DiscoveryUpdatePayload>>>,
    /// Shared with `DaemonDiscoveryService`: caps and staggers DaemonPoll host posts.
    pub host_submitter: HostSubmitter,
}

impl DiscoveryOps {
    pub fn new(service: &DaemonDiscoveryService, discovery_type: DiscoveryType) -> Self {
        Self {
            config_store: service.config_store.clone(),
            api_client: service.api_client.clone(),
            entity_buffer: service.entity_buffer.clone(),
            discovery_type,
            session: service.current_session.clone(),
            terminal_payload: service.terminal_payload.clone(),
            host_submitter: service.host_submitter.clone(),
        }
    }

    pub async fn daemon_id(&self) -> Result<Uuid, Error> {
        self.config_store.get_id().await
    }

    pub async fn site_id(&self) -> Result<Uuid, Error> {
        self.config_store
            .get_site_id()
            .await?
            .ok_or_else(|| anyhow!("Site ID not set"))
    }

    pub async fn get_session(&self) -> Result<super::base::DiscoverySession, Error> {
        self.session
            .read()
            .await
            .as_ref()
            .cloned()
            .ok_or_else(|| anyhow!("No active discovery session"))
    }

    // --- Session lifecycle methods ---

    /// Initialize a discovery session: set up session info, gateway IPs, clear terminal payload,
    /// create DiscoverySession.
    pub async fn initialize_session(
        &self,
        request: &DaemonDiscoveryRequest,
        daemon_id: Uuid,
        gateway_ips: Vec<IpAddr>,
    ) -> Result<(), Error> {
        tracing::debug!(
            "Setting session info for {} discovery session {}",
            request.discovery_type,
            request.session_id
        );
        let site_id = self
            .config_store
            .get_site_id()
            .await?
            .ok_or_else(|| anyhow!("Site ID not set, aborting discovery session"))?;

        let session_info = DiscoverySessionInfo {
            session_id: request.session_id,
            site_id,
            daemon_id,
            started_at: Some(crate::server::shared::clock::now()),
            discovery_type: request.discovery_type.clone(),
            discovery_id: request.discovery_id,
        };

        let session = super::base::DiscoverySession::new(session_info, gateway_ips);

        // Clear terminal payload from previous session (if any) when starting new session
        let mut terminal_payload = self.terminal_payload.write().await;
        *terminal_payload = None;
        drop(terminal_payload);
        super::pending_terminal::remove(self.config_store.dir());

        let mut current_session = self.session.write().await;
        *current_session = Some(session);

        Ok(())
    }

    /// Start a discovery session: initialize session, report "Started" update.
    pub async fn start_session(
        &self,
        request: &DaemonDiscoveryRequest,
        gateway_ips: Vec<IpAddr>,
    ) -> Result<(), Error> {
        let daemon_id = self.config_store.get_id().await?;

        tracing::info!(
            "Starting {} discovery session {}",
            request.discovery_type,
            request.session_id
        );

        self.initialize_session(request, daemon_id, gateway_ips)
            .await?;

        self.report_discovery_update(DiscoverySessionUpdate {
            phase: DiscoveryPhase::Started,
            progress: 0,
            error: None,
            warnings: Vec::new(),
            credential_results: Vec::new(),
            finished_at: None,
            reason: None,
        })
        .await?;

        let session = self.get_session().await?;

        tracing::info!(
            session_id = %session.info.session_id,
            discovery_type = ?self.discovery_type,
            "Discovery session started"
        );

        Ok(())
    }

    /// Finish a discovery session: report terminal state, store terminal payload for ServerPoll,
    /// clear entity buffer and session.
    pub async fn finish_session(
        &self,
        discovery_result: Result<(), Error>,
        cancel: CancellationToken,
    ) -> Result<(), Error> {
        self.finish(discovery_result, cancel, TerminalDelivery::Report)
            .await
    }

    /// Finish a session the daemon is about to exit over. The terminal payload goes to the
    /// pending file before anything else, so the restarted daemon can deliver it if this process
    /// can't, and a DaemonPoll report gets one bounded attempt instead of minutes of retries.
    pub async fn finish_session_before_restart(
        &self,
        discovery_result: Result<(), Error>,
        cancel: CancellationToken,
    ) -> Result<(), Error> {
        self.finish(
            discovery_result,
            cancel,
            TerminalDelivery::PersistThenReport,
        )
        .await
    }

    async fn finish(
        &self,
        discovery_result: Result<(), Error>,
        cancel: CancellationToken,
        delivery: TerminalDelivery,
    ) -> Result<(), Error> {
        let session = self.get_session().await?;
        let session_id = session.info.session_id;

        let final_progress = session
            .last_progress
            .load(std::sync::atomic::Ordering::Relaxed);

        // Non-fatal findings accumulated during the run (e.g. hit the time limit), plus one coded
        // warning per occurrence for each type that fires per host — see
        // `crate::daemon::discovery::service::warnings` for why those are recorded typed and coded
        // here rather than pushed as sentences when they happen.
        let mut warnings = session.pushed_warnings();
        // Those were logged as they were pushed. The ones coded below are built here, so this
        // is where they are logged.
        let already_logged = warnings.len();

        if let Ok(records) = session.incomplete_interface_walks.lock() {
            warnings.extend(warnings::warn_incomplete_interface_walks(&records));
        }
        if let Ok(records) = session.incomplete_snmp_walks.lock() {
            warnings.extend(warnings::warn_incomplete_snmp_walks(&records));
        }
        // Directly after the shortfalls, because on a device that produced both the two warnings
        // are halves of one story: why the read stopped, and what the device said was waiting.
        if let Ok(records) = session.contradicted_claims.lock() {
            warnings.extend(warnings::warn_contradicted_claims(&records));
        }
        if let Ok(records) = session.unresolved_lldp_ports.lock() {
            warnings.extend(warnings::warn_unresolved_lldp_ports(&records));
        }
        if let Ok(records) = session.malformed_neighbours.lock() {
            warnings.extend(warnings::warn_malformed_neighbours(&records));
        }
        if let Ok(records) = session.snmp_collected_nothing.lock() {
            warnings.extend(warnings::warn_snmp_collected_nothing(&records));
        }
        if let Ok(records) = session.vlan_recording_failures.lock() {
            warnings.extend(warnings::warn_vlan_recording_failures(&records));
        }
        if let Ok(records) = session.vlan_ports_unresolved.lock() {
            warnings.extend(warnings::warn_vlan_ports_unresolved(&records));
        }
        if let Ok(records) = session.equal_reach_integrations.lock() {
            warnings.extend(warnings::warn_equal_reach_integrations(&records));
        }
        if let Ok(records) = session.unreached_guests.lock() {
            warnings.extend(warnings::warn_unreached_guests(&records));
        }
        if let Ok(issues) = session.credential_issues.lock() {
            warnings.extend(warnings::warn_credential_issues(&issues));
        }
        for warning in &warnings[already_logged..] {
            warning.log();
        }

        truncate_warnings(&mut warnings);
        let mut credential_results = session
            .credential_results
            .lock()
            .map(|r| {
                r.iter()
                    .map(|(id, outcome)| CredentialRunResult {
                        credential_id: *id,
                        outcome: outcome.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // A listed host is named by the id it was submitted under. Resolve it to the server's, and
        // drop one that was never created: nothing under a host the server didn't get is removed.
        for result in &mut credential_results {
            if let CredentialRunOutcome::Collected {
                hosts_with_guests_listed,
                ..
            } = &mut result.outcome
            {
                let mut resolved = Vec::with_capacity(hosts_with_guests_listed.len());
                for id in hosts_with_guests_listed.iter() {
                    if let Some(server_id) = self.entity_buffer.created_host_id(id).await {
                        resolved.push(server_id);
                    }
                }
                *hosts_with_guests_listed = resolved;
            }
        }

        let warning_count = warnings.len();
        let terminal_update = terminal_update(
            &discovery_result,
            cancel.is_cancelled(),
            final_progress,
            warnings,
            credential_results,
            crate::server::shared::clock::now(),
        );
        match terminal_update.phase {
            DiscoveryPhase::Complete => tracing::info!(
                session_id = %session_id,
                progress = 100,
                warnings = warning_count,
                "Discovery session completed successfully"
            ),
            DiscoveryPhase::Cancelled => tracing::warn!(
                session_id = %session_id,
                progress = %final_progress,
                "Discovery session cancelled"
            ),
            _ => {
                tracing::error!(
                    session_id = %session_id,
                    progress = %final_progress,
                    reason = ?terminal_update.reason,
                    error = terminal_update.error.as_deref().unwrap_or_default(),
                    "Discovery session failed"
                );
                cancel.cancel();
            }
        }

        // Snapshot canonical IDs of entities scanned this session BEFORE
        // clear_all wipes the buffer. Rides the terminal payload over the
        // wire as `DiscoveryUpdatePayload.scanned`; per-entity FK-update
        // subscribers consume it server-side via the in-memory
        // `EntityOperation::Created` event for the historical Discovery row.
        let scanned = self.entity_buffer.get_scanned_ids().await;

        let terminal_payload = match delivery {
            TerminalDelivery::Report => {
                // Report the terminal update (in DaemonPoll mode, this POSTs to server)
                self.report_discovery_update_with_scanned(
                    terminal_update.clone(),
                    Some(scanned.clone()),
                )
                .await?;
                let mut terminal_payload = DiscoveryUpdatePayload::from_state_and_update(
                    self.discovery_type.clone(),
                    session.info.clone(),
                    terminal_update,
                );
                terminal_payload.scanned = Some(scanned);
                terminal_payload
            }
            TerminalDelivery::PersistThenReport => {
                self.persist_and_report(&session, terminal_update, scanned)
                    .await
            }
        };

        // Store terminal payload for ServerPoll mode - the server polls for progress
        // and needs to receive the terminal state even after current_session is cleared.
        // This payload persists until a new session starts.
        let mut stored_terminal = self.terminal_payload.write().await;
        *stored_terminal = Some(terminal_payload);
        drop(stored_terminal);

        // Clear entity buffer - all await_*() calls have completed by now
        // (either successfully found Created entries or timed out)
        self.entity_buffer.clear_all().await;

        let mut current_session = self.session.write().await;
        if let Some(session) = current_session.as_ref()
            && session.info.session_id == session_id
        {
            *current_session = None;
        }

        Ok(())
    }

    /// Report a discovery update to the server. Non-critical: logs errors but doesn't fail.
    async fn report_discovery_update(&self, update: DiscoverySessionUpdate) -> Result<(), Error> {
        self.report_discovery_update_with_scanned(update, None)
            .await
    }

    /// Report a discovery update to the server, optionally including the
    /// terminal `ScannedEntityIds` payload for FK-update subscribers.
    /// Non-critical: logs errors but doesn't fail.
    async fn report_discovery_update_with_scanned(
        &self,
        update: DiscoverySessionUpdate,
        scanned: Option<crate::server::daemons::r#impl::api::ScannedEntityIds>,
    ) -> Result<(), Error> {
        use std::sync::atomic::Ordering;

        let session = self.get_session().await?;

        // Map progress for scanning updates through the session's progress range
        let update = if update.phase == DiscoveryPhase::Scanning {
            let start = session.progress_range_start.load(Ordering::Relaxed);
            let end = session.progress_range_end.load(Ordering::Relaxed);
            DiscoverySessionUpdate {
                progress: map_progress(update.progress, start, end),
                ..update
            }
        } else {
            update
        };

        let payload = self.wire_payload(&session, update, scanned);

        // A ServerPoll server collects updates by polling: the session atomics while it runs,
        // then `terminal_payload`.
        let Some(api_client) = &self.api_client else {
            return Ok(());
        };

        // The terminal report is the run's outcome: without it the server's stall sweep records
        // the run as failed, so it is retried. Progress updates are best-effort; the next one
        // supersedes a lost one.
        if payload.phase.is_terminal() {
            if let Err(e) = send_terminal_report(
                || self.post_session_update(api_client, &session, &payload),
                TERMINAL_REPORT_BACKOFF,
            )
            .await
            {
                tracing::error!(
                    session_id = %session.info.session_id,
                    phase = %payload.phase,
                    error = %e,
                    "The run's final report did not reach the server; the server will record the run as stalled"
                );
            }
        } else {
            let _ = self
                .post_session_update(api_client, &session, &payload)
                .await;
        }

        Ok(())
    }

    /// The update as the server receives it: the session's identity, what the scan found, and when
    /// it last advanced.
    pub(super) fn wire_payload(
        &self,
        session: &super::base::DiscoverySession,
        update: DiscoverySessionUpdate,
        scanned: Option<crate::server::daemons::r#impl::api::ScannedEntityIds>,
    ) -> DiscoveryUpdatePayload {
        use std::sync::atomic::Ordering;

        let mut payload = DiscoveryUpdatePayload::from_state_and_update(
            self.discovery_type.clone(),
            session.info.clone(),
            update,
        );
        payload.scanned = scanned;
        payload.last_activity_at = Some(session.last_activity_at());

        // Populate estimation fields from session atomics
        let hosts = session.hosts_discovered.load(Ordering::Relaxed);
        if hosts > 0 {
            payload.hosts_discovered = Some(hosts);
        }
        let estimate = session.estimated_remaining_secs.load(Ordering::Relaxed);
        if estimate != u32::MAX {
            payload.estimated_remaining_secs = Some(estimate);
        }
        payload
    }

    /// Record a credential attempt that did not succeed, if it is worth telling the operator.
    ///
    /// The one route an integration has to the operator, and the reason the session's buffers are
    /// not `pub`. Whether an attempt is a *finding* is not an integration's call to make — it
    /// turns on whether the user pinned this credential to this host or it is a site default
    /// tried at every address in the subnet, which the integration cannot see. The judgement
    /// lives in [`warnings::issue_for_attempt`] so both callers share it.
    pub async fn record_attempt_failure(
        &self,
        integration: CredentialQueryPayloadDiscriminants,
        ip: std::net::IpAddr,
        outcome: warnings::AttemptOutcome,
        message: String,
        user_assigned: bool,
        credential_id: Option<uuid::Uuid>,
    ) {
        let Some(issue) = warnings::issue_for_attempt(
            integration,
            ip,
            outcome,
            message,
            user_assigned,
            credential_id,
        ) else {
            return;
        };
        if let Ok(session) = self.get_session().await
            && let Ok(mut issues) = session.credential_issues.lock()
        {
            issues.push(issue);
        }
    }

    /// Record the SNMP data groups this host came up short on.
    pub async fn record_snmp_shortfalls(&self, records: Vec<warnings::IncompleteSnmpWalk>) {
        if records.is_empty() {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.incomplete_snmp_walks.lock()
        {
            buffer.extend(records);
        }
    }

    /// Record the device's own figures that this host's collection contradicted.
    ///
    /// Kept apart from [`Self::record_snmp_shortfalls`] because the two answer different
    /// questions and a device can warrant both: one says why the read stopped, the other says
    /// what the device claimed was there to read.
    pub async fn record_contradicted_claims(&self, records: Vec<warnings::ContradictedClaim>) {
        if records.is_empty() {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.contradicted_claims.lock()
        {
            buffer.extend(records);
        }
    }

    /// Hand a batch of already-classified credential issues to the session.
    ///
    /// `probe_integrations` has no session handle, so it returns its issues for the caller to
    /// deliver — and a caller that forgets makes them disappear after being correctly built. That
    /// is exactly what the localhost phase did, so a wrong Docker socket credential on the daemon
    /// host reported nothing at all. One method both callers share, rather than the delivery being
    /// re-implemented (or not) per phase.
    pub async fn record_credential_issues(&self, issues: &[warnings::CredentialIssue]) {
        if issues.is_empty() {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.credential_issues.lock()
        {
            buffer.extend(issues.iter().cloned());
        }
    }

    /// Apply `f` to a credential's run outcome, creating the empty outcome for its type first.
    async fn with_credential_result(
        &self,
        credential_id: uuid::Uuid,
        integration: CredentialQueryPayloadDiscriminants,
        f: impl FnOnce(&mut CredentialRunOutcome),
    ) {
        if let Ok(session) = self.get_session().await
            && let Ok(mut results) = session.credential_results.lock()
        {
            f(results
                .entry(credential_id)
                .or_insert_with(|| CredentialRunOutcome::empty_for(integration)));
        }
    }

    /// A credential collected from one more host.
    pub async fn record_collected(
        &self,
        credential_id: uuid::Uuid,
        integration: CredentialQueryPayloadDiscriminants,
    ) {
        self.with_credential_result(credential_id, integration, |o| {
            if let CredentialRunOutcome::Collected { hosts, .. } = o {
                *hosts += 1;
            }
        })
        .await;
    }

    /// A credential's collection listed every guest of `host_id`, stopped ones included. The id
    /// may be the one the host was submitted under; the terminal update resolves it to the
    /// server's.
    pub async fn record_guests_listed(
        &self,
        credential_id: uuid::Uuid,
        integration: CredentialQueryPayloadDiscriminants,
        host_id: uuid::Uuid,
    ) {
        self.with_credential_result(credential_id, integration, |o| {
            if let CredentialRunOutcome::Collected {
                hosts_with_guests_listed,
                ..
            } = o
                && !hosts_with_guests_listed.contains(&host_id)
            {
                hosts_with_guests_listed.push(host_id);
            }
        })
        .await;
    }

    /// Record what one SSH script did on one host, whether it succeeded or not.
    pub async fn record_ssh_script_run(
        &self,
        credential_id: uuid::Uuid,
        run: crate::server::credentials::r#impl::types::ssh_script::SshScriptRun,
    ) {
        self.with_credential_result(
            credential_id,
            CredentialQueryPayloadDiscriminants::Ssh,
            |o| {
                if let CredentialRunOutcome::SshScript { runs } = o {
                    runs.push(run);
                }
            },
        )
        .await;
    }

    /// Record whether one address woke. See [`CredentialRunOutcome::record_wake_on_lan`].
    pub async fn record_wake_on_lan(
        &self,
        credential_id: uuid::Uuid,
        result: crate::server::credentials::r#impl::run_results::WakeOnLanResult,
    ) {
        self.with_credential_result(
            credential_id,
            CredentialQueryPayloadDiscriminants::WakeOnLan,
            |o| o.record_wake_on_lan(result),
        )
        .await;
    }

    /// Record LLDP neighbours whose local port could not be matched to an interface.
    pub async fn record_unresolved_lldp_ports(&self, record: warnings::UnresolvedLldpPorts) {
        if record.unresolved == 0 && record.dropped == 0 {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.unresolved_lldp_ports.lock()
        {
            buffer.push(record);
        }
    }

    /// Record a device that answered the credential and returned nothing from any table.
    pub async fn record_snmp_collected_nothing(&self, record: warnings::SnmpCollectedNothing) {
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.snmp_collected_nothing.lock()
        {
            buffer.push(record);
        }
    }

    /// Record neighbour records discarded for missing the identifier L2 resolution needs.
    pub async fn record_malformed_neighbours(&self, record: warnings::MalformedNeighbours) {
        if record.discarded == 0 {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.malformed_neighbours.lock()
        {
            buffer.push(record);
        }
    }

    /// Record that two full-ifTable integrations collected this host, if they did.
    ///
    /// Called where the host is submitted, after every integration has run, because `HostData`
    /// holds the detection and has no route to the session itself.
    pub async fn record_equal_reach_integrations(&self, ip: IpAddr, host_data: &HostData) {
        let Some((first, second)) = host_data.equal_reach_integrations() else {
            return;
        };
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.equal_reach_integrations.lock()
        {
            buffer.push(warnings::EqualReachIntegrations { ip, first, second });
        }
    }

    /// Record a hypervisor guest this scan reaches no ports on.
    pub async fn record_unreached_guest(&self, record: warnings::UnreachedHypervisorGuest) {
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.unreached_guests.lock()
        {
            buffer.push(record);
        }
    }

    /// Record a device whose VLAN tables name member ports that match none of its interfaces.
    /// A record with nothing unresolved is dropped, so callers pass the count as they have it.
    pub async fn record_vlan_ports_unresolved(&self, record: warnings::VlanPortsUnresolved) {
        if record.unresolved == 0 {
            return;
        }
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.vlan_ports_unresolved.lock()
        {
            buffer.push(record);
        }
    }

    /// Record a device whose VLAN table was read and could not be saved.
    pub async fn record_vlan_recording_failure(&self, ip: std::net::IpAddr) {
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.vlan_recording_failures.lock()
        {
            buffer.push(warnings::VlanRecordingFailed { ip });
        }
    }

    /// Record an ifTable walk that fell short, and in which of the two ways.
    pub async fn record_interface_shortfall(&self, record: warnings::IncompleteInterfaceWalk) {
        if let Ok(session) = self.get_session().await
            && let Ok(mut buffer) = session.incomplete_interface_walks.lock()
        {
            buffer.push(record);
        }
    }

    /// Report scanning progress, `percent` being progress within the current phase. Mode-aware:
    /// DaemonPoll POSTs to server, ServerPoll updates session atomics only.
    pub async fn report_progress(&self, percent: u8) -> Result<(), Error> {
        use std::sync::atomic::Ordering;

        let session = self.get_session().await?;
        let start = session.progress_range_start.load(Ordering::Relaxed);
        let end = session.progress_range_end.load(Ordering::Relaxed);
        self.report_overall_progress(map_progress(percent, start, end))
            .await
    }

    /// Resend the session's current progress unchanged, so the server can tell a long quiet
    /// stretch of a live scan from a daemon that has gone away. Its stall sweep fails a session
    /// after five minutes without an update.
    pub async fn heartbeat(&self) -> Result<(), Error> {
        use std::sync::atomic::Ordering;

        let session = self.get_session().await?;
        // Already overall progress: passing it through `report_progress` would map it into the
        // phase's range a second time.
        self.report_overall_progress(session.last_progress.load(Ordering::Relaxed))
            .await
    }

    /// Record that the scan advanced: see [`super::base::DiscoverySession::last_activity_ms`].
    pub async fn stamp_activity(&self) {
        if let Ok(session) = self.get_session().await {
            session.stamp_activity();
        }
    }

    /// Track a deep scan of `ip` until the guard drops. `None` without a session.
    pub async fn track_deep_scan(&self, ip: IpAddr) -> Option<super::base::DeepScanInFlight> {
        self.get_session()
            .await
            .ok()
            .map(|session| session.track_deep_scan(ip))
    }

    /// Report progress already mapped to the whole session.
    async fn report_overall_progress(&self, percent: u8) -> Result<(), Error> {
        use crate::daemon::discovery::types::base::DiscoverySessionUpdate;
        use std::sync::atomic::Ordering;

        let session = self.get_session().await?;
        let last_report_time = &session.last_progress_report_time;
        let last_progress = &session.last_progress;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let last_time = last_report_time.load(Ordering::Relaxed);

        // A rise is the scan advancing whether or not this one is sent.
        if percent > last_progress.load(Ordering::Relaxed) {
            session.stamp_activity();
        }

        let Some(percent) = progress_decision(
            percent,
            last_progress.load(Ordering::Relaxed),
            now,
            last_time,
        ) else {
            return Ok(());
        };

        if last_report_time
            .compare_exchange(last_time, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return Ok(());
        }

        last_progress.store(percent, Ordering::Relaxed);

        // A ServerPoll server reads progress from the session atomics when it polls.
        if let Some(api_client) = &self.api_client {
            let update = DiscoverySessionUpdate::scanning(percent);
            let mut payload = DiscoveryUpdatePayload::from_state_and_update(
                self.discovery_type.clone(),
                session.info.clone(),
                update,
            );
            payload.last_activity_at = Some(session.last_activity_at());

            let hosts = session.hosts_discovered.load(Ordering::Relaxed);
            if hosts > 0 {
                payload.hosts_discovered = Some(hosts);
            }
            let estimate = session.estimated_remaining_secs.load(Ordering::Relaxed);
            if estimate != u32::MAX {
                payload.estimated_remaining_secs = Some(estimate);
            }

            let _ = self
                .post_session_update(api_client, &session, &payload)
                .await;
        }

        Ok(())
    }

    /// POST a session update, counting failures in a row so the log shows a daemon losing touch
    /// with the server before the server gives up on the session.
    pub(super) async fn post_session_update(
        &self,
        api_client: &DaemonApiClient,
        session: &super::base::DiscoverySession,
        payload: &DiscoveryUpdatePayload,
    ) -> Result<(), Error> {
        use std::sync::atomic::Ordering;

        let path = format!("/api/v1/discoveries/{}/update", session.info.session_id);
        let result = api_client
            .post_no_data(&path, payload, "Failed to report discovery update")
            .await;
        match &result {
            Err(e) => {
                let failures = session
                    .consecutive_report_failures
                    .fetch_add(1, Ordering::Relaxed)
                    + 1;
                tracing::warn!(
                    session_id = %session.info.session_id,
                    phase = %payload.phase,
                    consecutive_failures = failures,
                    error = %e,
                    "Failed to report discovery update"
                );
            }
            Ok(()) => {
                let failures = session
                    .consecutive_report_failures
                    .swap(0, Ordering::Relaxed);
                if failures > 0 {
                    tracing::info!(
                        session_id = %session.info.session_id,
                        failed_before = failures,
                        "Discovery updates reaching the server again"
                    );
                }
            }
        }
        result
    }

    /// Create a host an integration discovered, checked against what that integration declares
    /// it reports ([`CredentialIntegration::host_virtualizations`]) and collects
    /// ([`CredentialIntegration::collects`]).
    ///
    /// The way an integration submits a host it found: [`Self::create_host`] is private to this
    /// module tree. A host carrying a kind of virtualization or a category of data its integration
    /// does not declare fails a debug assertion, so tests and debug builds catch it; a release
    /// build warns and submits it anyway, since the gap is in the declaration (and the docs built
    /// from it), not in the host.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_integration_host(
        &self,
        integration: CredentialIntegration,
        host: Host,
        ip_addresses: Vec<IPAddress>,
        ports: Vec<Port>,
        services: Vec<Service>,
        interfaces: Vec<Interface>,
        subnets: Vec<Subnet>,
        interfaces_complete: bool,
        interface_data_complete: InterfaceDataComplete,
        cancel: &CancellationToken,
    ) -> Result<HostResponse, Error> {
        report_undeclared_collection(
            Producer::Integration(integration),
            undeclared_in_submitted_host(
                Producer::Integration(integration),
                &host,
                &ip_addresses,
                &ports,
                &services,
                &interfaces,
            ),
        );
        self.create_scanned_integration_host(
            integration,
            host,
            ip_addresses,
            ports,
            services,
            interfaces,
            subnets,
            interfaces_complete,
            interface_data_complete,
            cancel,
        )
        .await
    }

    /// Submit the host an integration is running against, ahead of the scan's own submission of
    /// it. Checked for virtualization like [`Self::create_integration_host`], but not for
    /// collected data: the host already carries what the scan and earlier integrations found,
    /// and `execute_with_progress_reporting` checks what this integration added to it.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_scanned_integration_host(
        &self,
        integration: CredentialIntegration,
        host: Host,
        ip_addresses: Vec<IPAddress>,
        ports: Vec<Port>,
        services: Vec<Service>,
        interfaces: Vec<Interface>,
        subnets: Vec<Subnet>,
        interfaces_complete: bool,
        interface_data_complete: InterfaceDataComplete,
        cancel: &CancellationToken,
    ) -> Result<HostResponse, Error> {
        if let Some(kind) = undeclared_virtualization(integration, &host) {
            tracing::warn!(
                integration = ?integration,
                virtualization = ?kind,
                "An integration submitted a host with a virtualization it does not declare reporting"
            );
            debug_assert!(
                false,
                "{integration:?} submitted a {kind:?} host; add it to host_virtualizations()"
            );
        }
        self.create_host(
            host,
            ip_addresses,
            ports,
            services,
            interfaces,
            subnets,
            interfaces_complete,
            interface_data_complete,
            PortCoverage::default(),
            cancel,
        )
        .await
    }

    /// Create a host with its children.
    /// DaemonPoll: POSTs to server. ServerPoll: buffers for server to poll.
    ///
    /// Private to the discovery service: integrations submit through
    /// [`Self::create_integration_host`], which checks what they report.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::daemon::discovery::service) async fn create_host(
        &self,
        host: Host,
        ip_addresses: Vec<IPAddress>,
        ports: Vec<Port>,
        services: Vec<Service>,
        interfaces: Vec<Interface>,
        subnets: Vec<Subnet>,
        interfaces_complete: bool,
        interface_data_complete: InterfaceDataComplete,
        mut port_coverage: PortCoverage,
        cancel: &CancellationToken,
    ) -> Result<HostResponse, Error> {
        let pending_id = host.id;
        // A host to submit is the scan advancing, however long the submission takes.
        self.stamp_activity().await;
        let (mut ip_addresses, mut interfaces) = (ip_addresses, interfaces);
        retain_submittable_addresses(&mut ip_addresses, &mut interfaces);
        port_coverage.merge(container_port_coverage(&ip_addresses, &ports, &services));

        let request = DiscoveryHostRequest {
            host,
            ip_addresses,
            ports,
            services,
            interfaces,
            subnets,
            interfaces_complete,
            interface_data_complete,
            port_coverage,
            // This daemon is this build; it submits the current shape by construction.
            superseded_wire_shape: false,
        };

        self.entity_buffer.push_host(request.clone()).await;

        match &self.api_client {
            Some(api_client) => {
                // Each attempt waits for a submission of its own: see `HostSubmitter`.
                let response: HostResponse = (|| async {
                    self.host_submitter
                        .post(api_client, &request, "Failed to create host", cancel)
                        .await
                })
                .retry(
                    ExponentialBuilder::default()
                        .with_min_delay(Duration::from_millis(500))
                        .with_max_delay(Duration::from_secs(30))
                        .with_max_times(ENTITY_CREATION_MAX_RETRIES),
                )
                .when(|e| {
                    !cancel.is_cancelled()
                        && e.downcast_ref::<ApiErrorResponse>().is_none()
                        && !ServerResponseError::is_rejection(e)
                })
                .notify(|e, dur| tracing::warn!("Retrying host creation after {:?}: {}", dur, e))
                .await?;

                self.entity_buffer
                    .mark_host_created(pending_id, response.clone())
                    .await;

                Ok(response)
            }
            None => {
                let confirmed = self
                    .entity_buffer
                    .await_host(&pending_id, SERVER_POLL_CONFIRMATION_TIMEOUT, cancel)
                    .await
                    .ok_or_else(|| {
                        if cancel.is_cancelled() {
                            anyhow!("Discovery cancelled while waiting for host creation")
                        } else {
                            anyhow!("Timeout waiting for host creation confirmation from server")
                        }
                    })?;

                // The confirmed children, not `request.*`: the server remaps services and
                // addresses onto existing rows, and DaemonPoll hands those real ids back too.
                Ok(HostResponse::from_host_with_children(
                    confirmed.host,
                    confirmed.ip_addresses,
                    confirmed.ports,
                    confirmed.services,
                    confirmed.interfaces,
                ))
            }
        }
    }

    /// Create a subnet.
    /// DaemonPoll: POSTs to server. ServerPoll: buffers for server to poll.
    pub async fn create_subnet(
        &self,
        subnet: &Subnet,
        cancel: &CancellationToken,
    ) -> Result<Subnet, Error> {
        let pending_id = subnet.id;

        self.entity_buffer.push_subnet(subnet.clone()).await;

        match &self.api_client {
            Some(api_client) => {
                let actual: Subnet = (|| async {
                    api_client
                        .post("/api/v1/subnets", subnet, "Failed to create subnet")
                        .await
                })
                .retry(
                    ExponentialBuilder::default()
                        .with_min_delay(Duration::from_millis(500))
                        .with_max_delay(Duration::from_secs(30))
                        .with_max_times(ENTITY_CREATION_MAX_RETRIES),
                )
                .notify(|e, dur| tracing::warn!("Retrying subnet creation after {:?}: {}", dur, e))
                .await?;

                self.entity_buffer
                    .mark_subnet_created(pending_id, actual.clone())
                    .await;

                Ok(actual)
            }
            None => self
                .entity_buffer
                .await_subnet(&pending_id, SERVER_POLL_CONFIRMATION_TIMEOUT, cancel)
                .await
                .ok_or_else(|| {
                    if cancel.is_cancelled() {
                        anyhow!("Discovery cancelled while waiting for subnet creation")
                    } else {
                        anyhow!("Timeout waiting for subnet creation confirmation from server")
                    }
                }),
        }
    }

    /// Upsert discovered VLANs. Returns mapping of vlan_number → entity UUID.
    /// DaemonPoll: POSTs to the server's VLAN discovery endpoint. ServerPoll: buffers the
    /// submission for the server's next poll and waits for its answer.
    pub async fn upsert_vlans(
        &self,
        vlans: Vec<crate::server::vlans::handlers::VlanDiscoveryItem>,
        site_id: Uuid,
        cancel: &CancellationToken,
    ) -> Result<std::collections::HashMap<u16, Uuid>, Error> {
        use crate::server::vlans::handlers::{VlanDiscoveryRequest, VlanDiscoveryResponse};

        let request = VlanDiscoveryRequest { site_id, vlans };

        let response: VlanDiscoveryResponse = match &self.api_client {
            Some(api_client) => {
                // `api_client.post` (→ `execute`) already strips the `ApiResponse` envelope and
                // returns the inner payload, so the type here must be the bare
                // `VlanDiscoveryResponse`, not `ApiResponse<VlanDiscoveryResponse>`. Wrapping it
                // made the daemon try to parse a second envelope out of `{"vlans":[...]}`, failing
                // with `missing field 'success'` and losing all VLAN resolution (GH #649).
                (|| async {
                    api_client
                        .post(
                            "/api/v1/vlans/discovery",
                            &request,
                            "Failed to upsert VLANs",
                        )
                        .await
                })
                .retry(
                    ExponentialBuilder::default()
                        .with_min_delay(Duration::from_millis(500))
                        .with_max_delay(Duration::from_secs(10))
                        .with_max_times(3),
                )
                .notify(|e, dur| tracing::warn!("Retrying VLAN upsert after {:?}: {}", dur, e))
                .await?
            }
            None => {
                let pending_id = self.entity_buffer.push_vlan_batch(request).await;
                self.entity_buffer
                    .await_vlan_batch(&pending_id, SERVER_POLL_CONFIRMATION_TIMEOUT, cancel)
                    .await
                    .ok_or_else(|| {
                        if cancel.is_cancelled() {
                            anyhow!("Discovery cancelled while waiting for VLAN upsert")
                        } else {
                            // Also what a server predating ServerPoll VLAN recording produces: it
                            // ignores the batch and never answers.
                            anyhow!("Timeout waiting for VLAN upsert confirmation from server")
                        }
                    })?
            }
        };

        let mut mapping = std::collections::HashMap::new();
        for item in response.vlans {
            mapping.insert(item.vlan_number, item.id);
        }
        // Record canonical VLAN IDs so the terminal payload's
        // `ScannedEntityIds.vlan_ids` includes them. Per-entity FK-update
        // subscribers consume this server-side.
        self.entity_buffer
            .push_scanned_vlans(mapping.values().copied())
            .await;
        Ok(mapping)
    }

    /// Run service matching against all registered service definitions.
    /// Returns matched services and ports. Pure logic — no side effects.
    /// Once a container's image identified it, definitions that only a page would match are skipped.
    ///
    /// Every port records `port_source` as what found it, except a port a client probe answered
    /// on, which records that probe.
    pub fn match_services(
        &self,
        host: &Host,
        baseline_params: &ServiceMatchBaselineParams,
        gateway_ips: &[IpAddr],
        daemon_id: &Uuid,
        site_id: &Uuid,
        port_source: AttributeSource,
    ) -> Result<(Vec<Service>, Vec<Port>), Error> {
        let ServiceMatchBaselineParams {
            all_ports,
            container_image,
            ..
        } = baseline_params;

        let mut services = Vec::new();
        let mut host_ports = Vec::new();
        let mut unbound_ports = all_ports.to_vec();
        let mut claimed_ports: Vec<PortType> = Vec::new();
        let mut container_matched = false;
        let mut identified_by_image = false;

        for service_definition in ServiceDefinitionRegistry::in_match_order(*container_image) {
            let names_image =
                container_image.is_some_and(|image| service_definition.identifies_image(image));
            // A container on the LAN is a host of its own and can hold several services. Once its
            // image said what it is, a page naming another product is not a second one. A service
            // that answers a probe in its own protocol still is, and so is a generic one.
            if identified_by_image
                && !names_image
                && !ServiceDefinitionExt::is_generic(&service_definition)
                && service_definition
                    .discovery_pattern()
                    .client_probes()
                    .is_empty()
            {
                continue;
            }
            let service_params = ServiceMatchServiceParams {
                service_definition,
                matched_services: &services,
                unbound_ports: &unbound_ports,
                claimed_ports: &claimed_ports,
            };

            let params: DiscoverySessionServiceMatchParams<'_> =
                DiscoverySessionServiceMatchParams {
                    service_params,
                    baseline_params,
                    daemon_id,
                    discovery_type: &self.discovery_type,
                    site_id,
                    gateway_ips,
                    host_id: &host.id,
                };

            if let Some((service, mut ports, _endpoint)) = Service::from_discovery(params)
                && !container_matched
            {
                identified_by_image |= names_image;
                // A container (Docker or Podman) was matched as a service this round.
                if service
                    .base
                    .virtualization_metadata
                    .as_ref()
                    .and_then(|v| v.container_id())
                    .is_some()
                {
                    container_matched = true
                }

                let bound_port_types: Vec<PortType> =
                    ports.iter().map(|p| p.base.port_type).collect();

                host_ports.append(&mut ports);
                unbound_ports.retain(|p| !bound_port_types.contains(p));
                claimed_ports.extend(bound_port_types);
                services.push(service);
            }
        }

        services.sort_by_key(|a| {
            -(match &a.base.source {
                EntitySource::DiscoveryWithMatch { details, .. } => {
                    (details.confidence as i32)
                        + if a.base.service_definition.has_logo() {
                            1
                        } else {
                            0
                        }
                }
                _ => MatchConfidence::NotApplicable as i32,
            })
        });

        host_ports.extend(unbound_ports.into_iter().map(Port::new_hostless));
        for port in &mut host_ports {
            // A port no scan found reached the host from an mDNS advertisement.
            let advertised_only = !all_ports.contains(&port.base.port_type)
                && baseline_params
                    .dns_sd
                    .as_ref()
                    .is_some_and(|h| h.advertised_ports().any(|p| p == port.base.port_type));
            let found_by = if advertised_only {
                AttributeSource::DnsSdServicePort
            } else {
                port_source
            };
            // The map has no order, so where two probes answered on one port the choice is made
            // by name to keep it stable across scans.
            port.base.port_source = baseline_params
                .client_responses
                .iter()
                .filter(|(_, ports)| ports.contains(&port.base.port_type))
                .map(|(probe, _)| *probe)
                .min_by_key(|probe| probe.id())
                .map_or(found_by, AttributeSource::Probe);
        }

        Ok((services, host_ports))
    }

    /// Build a HostData from scan results: creates host entity, runs service matching, names host.
    pub async fn build_host_from_scan(
        &self,
        params: ServiceMatchBaselineParams<'_>,
        hostname: Option<HostHostnameAttributed>,
        host_naming_fallback: HostNamingFallback,
        port_source: AttributeSource,
    ) -> Result<Option<HostData>, Error> {
        let ServiceMatchBaselineParams { ip_address, .. } = params;

        let daemon_id = self.daemon_id().await?;
        let site_id = self.site_id().await?;
        let session = self.get_session().await?;
        let gateway_ips = session.gateway_ips.clone();

        let mut host = Host::new(HostBase {
            name: HostName::unnamed(),
            hostname,
            tags: Vec::new(),
            site_id,
            description: None,
            source: EntitySource::Discovery,
            virtualization_metadata: None,
            virtualization_service_id: None,
            virtualization_interface_id: None,
            sys_descr: None,
            sys_object_id: None,
            sys_location: None,
            sys_contact: None,
            management_url: None,
            chassis_id: None,
            sys_name: None,
            manufacturer: None,
            model: None,
            serial_number: None,
            asset_tag: None,
            firmware_revision: None,
            software_revision: None,
            os: None,
            matched_device_type: None,
            spanning_tree: None,
            credential_assignments: vec![],
        });

        let ip_addresses = vec![ip_address.clone()];

        let (services, ports) = self.match_services(
            &host,
            &params,
            &gateway_ips,
            &daemon_id,
            &site_id,
            port_source,
        )?;

        // Determine host name
        let best_service_name = services
            .iter()
            .find(|s| !ServiceDefinitionExt::is_generic(&s.base.service_definition))
            .map(|s| s.base.service_definition.name().to_string());

        // Only names go in `name`. The hostname and the address are identifiers with their own
        // columns, and the display ladder shows them without a copy (see the placement rule in
        // `hosts::impl::name`). The one name a scan can derive is a guess from the best
        // non-generic service, stored only when the user chose that fallback. It ranks below the
        // identifiers, and an integration that knows a human-assigned name replaces it later,
        // during `execute()`.
        if let (HostNamingFallback::BestService, Some(service)) =
            (host_naming_fallback, best_service_name)
        {
            host.base.apply_name(HostName::from_service(service));
        }

        // A DNS-SD instance name is what the owner typed during setup — "Living Room TV" rather
        // than "chromecast-a1b2c3" — so it outranks everything the scan can derive and applies
        // after them. `apply_name` compares rungs, so this is a no-op against a name a person
        // typed into Scanopy or one an integration read back out of a controller.
        if let Some(dns_sd) = params.dns_sd
            && let Some(instance_name) = &dns_sd.instance_name
        {
            host.base
                .apply_name(HostName::from_dns_sd(instance_name.clone()));
        }

        tracing::info!(
            ip = %ip_address.base.ip_address,
            host_name = %host.base.name,
            service_count = %services.len(),
            port_count = %ports.len(),
            "Processed host",
        );

        Ok(Some(HostData::new(
            host,
            services,
            ports,
            ip_addresses,
            vec![],
            vec![],
        )))
    }
}

fn map_progress(raw: u8, start: u8, end: u8) -> u8 {
    if start == 0 && end == 100 {
        return raw;
    }
    start + (raw as f64 * (end - start) as f64 / 100.0) as u8
}

/// Whether to report progress now, and the value to report.
///
/// A rise, or 100, reports at once, spaced at least 10s apart below 100. An unchanged value
/// reports only once 30s have passed since the last report, as a heartbeat. The reported value
/// never falls below what was already reported.
fn progress_decision(
    percent: u8,
    reported: u8,
    now_secs: u64,
    last_report_secs: u64,
) -> Option<u8> {
    let changed = percent > reported || percent == 100;
    let heartbeat_due = now_secs >= last_report_secs + 30;

    if !changed && !heartbeat_due {
        return None;
    }
    if percent < 100 && !heartbeat_due && now_secs < last_report_secs + 10 {
        return None;
    }
    Some(percent.max(reported))
}

/// A session the daemon ended itself rather than one that failed.
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryAbort {
    /// The session outlived its maximum duration: some part of it stopped responding and never
    /// reached the checks that enforce the limit from inside the scan.
    #[error(
        "The scan ran for {elapsed_secs}s, past its {cap_secs}s maximum, and was stopped. \
         Part of the scan stopped responding."
    )]
    Watchdog { elapsed_secs: u64, cap_secs: u64 },
    /// The session kept running and stopped advancing: nothing raised its progress, created a
    /// host or finished a deep scan or integration for `quiet_secs`.
    #[error(
        "The scan made no progress for {} minutes and was stopped. {}",
        quiet_secs / 60,
        in_flight_sentence(in_flight)
    )]
    StoppedAdvancing {
        quiet_secs: u64,
        /// The addresses being deep-scanned when it was stopped.
        in_flight: Vec<IpAddr>,
    },
    /// The session's heartbeat loop went `silent_secs` without running: its task stopped
    /// yielding. Reported when the task ended on its abort; one that kept running is `Stuck`.
    #[error(
        "The scan stopped responding and sent no update for {silent_secs}s, so it was stopped."
    )]
    HeartbeatStopped { silent_secs: u64 },
    /// The session kept running after it was aborted, so the daemon exits for its supervisor to
    /// restart it.
    #[error(
        "The scan stopped responding during {phase} and did not stop within {stuck_secs}s. The \
         daemon restarted to recover."
    )]
    Stuck {
        phase: &'static str,
        stuck_secs: u64,
    },
}

/// How [`DiscoveryOps::finish_session`] delivers the terminal update.
enum TerminalDelivery {
    /// Report it, retrying for minutes in DaemonPoll mode.
    Report,
    /// Write it to the pending file, then make one bounded report attempt. For a daemon about to
    /// exit.
    PersistThenReport,
}

fn in_flight_sentence(in_flight: &[IpAddr]) -> String {
    if in_flight.is_empty() {
        return "No host was being deep-scanned.".to_string();
    }
    let ips: Vec<String> = in_flight.iter().map(|ip| ip.to_string()).collect();
    format!("Still deep-scanning: {}.", ips.join(", "))
}

/// The terminal update a run reports, from how it ended.
///
/// A watchdog abort is a failure with its own reason whatever the session's token says: the
/// session may well have been cancelled first and never reacted, which is the wedge the
/// watchdog exists for.
fn terminal_update(
    result: &Result<(), Error>,
    cancelled: bool,
    progress: u8,
    warnings: Vec<DiscoveryWarning>,
    credential_results: Vec<CredentialRunResult>,
    now: chrono::DateTime<Utc>,
) -> DiscoverySessionUpdate {
    let (phase, progress, error, reason) = match result {
        Ok(()) => (DiscoveryPhase::Complete, 100, None, None),
        Err(e) => match e.downcast_ref::<DiscoveryAbort>() {
            Some(abort @ DiscoveryAbort::Watchdog { .. }) => (
                DiscoveryPhase::Failed,
                progress,
                Some(abort.to_string()),
                Some(DiscoveryTerminalReason::WatchdogTimeout),
            ),
            Some(abort @ DiscoveryAbort::StoppedAdvancing { .. }) => (
                DiscoveryPhase::Failed,
                progress,
                Some(abort.to_string()),
                Some(DiscoveryTerminalReason::SessionStoppedAdvancing),
            ),
            // A fault the watchdog recovered by restarting the daemon. Its own reason raises a
            // FailedScans Issue that asks for a bug report with the daemon's log.
            Some(
                abort @ (DiscoveryAbort::Stuck { .. } | DiscoveryAbort::HeartbeatStopped { .. }),
            ) => (
                DiscoveryPhase::Failed,
                progress,
                Some(abort.to_string()),
                Some(DiscoveryTerminalReason::SessionStoppedResponding),
            ),
            None if cancelled => (DiscoveryPhase::Cancelled, progress, None, None),
            None => {
                let error = DiscoveryCriticalError::from_error_string(e.to_string())
                    .map(|e| e.to_string())
                    .unwrap_or(format!("Critical error: {}", e));
                (DiscoveryPhase::Failed, progress, Some(error), None)
            }
        },
    };

    DiscoverySessionUpdate {
        phase,
        progress,
        error,
        warnings,
        credential_results,
        finished_at: Some(now),
        reason,
    }
}

#[cfg(test)]
mod progress_decision_tests {
    use super::*;

    const LAST: u64 = 1_000;

    #[test]
    fn a_heartbeat_never_lowers_the_progress_already_reported() {
        // The integration heartbeat used to pass overall progress back through the phase mapping:
        // 3% overall in phase 1's 0-5% range came back as 0%, and since a heartbeat is due
        // regardless of change, 0% was stored and sent.
        let double_mapped = map_progress(3, 0, 5);

        assert_eq!(
            progress_decision(double_mapped, 3, LAST + 31, LAST),
            Some(3)
        );
    }

    #[test]
    fn completion_is_reported_however_recently_progress_was() {
        assert_eq!(progress_decision(100, 99, LAST, LAST), Some(100));
    }
}

#[cfg(test)]
mod terminal_update_tests {
    use super::*;

    fn watchdog_abort() -> Result<(), Error> {
        Err(DiscoveryAbort::Watchdog {
            elapsed_secs: 22_800,
            cap_secs: 22_200,
        }
        .into())
    }

    #[test]
    fn a_watchdog_stop_is_a_failure_with_its_own_reason_even_after_a_cancel() {
        // A session cancelled and then wedged is exactly what the watchdog ends. Reporting it
        // as cancelled would say the cancel worked.
        for cancelled in [false, true] {
            let update = terminal_update(
                &watchdog_abort(),
                cancelled,
                99,
                Vec::new(),
                Vec::new(),
                crate::server::shared::clock::now(),
            );

            assert_eq!(update.phase, DiscoveryPhase::Failed);
            assert_eq!(
                update.reason,
                Some(DiscoveryTerminalReason::WatchdogTimeout)
            );
        }
    }

    #[test]
    fn a_failure_the_daemon_did_not_classify_carries_no_reason_of_its_own() {
        // The server assigns the reason for an ordinary failure.
        let update = terminal_update(
            &Err(anyhow!("connection reset")),
            false,
            40,
            Vec::new(),
            Vec::new(),
            crate::server::shared::clock::now(),
        );

        assert_eq!(update.phase, DiscoveryPhase::Failed);
        assert_eq!(update.reason, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::services::r#impl::patterns::ClientProbe;
    use crate::server::shared::attribution;
    use tokio::sync::Mutex;
    use tokio::time::Instant;

    fn fast_backoff() -> ExponentialBuilder {
        ExponentialBuilder::new()
            .with_min_delay(Duration::from_millis(1))
            .with_max_delay(Duration::from_millis(1))
            .with_max_times(10)
    }

    fn server_error(status: u16) -> Error {
        use crate::daemon::shared::api_client::ServerResponseErrorType;
        let status = reqwest::StatusCode::from_u16(status).unwrap();
        Error::new(ServerResponseError {
            context: "Failed to report discovery update".into(),
            status,
            message: None,
            r#type: if status.is_client_error() {
                ServerResponseErrorType::Rejected
            } else {
                ServerResponseErrorType::ServerFault
            },
        })
    }

    /// A final report that fails to send goes again, and stops once the server takes it.
    #[tokio::test]
    async fn the_final_report_is_resent_until_the_server_takes_it() {
        let attempts = std::sync::atomic::AtomicUsize::new(0);

        let result = send_terminal_report(
            || async {
                match attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                    0 => Err(anyhow!("connection reset")),
                    1 => Err(server_error(503)),
                    _ => Ok(()),
                }
            },
            fast_backoff(),
        )
        .await;

        assert!(result.is_ok());
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    /// The server refusing the body is final: the same body gets the same answer.
    #[tokio::test]
    async fn a_rejected_final_report_is_not_resent() {
        let attempts = std::sync::atomic::AtomicUsize::new(0);

        let result = send_terminal_report(
            || async {
                attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err::<(), _>(server_error(422))
            },
            fast_backoff(),
        )
        .await;

        assert!(result.is_err());
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    fn empty_host_data() -> HostData {
        use crate::server::hosts::r#impl::base::{Host, HostBase};
        HostData::new(
            Host::new(HostBase::default()),
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
        )
    }

    fn port(name: &str, if_index: i32) -> Interface {
        use crate::server::interfaces::r#impl::base::{IfAdminStatus, IfOperStatus, InterfaceBase};
        Interface::new(InterfaceBase {
            host_id: Uuid::new_v4(),
            site_id: Uuid::new_v4(),
            if_index: Some(if_index),
            if_descr: Some(name.to_string()),
            if_name: Some(name.to_string()),
            if_alias: None,
            if_type: Some(6),
            speed_bps: None,
            admin_status: Some(IfAdminStatus::Up),
            oper_status: Some(IfOperStatus::Up),
            mac_address: None,
            ip_address_id: None,
            ip_configured: false,
            neighbor_candidates: Vec::new(),
            fdb_macs: None,
            native_vlan_id: None,
            vlan_ids: None,
            vlan_membership_source: AttributeSource::Unspecified,
            interface_source: AttributeSource::Probe(ClientProbe::Snmp),
        })
    }

    fn source(
        credential: CredentialQueryPayloadDiscriminants,
        scope: InterfaceViewScope,
    ) -> InterfaceSource {
        InterfaceSource { credential, scope }
    }

    const SNMP: CredentialQueryPayloadDiscriminants = CredentialQueryPayloadDiscriminants::Snmp;
    const GNMI: CredentialQueryPayloadDiscriminants = CredentialQueryPayloadDiscriminants::Gnmi;
    const UNIFI: CredentialQueryPayloadDiscriminants =
        CredentialQueryPayloadDiscriminants::UnifiController;

    /// The positive control for the attribute path: what an integration read reaches the host.
    ///
    /// Worth pinning on its own because the failure it guards against is a different type from
    /// the one below — a scan that stops delivering a model at all is not the same bug as one
    /// that delivers the wrong source's model.
    #[test]
    fn a_probes_model_reaches_the_host() {
        let mut data = empty_host_data();
        data.with_model(
            "WS-C2960X-48FPD-L".to_string(),
            AttributeSource::Probe(ClientProbe::Snmp),
        );

        assert_eq!(
            attribution::text_of(&data.host.base.model).as_deref(),
            Some("WS-C2960X-48FPD-L")
        );
    }

    /// The behaviour this item was taken for, at the layer it used to be decided by accident.
    ///
    /// This test was written first against the old `is_none()` gate, where it asserted the
    /// opposite: whichever integration ran first owned the value, so precedence was the order
    /// SNMP, the controllers and the app probes happen to run in. A controller's "Cisco Switch"
    /// beat SNMP's `WS-C2960X-48FPD-L` purely because controllers used to run first. Now the
    /// better reading wins whenever it arrives.
    #[test]
    fn a_better_reading_displaces_the_one_that_arrived_first() {
        let mut data = empty_host_data();
        data.with_model(
            "Cisco Switch".to_string(),
            AttributeSource::Probe(ClientProbe::UnifiController),
        );
        data.with_model(
            "WS-C2960X-48FPD-L".to_string(),
            AttributeSource::Probe(ClientProbe::Snmp),
        );

        assert_eq!(
            attribution::text_of(&data.host.base.model).as_deref(),
            Some("WS-C2960X-48FPD-L")
        );
    }

    /// The converse, and what makes the first test's ordering a decision rather than a race: a
    /// weaker source arriving later cannot undo it.
    #[test]
    fn a_weaker_reading_arriving_later_is_ignored() {
        let mut data = empty_host_data();
        data.with_model(
            "WS-C2960X-48FPD-L".to_string(),
            AttributeSource::Probe(ClientProbe::Snmp),
        );
        data.with_model(
            "Cisco Switch".to_string(),
            AttributeSource::Probe(ClientProbe::UnifiController),
        );

        assert_eq!(
            attribution::text_of(&data.host.base.model).as_deref(),
            Some("WS-C2960X-48FPD-L")
        );
    }

    /// SNMP persists a bare interface set at its checkpoint and swaps in the enriched one once the
    /// neighbour and FDB queries return. That is one contributor revising itself, so the second
    /// offer replaces the first rather than being merged into a doubled list.
    #[test]
    fn a_contributor_revising_its_own_set_replaces_it() {
        let mut host_data = empty_host_data();
        let full = source(SNMP, InterfaceViewScope::FullIfTable);

        host_data.contribute_interfaces(
            full,
            vec![port("Gi0/1", 1), port("Gi0/2", 2)],
            true,
            InterfaceDataComplete::none(),
        );
        host_data.contribute_interfaces(
            full,
            vec![port("Gi0/1", 1), port("Gi0/2", 2), port("Vlan1", 100)],
            true,
            InterfaceDataComplete::default(),
        );

        assert_eq!(host_data.interfaces.len(), 3);
        assert!(host_data.interfaces_complete);
        assert!(host_data.interface_data_complete.lldp);
        assert_eq!(
            host_data.equal_reach_integrations(),
            None,
            "one contributor revising itself is not a second integration"
        );
    }

    /// A controller's ports being a subset of the ifTable is the ordinary case, and it must cost
    /// nothing: the ifTable rows stand, no row is duplicated, and both completeness verdicts come
    /// out exactly as the ifTable contributor stated them — including its authority to prune.
    #[test]
    fn a_subset_of_physical_ports_merges_without_weakening_the_if_table() {
        let mut host_data = empty_host_data();

        host_data.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            vec![port("Gi0/1", 1), port("Gi0/2", 2), port("Vlan1", 100)],
            true,
            InterfaceDataComplete::default(),
        );
        host_data.contribute_interfaces(
            source(UNIFI, InterfaceViewScope::PhysicalPortsOnly),
            vec![port("Gi0/1", 1), port("Gi0/2", 2)],
            false,
            InterfaceDataComplete {
                lldp: true,
                cdp: false,
                fdb: true,
                vlan_membership: false,
            },
        );

        assert_eq!(host_data.interfaces.len(), 3);
        assert!(host_data.interfaces_complete);
        assert!(host_data.interface_data_complete.cdp);
        assert_eq!(
            host_data.equal_reach_integrations(),
            None,
            "a controller beside an ifTable reader is the ordinary case, not one to report"
        );
    }

    /// GH #890, a gateway scanned over SNMP that is also the controller: the controller's port 1
    /// is `lan` (kernel name eth0), and the walk's ifIndex 1 is `lo`. The controller's ports
    /// join the walk's rows by name and lend them their labels, and `lo` stays itself.
    #[test]
    fn a_controller_port_joins_the_walks_row_by_name_not_by_number() {
        use crate::server::interfaces::r#impl::base::if_type;

        let probed = |mut row: Interface, probe: ClientProbe| {
            row.base.interface_source = AttributeSource::Probe(probe);
            row
        };
        let mut lo = port("lo", 1);
        lo.base.if_type = Some(if_type::SOFTWARE_LOOPBACK);
        let walk: Vec<Interface> = std::iter::once(lo)
            .chain((0..4).map(|n| port(&format!("eth{n}"), n + 2)))
            .map(|row| probed(row, ClientProbe::Snmp))
            .collect();
        let controller: Vec<Interface> = ["lan", "lan2", "wan", "wan2"]
            .into_iter()
            .zip(0..)
            .map(|(label, n)| {
                let mut row = port(&format!("eth{n}"), n + 1);
                row.base.if_alias = Some(label.to_string());
                probed(row, ClientProbe::UnifiController)
            })
            .collect();

        let mut host_data = empty_host_data();
        host_data.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            walk,
            true,
            InterfaceDataComplete::default(),
        );
        host_data.contribute_interfaces(
            source(UNIFI, InterfaceViewScope::PhysicalPortsOnly),
            controller,
            false,
            InterfaceDataComplete::default(),
        );

        assert_eq!(host_data.interfaces.len(), 5);
        let alias_of = |name: &str| {
            host_data
                .interfaces
                .iter()
                .find(|i| i.base.if_name.as_deref() == Some(name))
                .and_then(|i| i.base.if_alias.clone())
        };
        assert_eq!(alias_of("lo"), None);
        assert_eq!(alias_of("eth0").as_deref(), Some("lan"));
        assert_eq!(alias_of("eth3").as_deref(), Some("wan2"));
    }

    /// SNMP and gNMI on one switch: both read the whole ifTable, so a port both describe keeps
    /// the first contributor's row and neighbours. The host carries which two, in that order, so
    /// the runner can say so in the scan record.
    #[test]
    fn two_full_if_table_contributors_are_recorded_in_the_order_they_answered() {
        let mut host_data = empty_host_data();

        host_data.contribute_interfaces(
            source(GNMI, InterfaceViewScope::FullIfTable),
            vec![port("eth1", 1), port("eth2", 2)],
            true,
            InterfaceDataComplete::default(),
        );
        host_data.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            vec![port("eth1", 1), port("eth3", 3)],
            true,
            InterfaceDataComplete::default(),
        );

        assert_eq!(host_data.interfaces.len(), 3);
        assert_eq!(host_data.equal_reach_integrations(), Some((GNMI, SNMP)));
    }

    /// A port only the narrower view has is added — and its presence is itself the proof that the
    /// ifTable was not the whole host, so the set stops being authority to delete.
    #[test]
    fn a_port_only_the_narrower_view_has_is_added_and_costs_the_prune() {
        let mut host_data = empty_host_data();

        host_data.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            vec![port("Gi0/1", 1)],
            true,
            InterfaceDataComplete::default(),
        );
        host_data.contribute_interfaces(
            source(UNIFI, InterfaceViewScope::PhysicalPortsOnly),
            vec![port("Gi0/1", 1), port("Gi0/9", 9)],
            false,
            InterfaceDataComplete {
                lldp: true,
                cdp: false,
                fdb: true,
                vlan_membership: false,
            },
        );

        assert_eq!(host_data.interfaces.len(), 2);
        assert!(!host_data.interfaces_complete);
        // The added row came from a contributor that never reads CDP, so nothing here may clear a
        // CDP column the SNMP walk populated.
        assert!(!host_data.interface_data_complete.cdp);
    }

    /// The case this replaced a hand-written guard for: two contributors of equal reach where one
    /// is thin. A device can answer SNMP with an almost-empty ifTable and gNMI with the real one,
    /// and site-wide credentials make the order arbitrary — so neither order may lose rows.
    #[test]
    fn a_thin_view_never_erases_a_rich_one_in_either_order() {
        let rich = vec![port("eth1", 1), port("eth2", 2), port("eth3", 3)];
        let thin = vec![port("eth1", 1)];

        let mut rich_first = empty_host_data();
        rich_first.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            rich.clone(),
            true,
            InterfaceDataComplete::default(),
        );
        rich_first.contribute_interfaces(
            source(UNIFI, InterfaceViewScope::FullIfTable),
            thin.clone(),
            true,
            InterfaceDataComplete::default(),
        );

        let mut thin_first = empty_host_data();
        thin_first.contribute_interfaces(
            source(UNIFI, InterfaceViewScope::FullIfTable),
            thin,
            true,
            InterfaceDataComplete::default(),
        );
        thin_first.contribute_interfaces(
            source(SNMP, InterfaceViewScope::FullIfTable),
            rich,
            true,
            InterfaceDataComplete::default(),
        );

        assert_eq!(rich_first.interfaces.len(), 3);
        assert_eq!(thin_first.interfaces.len(), 3);
    }

    /// GH #650. `container::execute` runs several times against one host — once per Docker and
    /// Podman socket/proxy credential type, and again for the network sweep after the
    /// daemon-host phase — and each run offers the same bridge networks. Offering them was a
    /// bare push, so one scan submitted the same CIDR five or six times.
    #[test]
    fn the_same_bridge_network_is_only_offered_once() {
        use crate::server::hosts::r#impl::base::{Host, HostBase};
        use crate::server::shared::storage::traits::Storable;
        use crate::server::subnets::r#impl::base::SubnetTypeAttributed;
        use crate::server::subnets::r#impl::base::{Subnet, SubnetBase};
        use crate::server::subnets::r#impl::types::SubnetType;

        let mut host_data = HostData::new(
            Host::new(HostBase::default()),
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
        );

        let base = SubnetBase {
            subnet_type: SubnetTypeAttributed::unattributed(SubnetType::DockerBridge),
            ..Default::default()
        };
        // Distinct rows, same CIDR and site — exactly what a second execute() produces, since
        // every run mints fresh UUIDs for the subnets it reports.
        host_data.add_subnet(Subnet::new(base.clone()));
        host_data.add_subnet(Subnet::new(base));

        assert_eq!(host_data.subnets.len(), 1);
    }

    /// A burst of back-to-back reservations must be handed distinct start slots
    /// spaced at least `interval` apart — this is the property that staggers the
    /// host-create requests instead of firing them all at once.
    #[tokio::test]
    async fn reserve_submit_slot_spaces_a_burst_by_interval() {
        let interval = Duration::from_millis(25);
        let gate = Mutex::new(Instant::now());

        // Reserve in a tight loop (the real clock barely moves), the worst case
        // that would otherwise produce one instantaneous burst of requests.
        let mut slots = Vec::new();
        for _ in 0..10 {
            slots.push(reserve_submit_slot(&gate, interval).await);
        }

        // Consecutive reserved slots are at least `interval` apart, and the
        // whole burst is spread across ~(N-1)*interval rather than fired at once.
        for pair in slots.windows(2) {
            assert!(
                pair[1] - pair[0] >= interval,
                "consecutive slots must be spaced >= interval apart",
            );
        }
        assert!(*slots.last().unwrap() - slots[0] >= interval * (slots.len() as u32 - 1));
    }

    /// A caller that arrives when the gate has already drained (no recent
    /// traffic) starts immediately — the stagger never accrues idle delay.
    #[tokio::test]
    async fn reserve_submit_slot_no_delay_when_gate_idle() {
        // Seed the gate in the past to simulate "last submission was a while ago".
        let gate = Mutex::new(Instant::now() - Duration::from_secs(1));

        let before = Instant::now();
        let slot = reserve_submit_slot(&gate, Duration::from_millis(25)).await;

        // The reserved slot is "now", not the stale past value — no artificial
        // wait is imposed on the first request after an idle period.
        assert!(slot >= before);
    }

    /// A burst of host posts, the way a sweep's early stubs arrive, never has more in flight than
    /// the permits allow, and every one goes out.
    #[tokio::test]
    async fn submit_bounded_caps_posts_in_flight() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let permits = Arc::new(tokio::sync::Semaphore::new(3));
        let gate = Arc::new(Mutex::new(Instant::now()));
        let cancel = CancellationToken::new();
        let (in_flight, most, posted) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        );
        let posts: Vec<_> = (0..50)
            .map(|_| {
                let (permits, gate, cancel) = (permits.clone(), gate.clone(), cancel.clone());
                let (in_flight, most, posted) = (in_flight.clone(), most.clone(), posted.clone());
                tokio::spawn(async move {
                    submit_bounded(&permits, &gate, &cancel, || async {
                        let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        // A server slower than the stagger, so posts pile up.
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        posted.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, Error>(())
                    })
                    .await
                })
            })
            .collect();
        for post in posts {
            post.await.unwrap().unwrap();
        }
        assert_eq!(most.load(Ordering::SeqCst), 3);
        assert_eq!(posted.load(Ordering::SeqCst), 50);
    }

    /// A post still waiting for a permit when its session is cancelled gives up without posting.
    #[tokio::test]
    async fn submit_bounded_gives_up_on_cancel_while_waiting() {
        let permits = tokio::sync::Semaphore::new(1);
        let held = permits.acquire().await.unwrap();
        let gate = Mutex::new(Instant::now());
        let cancel = CancellationToken::new();
        let waiting = submit_bounded(&permits, &gate, &cancel, || async {
            panic!("a cancelled post must not go out")
        });
        cancel.cancel();
        let result: Result<(), Error> = waiting.await;
        assert!(result.is_err());
        drop(held);
    }

    /// A nil subnet on a global address is dropped before submission, along with any interface's
    /// reference to it; held addresses and nil ULA addresses (the server infers those) go through.
    #[test]
    fn an_address_the_server_could_not_place_is_not_submitted() {
        use crate::server::interfaces::r#impl::base::InterfaceBase;
        use crate::server::ip_addresses::r#impl::base::IPAddressBase;

        let address = |ip: &str, subnet_id: Uuid| {
            IPAddress::new(IPAddressBase {
                subnet_id,
                ip_address: ip.parse().unwrap(),
                ..Default::default()
            })
        };
        let held = address("192.168.4.126", Uuid::new_v4());
        let global = address("2600:4808:58d0:3a00::5", Uuid::nil());
        let ula = address("fd0b:d38d:98f6:1::5", Uuid::nil());
        let mut interfaces = vec![
            Interface::new(InterfaceBase {
                ip_address_id: Some(global.id),
                ..Default::default()
            }),
            Interface::new(InterfaceBase {
                ip_address_id: Some(held.id),
                ..Default::default()
            }),
        ];
        let mut ip_addresses = vec![held.clone(), global, ula.clone()];

        retain_submittable_addresses(&mut ip_addresses, &mut interfaces);

        let kept: Vec<Uuid> = ip_addresses.iter().map(|a| a.id).collect();
        assert_eq!(kept, vec![held.id, ula.id]);
        assert_eq!(interfaces[0].base.ip_address_id, None);
        assert_eq!(interfaces[1].base.ip_address_id, Some(held.id));
    }
}

/// How many coded warnings one run's scan record holds.
///
/// One warning per occurrence is what makes them countable and gives each address its own
/// diagnostic, but it also turns an O(codes) payload into an O(codes x devices) one — an
/// LLDP-heavy network can produce thousands, all of which land in a single JSONB column. Well
/// above the ten the UI lists per code, so nothing an operator reads is affected.
const MAX_WARNINGS: usize = 500;

/// Cap the warning list, saying how much was left out.
///
/// The alternative is a payload that grows without bound or a list that simply stops, and a list
/// that stops reads as though that was all of them — the rule the whole warnings module is built
/// on. `WarningsTruncated` is emitted in place of the tail so the count survives.
fn truncate_warnings(warnings: &mut Vec<DiscoveryWarning>) {
    if warnings.len() <= MAX_WARNINGS {
        return;
    }
    let elided = warnings.len() - MAX_WARNINGS;
    warnings.truncate(MAX_WARNINGS);
    warnings.push(DiscoveryWarning::WarningsTruncated {
        elided: u32::try_from(elided).unwrap_or(u32::MAX),
    });
}

//! Coded discovery scan warnings.
//!
//! A warning used to be an English sentence built on the daemon and rendered verbatim into the
//! scan record, so nothing downstream could count, group, localize or alert on one. What travels
//! now is a code plus the parameters that fill it; the sentence lives in
//! [`TypeMetadataProvider::description`] and is composed in the UI, where `Intl.ListFormat` can do
//! the joining in the reader's own language.
//!
//! Two rules shape the enum below.
//!
//! - **One code per claim.** Each variant is one arm of what used to be a renderer's `match` — one
//!   statement about one type of failure. Collapsing "credential rejected", "TLS failed" and
//!   "unreachable" into one code would make the metric useless, because which of the three it was
//!   is the entire question an operator asks.
//! - **One warning per occurrence.** A warning names the single thing it is about and carries that
//!   thing's own details. Nothing is summed or flattened before the wire; the UI groups warnings
//!   sharing a code and joins their addresses for display. Aggregating first is what lost
//!   `collected` counts, per-address diagnostics, and the pairing between a credential and the
//!   address it failed at.

pub mod entity_ids;
mod issue;
pub mod metadata;
pub mod remedy;
pub mod summary;
pub mod values;

use std::net::IpAddr;

use semver::Version;
use serde::{Deserialize, Deserializer, Serialize};
use strum::{EnumIter, IntoStaticStr, VariantNames};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::server::credentials::r#impl::mapping::CredentialQueryPayloadDiscriminants;
use crate::server::credentials::r#impl::types::{CredentialIntegration, SnmpVersion};

pub use entity_ids::EntityIdSlots;
pub use remedy::WarningRemedy;
pub use summary::{RemedyCount, RunWarningSummary};
pub use values::{
    ClaimSource, DesktopVm, MalformedNeighbourConsequence, SnmpCheck, SnmpWalkCause,
    SnmpWalkFailure, SnmpWalkGroup,
};

/// A single non-fatal finding from one discovery run, about one device, neighbour, or the scan
/// itself.
///
/// Serialized with the code as the tag, so the generated TypeScript is a discriminated union the
/// UI can switch on exhaustively. The derived `Deserialize` reads that shape; the leniency that
/// keeps historical records and pre-coded daemons working lives in [`deserialize_warnings`],
/// which is applied at the one field that holds these.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(tag = "code")]
pub enum DiscoveryWarning {
    // ---- Interface walks -------------------------------------------------
    /// The interface *set* was cut short, so interfaces are genuinely missing.
    #[schema(title = "InterfaceSetCutShort")]
    InterfaceSetCutShort {
        /// The device whose walk fell short.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Interfaces read before the walk stopped.
        collected: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The set was complete and only the attribute columns fell short, so nothing is missing —
    /// some descriptions or speeds are just blank. Kept apart from the above because reporting
    /// this as possible data loss sends people hunting for interfaces that were never absent.
    #[schema(title = "InterfaceDetailsCutShort")]
    InterfaceDetailsCutShort {
        /// The device whose walk fell short.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Interfaces whose attribute columns were read in full.
        collected: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },

    // ---- SNMP walk shortfalls --------------------------------------------
    /// Stopped at our own entry cap. The device is fine and larger than we read.
    #[schema(title = "SnmpWalkEntryCap")]
    SnmpWalkEntryCap {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// Entries per table that collection stops at.
        limit: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The device does not implement this MIB. Not a fault, and no later scan will change it.
    #[schema(title = "SnmpWalkUnsupported")]
    SnmpWalkUnsupported {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The agent answered out of step with what was asked — stale or non-advancing responses.
    #[schema(title = "SnmpWalkDesynchronised")]
    SnmpWalkDesynchronised {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// A partial read whose rows are thrown away rather than recorded, so the device contributes
    /// nothing for this group however much it answered.
    #[schema(title = "SnmpWalkPartialDiscarded")]
    SnmpWalkPartialDiscarded {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// A partial read whose rows were recorded as far as they got.
    #[schema(title = "SnmpWalkPartialRecorded")]
    SnmpWalkPartialRecorded {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// Every request for the root of the bridge MIB timed out, which is how switches that do not
    /// implement it commonly answer.
    #[schema(title = "SnmpWalkBridgeMibAbsent")]
    SnmpWalkBridgeMibAbsent {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The read returned nothing, and its cause was not recorded: a daemon from before causes were
    /// carried, or a read that ended without a failed request.
    #[schema(title = "SnmpWalkNoAnswer")]
    SnmpWalkNoAnswer {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The read returned nothing, and `cause` is how its last request ended.
    #[schema(title = "SnmpWalkFailed")]
    SnmpWalkFailed {
        /// The device this group was read from.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        cause: SnmpWalkCause,
        /// The stored credential the device was read with.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },

    // ---- Contradicted claims ---------------------------------------------
    /// The device published a count, and the read ended before reaching it.
    #[schema(title = "ClaimedCountReadCutShort")]
    ClaimedCountReadCutShort {
        /// The device that published the count.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        source: ClaimSource,
        /// Rows the device said it had.
        expected: u32,
        /// Rows the read returned.
        observed: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The device published a count, the read finished, and it came up short anyway.
    #[schema(title = "ClaimedCountUnderRead")]
    ClaimedCountUnderRead {
        /// The device that published the count.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        source: ClaimSource,
        /// Rows the device said it had.
        expected: u32,
        /// Rows the read returned.
        observed: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The device declared the capability, and the read ended without returning any.
    #[schema(title = "ClaimedCapabilityReadCutShort")]
    ClaimedCapabilityReadCutShort {
        /// The device that declared the capability.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        source: ClaimSource,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The device declared the capability, the read finished, and it returned none.
    #[schema(title = "ClaimedCapabilityEmpty")]
    ClaimedCapabilityEmpty {
        /// The device that declared the capability.
        #[schema(value_type = String)]
        address: IpAddr,
        group: SnmpWalkGroup,
        source: ClaimSource,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },

    // ---- LLDP local port numbering ---------------------------------------
    /// Neighbours whose local port matched no interface, so they were discarded entirely.
    #[schema(title = "LldpLocalPortDropped")]
    LldpLocalPortDropped {
        /// The device that reported the neighbours.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Neighbours discarded for want of a matching interface.
        dropped: u32,
        /// Neighbours the device reported in all.
        total: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// The same loss, on a device whose own account of its port numbering was only half read.
    ///
    /// Separate from [`Self::LldpLocalPortDropped`] because that one names a cause — the switch
    /// numbering its LLDP ports apart from its interfaces — which is a property of the device and
    /// is not what happened here. Offering both readings in one sentence, as this used to, asks
    /// the operator to pick; one says nothing will ever change and the other says a complete scan
    /// may well place these neighbours (GH #668).
    #[schema(title = "LldpLocalPortDroppedReadCutShort")]
    LldpLocalPortDroppedReadCutShort {
        /// The device that reported the neighbours.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Neighbours discarded for want of a matching interface.
        dropped: u32,
        /// Neighbours the device reported in all.
        total: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// Neighbours whose local port could not be identified but did match an interface number, so
    /// they are drawn against a port that may be the wrong one.
    #[schema(title = "LldpLocalPortMisplaced")]
    LldpLocalPortMisplaced {
        /// The device that reported the neighbours.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Neighbours drawn against a port that may be the wrong one.
        misplaced: u32,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },

    // ---- Malformed neighbour records -------------------------------------
    /// The column carrying the identifier stopped early, so a rescan may recover these.
    MalformedNeighboursWalkCutShort(MalformedNeighbours),
    /// Rows that never appeared in the identifying column at all.
    MalformedNeighboursGhostRows(MalformedNeighbours),
    /// Neighbours listed and then never given an identifier.
    MalformedNeighboursIncompleteRecords(MalformedNeighbours),
    /// The identifying column held a value of a type it cannot hold.
    MalformedNeighboursUnexpectedType(MalformedNeighbours),
    /// The record's position in the neighbour table could not be read.
    MalformedNeighboursUnreadableIndex(MalformedNeighbours),

    // ---- Whole-device outcomes -------------------------------------------
    /// SNMP answered and every table came back empty.
    #[schema(title = "SnmpCollectedNothing")]
    SnmpCollectedNothing {
        /// The device that answered.
        #[schema(value_type = String)]
        address: IpAddr,
        /// The stored credential the device was read with. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on. `None` from a daemon that predates it.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
        /// Each table whose read failed, and how. These are not reported again on their own.
        /// Empty when every read ended normally; `None` from a daemon that predates the field,
        /// which recorded only that nothing came back.
        #[serde(default)]
        #[schema(required)]
        failures: Option<Vec<SnmpWalkFailure>>,
    },
    /// The device answered correctly and persisting its VLANs failed.
    #[schema(title = "VlanRecordingFailed")]
    VlanRecordingFailed {
        /// The device whose VLANs could not be recorded.
        #[schema(value_type = String)]
        address: IpAddr,
    },
    /// The device's VLAN tables name member ports that match none of its interfaces, so those
    /// members carry no VLAN membership. The ports that matched keep theirs.
    #[schema(title = "VlanPortsUnresolved")]
    VlanPortsUnresolved {
        /// The device that reported the VLANs.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Member names that matched no interface: link aggregation groups, and port names the
        /// device's port table does not list.
        unresolved: u32,
        /// The stored credential the device was read with.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The SNMP version the device answered on.
        #[serde(default)]
        #[schema(required)]
        snmp_version: Option<SnmpVersion>,
    },
    /// Two integrations that each read the device's full interface table both collected it, and
    /// their interface sets were merged.
    ///
    /// A supported configuration, not a fault. It is reported because the merge keeps one row
    /// per port: where both describe a port, the first to answer supplies the row and its
    /// neighbours, and the second's are dropped. Someone chasing a missing link needs to know
    /// that happened.
    #[schema(title = "EqualReachIntegrationsMerged")]
    EqualReachIntegrationsMerged {
        /// The device both integrations read.
        #[schema(value_type = String)]
        address: IpAddr,
        /// The integration that answered first. Its row stands on every port both describe.
        first: CredentialQueryPayloadDiscriminants,
        /// The integration that answered second.
        second: CredentialQueryPayloadDiscriminants,
    },

    // ---- Credential issues -----------------------------------------------
    /// The credential's address is not on any subnet this scan covers.
    #[schema(title = "CredentialTargetNotScanned")]
    CredentialTargetNotScanned {
        /// The address the credential is bound to.
        #[schema(value_type = String)]
        address: IpAddr,
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential bound to that address. See [`CredentialAttempt::credential_id`].
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
    },
    /// Nothing answered at the credential's address during the scan.
    #[schema(title = "CredentialTargetNotResponding")]
    CredentialTargetNotResponding {
        /// The address the credential is bound to.
        #[schema(value_type = String)]
        address: IpAddr,
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential bound to that address. See [`CredentialAttempt::credential_id`].
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
    },
    /// The credential's files or sockets were declared for one OS and this daemon runs another, so
    /// it was not used here.
    #[schema(title = "CredentialDaemonOsMismatch")]
    CredentialDaemonOsMismatch {
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential. See [`CredentialAttempt::credential_id`].
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// The OS the credential's paths were declared for.
        declared: crate::server::credentials::r#impl::types::OsFamily,
        /// The OS family this daemon runs.
        actual: crate::server::credentials::r#impl::types::OsFamily,
        /// The OS this daemon runs, to name it. Absent on runs recorded before it was sent.
        #[serde(default)]
        actual_os: Option<crate::server::daemons::r#impl::base::DaemonOs>,
    },
    /// The daemon is too old for part of how this credential is configured, so the server withheld
    /// that part (or, for a type the daemon cannot parse, all of it). `gap` names what. Raised by
    /// the server, never a daemon: the daemon that would report it is the one that lacks it.
    #[schema(title = "CredentialNeedsNewerDaemon")]
    CredentialNeedsNewerDaemon {
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential. See [`CredentialAttempt::credential_id`].
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
        /// What the daemon missed.
        gap: crate::server::credentials::r#impl::capability::CapabilityGap,
        /// The last daemon release without what `gap` needs; any newer daemon has it.
        #[schema(
            value_type = String,
            pattern = r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$",
            example = "0.18.0"
        )]
        last_unsupported_daemon_version: Version,
        /// The version of the daemon that ran the scan. `None` for a daemon that never reported one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(
            value_type = Option<String>,
            pattern = r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$",
            example = "0.18.0"
        )]
        daemon_version: Option<Version>,
    },
    /// A stored credential no scan will send to a daemon: it is assigned to no site and no host,
    /// and no discovery targets it. Raised by the server at the end of a run, never a daemon: the
    /// daemon never receives the credential, so it cannot report on it.
    #[schema(title = "CredentialWithoutTarget")]
    CredentialWithoutTarget {
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential. `None` once it is deleted.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
    },
    /// A credential that runs over an SSH login whose login is gone or no longer usable, so it
    /// was not sent. Raised by the server when it builds the scan's credentials, never a daemon.
    #[schema(title = "CredentialLoginUnavailable")]
    CredentialLoginUnavailable {
        integration: CredentialQueryPayloadDiscriminants,
        /// The stored credential. `None` once it is deleted.
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
    },
    /// The port the credential needs was not open, so it was never tried.
    #[schema(title = "CredentialGateClosed")]
    CredentialGateClosed {
        /// The address the credential is bound to.
        #[schema(value_type = String)]
        address: IpAddr,
        integration: CredentialQueryPayloadDiscriminants,
        /// The ports that had to be open for the probe to run.
        ports: Vec<u16>,
        /// The stored credential that needed those ports. See [`CredentialAttempt::credential_id`].
        #[serde(default)]
        #[schema(required)]
        credential_id: Option<Uuid>,
    },
    /// The credential was refused.
    CredentialRejected(CredentialAttempt),
    /// The credential is incomplete and could not be used.
    CredentialMalformed(CredentialAttempt),
    /// TLS could not be negotiated.
    CredentialTlsFailed(CredentialAttempt),
    /// Something answered that is not the expected service.
    CredentialNotThisService(CredentialAttempt),
    /// Authenticated, then failed while collecting.
    CredentialCollectionFailed(CredentialAttempt),
    /// Authenticated, then ran out of time while collecting.
    CredentialCollectionTimedOut(CredentialAttempt),
    /// Nothing was reachable at the address.
    CredentialUnreachable(CredentialAttempt),
    /// The attempt timed out before anything answered.
    CredentialTimedOut(CredentialAttempt),
    /// The scan found a service an integration reads, on a host no credential of that integration
    /// is assigned to. Raised by the server at the end of a run, never a daemon: coverage is a
    /// fact about stored assignments, which the daemon does not hold. One per host and
    /// integration; the UI groups them.
    #[schema(title = "IntegrationWithoutCredential")]
    IntegrationWithoutCredential {
        /// The host running the service. `None` once the host is deleted.
        #[serde(default)]
        #[schema(required)]
        host_id: Option<Uuid>,
        /// The integration that would read it.
        integration: CredentialIntegration,
    },

    // ---- Hypervisor guests -----------------------------------------------
    // Shipped as `ProxmoxGuest*` with no `integration`, so the old codes are aliases and a stored
    // record without one is Proxmox's.
    /// A running guest at addresses no subnet this scan covers, on a shared network or one the
    /// hypervisor's config doesn't list, so it was recorded without ports or services.
    #[schema(title = "GuestOutsideScan")]
    #[serde(alias = "ProxmoxGuestOutsideScan")]
    GuestOutsideScan {
        /// The guest's first address.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Its name in its hypervisor, else the hypervisor's id for it.
        guest: String,
        /// The hypervisor integration that reported it.
        #[serde(default = "proxmox_integration")]
        #[schema(required)]
        integration: CredentialQueryPayloadDiscriminants,
    },
    /// A running guest on a bridge with no uplink that only its hypervisor holds an address on (a
    /// NAT'd `vmbr1`, libvirt's `virbr0`), so only a daemon on that hypervisor reaches it.
    #[schema(title = "GuestBehindHypervisor")]
    #[serde(alias = "ProxmoxGuestBehindNode")]
    GuestBehindHypervisor {
        /// The guest's first address.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Its name in its hypervisor, else the hypervisor's id for it.
        guest: String,
        /// The hypervisor integration that reported it.
        #[serde(default = "proxmox_integration")]
        #[schema(required)]
        integration: CredentialQueryPayloadDiscriminants,
        /// The hypervisor host it runs on: a Proxmox VE node, a libvirt host.
        #[serde(alias = "node")]
        hypervisor: String,
        /// The bridge its NIC is on.
        bridge: String,
    },
    /// A running guest on a bridge with no uplink and no hypervisor address, so only a daemon on a
    /// guest attached to that bridge reaches it.
    #[schema(title = "GuestIsolated")]
    #[serde(alias = "ProxmoxGuestIsolated")]
    GuestIsolated {
        /// The guest's first address.
        #[schema(value_type = String)]
        address: IpAddr,
        /// Its name in its hypervisor, else the hypervisor's id for it.
        guest: String,
        /// The hypervisor integration that reported it.
        #[serde(default = "proxmox_integration")]
        #[schema(required)]
        integration: CredentialQueryPayloadDiscriminants,
        /// The bridge its NIC is on.
        bridge: String,
    },
    // ---- Scan-level ------------------------------------------------------
    /// Addresses on a routed subnet completed a TCP handshake and then answered nothing, so no
    /// host was recorded at any of them.
    ///
    /// The shape a middlebox in the path produces: a firewall session helper, a load balancer or a
    /// scrubbing appliance answering on behalf of addresses with nothing behind them. One warning
    /// per subnet rather than per address — the case that raises it raises it for every address in
    /// the range, and 254 copies of a sentence is not 254 findings.
    #[schema(title = "ConnectionsWithoutProtocolResponse")]
    ConnectionsWithoutProtocolResponse {
        /// The subnet the addresses are in.
        cidr: String,
        /// How many addresses in it answered a connect and nothing else.
        declined: u32,
        /// The ports that completed a handshake, most frequent first.
        ports: Vec<u16>,
    },
    /// The run hit its global time limit, with an estimate of the work left.
    #[schema(title = "ScanTimeLimitWithEstimate")]
    ScanTimeLimitWithEstimate {
        /// The limit the run hit, in hours.
        hours: u32,
        /// Hosts still queued when the run stopped.
        hosts_not_scanned: u32,
        /// Estimated minutes of work left at that point.
        minutes_remaining: u32,
    },
    /// The run hit its global time limit, with no usable estimate.
    #[schema(title = "ScanTimeLimit")]
    ScanTimeLimit {
        /// The limit the run hit, in hours.
        hours: u32,
        /// Hosts still queued when the run stopped.
        hosts_not_scanned: u32,
    },
    /// The PROFINET DCP sweep did not report back within its budget, so the run finished
    /// without the devices only it would have found.
    #[schema(title = "DcpSweepTimedOut")]
    DcpSweepTimedOut {
        /// The budget the sweep had, in seconds.
        seconds: u32,
    },
    /// The ICMP sweep did not report back within its budget, so hosts that answer only to ping
    /// were not scanned.
    #[schema(title = "IcmpSweepTimedOut")]
    IcmpSweepTimedOut {
        /// The budget the sweep had, in seconds.
        seconds: u32,
    },
    /// Reverse DNS lookups that got no answer in time, so those hosts have no DNS hostname.
    #[schema(title = "ReverseDnsTimedOut")]
    ReverseDnsTimedOut {
        /// How many lookups went unanswered.
        count: u32,
    },
    /// An interfaced subnet holds more addresses than the ARP Scan Cutoff allows, so the ARP sweep
    /// covered only the first part of it.
    #[schema(title = "ArpSweepTruncated")]
    ArpSweepTruncated {
        /// The subnet, so the UI can link it. `None` once that subnet has been deleted.
        #[serde(default)]
        #[schema(required)]
        subnet_id: Option<Uuid>,
        /// The subnet, in CIDR notation.
        cidr: String,
        /// Addresses the sweep covered.
        addresses_swept: u64,
        /// Addresses the subnet holds.
        subnet_addresses: u64,
        /// The ARP Scan Cutoff in force, as a prefix length.
        cutoff: u8,
    },
    /// The ping sweep's target list reached the ARP Scan Cutoff before it covered every subnet.
    #[schema(title = "IcmpSweepTruncated")]
    IcmpSweepTruncated {
        /// Addresses the sweep pinged.
        addresses_pinged: u64,
        /// The ARP Scan Cutoff in force, as a prefix length.
        cutoff: u8,
        /// The subnets the sweep cut short or never reached, in CIDR notation.
        cidrs_left_out: Vec<String>,
    },
    /// A subnet the daemon has no interface on took a long time to probe address by address,
    /// counting only the addresses that turned out to hold nothing.
    #[schema(title = "SubnetProbedWithoutInterface")]
    SubnetProbedWithoutInterface {
        /// The subnet, so the UI can link it. `None` once that subnet has been deleted.
        #[serde(default)]
        #[schema(required)]
        subnet_id: Option<Uuid>,
        /// The subnet, in CIDR notation.
        cidr: String,
        /// Addresses probed in it that held nothing.
        addresses: u64,
        /// The share of the run those probes took, in minutes.
        minutes: u32,
    },
    /// A subnet in the scan's targets holds more addresses than the daemon walks one by one, so
    /// the scan skipped it. An IPv6 /64 is the usual case.
    #[schema(title = "SubnetTooLargeToScan")]
    SubnetTooLargeToScan {
        /// The subnet, so the UI can link it. `None` once that subnet has been deleted.
        #[serde(default)]
        #[schema(required)]
        subnet_id: Option<Uuid>,
        /// The subnet, in CIDR notation.
        cidr: String,
        /// Addresses the subnet holds, saturated at `u64::MAX`.
        addresses: u64,
    },
    /// A container bridge network was scanned over the network, which the container runtime's
    /// own listing makes redundant.
    #[schema(title = "ContainerSubnetScanned")]
    ContainerSubnetScanned {
        /// The subnet, so the UI can link it. `None` once that subnet has been deleted.
        #[serde(default)]
        #[schema(required)]
        subnet_id: Option<Uuid>,
        /// The subnet, in CIDR notation.
        cidr: String,
    },
    /// The daemon's file-descriptor limit let it deep-scan fewer hosts at once than it otherwise
    /// would.
    #[schema(title = "DeepScanConcurrencyReduced")]
    DeepScanConcurrencyReduced {
        /// The daemon process's file-descriptor limit.
        fd_limit: u64,
        /// Hosts deep-scanned at once under that limit.
        concurrency: u32,
        /// Hosts it deep-scans at once when the limit is not the constraint.
        expected_concurrency: u32,
    },
    /// The port scan ran out of file descriptors mid-run, so some ports were never probed.
    #[schema(title = "PortScanDescriptorsExhausted")]
    PortScanDescriptorsExhausted {
        /// Times the scan shrank its batch after running out.
        reductions: u32,
        /// The smallest port batch it fell back to.
        lowest_batch_size: u32,
    },
    /// The daemon's interface filter names no interface on its host, so it had no subnet of its
    /// own to scan.
    #[schema(title = "InterfaceFilterMatchedNothing")]
    InterfaceFilterMatchedNothing {
        /// The filter values configured on the daemon.
        filters: Vec<String>,
        /// The interfaces the host has.
        interfaces: Vec<String>,
    },
    /// The daemon could not send ARP, so it found hosts by probing ports and recorded no MAC
    /// addresses.
    #[schema(title = "ArpSweepUnavailable")]
    ArpSweepUnavailable,
    /// The daemon could not send pings, so hosts that answer only to ping were not found.
    #[schema(title = "IcmpSweepUnavailable")]
    IcmpSweepUnavailable,
    /// The scan stopped responding and ignored the watchdog's stop, so the daemon restarted to
    /// recover.
    #[schema(title = "SessionStuckDaemonRestarted")]
    SessionStuckDaemonRestarted {
        /// The step the scan was on, such as `icmp_sweep` or `deep_scan`.
        phase: String,
        /// How long the scan went without responding before the restart, in seconds: from its last
        /// heartbeat, or from the stop when that came first.
        stuck_secs: u64,
    },

    // ---- Server-side LLDP/CDP resolution ---------------------------------
    /// The advertised identifier matches no host on this site.
    LldpNeighbourNotFound(UnmatchedNeighbour),
    /// The advertised identifier matches several hosts, so none can be picked.
    LldpNeighbourAmbiguous(UnmatchedNeighbour),
    /// The far end resolved, and its port id is of a subtype there is no lookup for.
    LldpPortNoStrategy(UnresolvedPort),
    /// The far end resolved, and none of its ports matches the advertised port id.
    LldpPortNotFound(UnresolvedPort),
    /// The far end resolved, and several of its ports match, so it identifies none.
    LldpPortAmbiguous(UnresolvedPort),
    /// A device a person set at the other end of a port is on a port the switch reports down.
    ConnectedDevicePortDown(ConnectedDeviceNotSeen),
    /// A device a person set at the other end of a port is in none of the port's forwarding
    /// table entries.
    ConnectedDeviceNotLearned(ConnectedDeviceNotSeen),
    /// Discovery found the same device a person set at the other end of a port, so their entry
    /// can be removed.
    ConnectedDeviceDiscovered(ConnectedDeviceNotSeen),
    /// A range was created from the addresses unplaceable far ends publish for themselves.
    ProvisionalSubnetInferred(ProvisionalSubnet),
    /// A host is known only from another device's report and awaits confirmation.
    UnconfirmedHostInferred(UnconfirmedHost),
    /// Link resolution ran out of its time budget, so this scan's links are incomplete.
    ///
    /// The pass runs in the background after the scan is recorded, and is bounded so one that
    /// never ends can't hold its site's queue. Stopping has to be *said* rather than logged:
    /// without this the degraded result is indistinguishable from a network that genuinely has
    /// no neighbours.
    #[schema(title = "NeighbourResolutionIncomplete")]
    NeighbourResolutionIncomplete {
        /// Seconds the pass was allowed before it was stopped.
        budget_seconds: u32,
        /// Interfaces carrying neighbour data it was working through, so the reader can tell
        /// "this network is large" from "something is wrong".
        neighbours: u32,
    },
    /// FDB link resolution ran out of its time budget, so this scan's FDB-derived links are
    /// incomplete.
    ///
    /// Distinct from `NeighbourResolutionIncomplete`: that pass runs first and this one is
    /// strictly sequenced after it, so a reader needs to know which pass stopped to judge how
    /// much of Physical Topology is affected.
    #[schema(title = "FdbResolutionIncomplete")]
    FdbResolutionIncomplete {
        /// Seconds the pass was allowed before it was stopped.
        budget_seconds: u32,
        /// Interfaces with an unresolved single-MAC FDB entry it was working through.
        interfaces: u32,
    },

    // ---- Daemon ----------------------------------------------------------
    /// The daemon submitted this scan in a wire format a current daemon no longer produces.
    ///
    /// Server-side finding, raised where the raw request body is read. The server translates the
    /// old format, so nothing was lost — this says the translation happened, which is the only
    /// evidence an operator ever gets that a daemon is behind. Which superseded format it was is
    /// deliberately not carried, and neither is the fact that the translation worked: the reader
    /// needs one thing from this, which is that the daemon is out of date.
    ///
    /// The daemon to upgrade is the session's own — the UI reads `daemon_id` off the payload this
    /// rides on rather than repeating it here, which is what lets the row deep-link to that
    /// daemon's upgrade modal.
    ///
    /// Ends with the compatibility window. When the enforced floor rises past the last release
    /// that sends an old format, the translations go and this goes with them.
    #[schema(title = "OutdatedDaemonFormat")]
    OutdatedDaemonFormat {
        /// The submitting daemon's version, so the reader knows which one to upgrade. `None` for
        /// a daemon too old to report one at all.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(
            value_type = Option<String>,
            pattern = r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$",
            example = "0.17.14"
        )]
        daemon_version: Option<Version>,
    },
    /// The daemon runs inside a desktop container VM, whose virtual network keeps ARP, mDNS and LLDP
    /// off the LAN. Raised by the daemon at the start of every network discovery run.
    ///
    /// The daemon is the session's own, so the UI names it from the payload like
    /// [`DiscoveryWarning::OutdatedDaemonFormat`].
    #[schema(title = "DaemonInDesktopVm")]
    DaemonInDesktopVm {
        /// The VM the daemon runs in.
        vm: DesktopVm,
    },

    // ---- Meta ------------------------------------------------------------
    /// The run produced more warnings than the scan record holds. Emitted rather than dropping
    /// the tail silently — a list that simply stops reads as though that was all of them.
    #[schema(title = "WarningsTruncated")]
    WarningsTruncated {
        /// Warnings dropped past the record's cap.
        elided: u32,
    },
    /// A warning this binary does not recognise: a bare string from a historical record or a
    /// pre-coded daemon, or a code from a newer one. Carries the original text so scan history
    /// keeps rendering; the code itself is what reaches the metric, never `detail`.
    #[schema(title = "Unknown")]
    Unknown {
        /// The original warning text, rendered as-is.
        detail: String,
    },
}

/// Neighbour records discarded for want of the identifier that matches the far end.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct MalformedNeighbours {
    /// The device that reported the records.
    #[schema(value_type = String)]
    pub address: IpAddr,
    pub group: SnmpWalkGroup,
    /// Records thrown away for want of a usable identifier.
    pub discarded: u32,
    /// Records that survived, which is what decides whether this cost the device some of its
    /// topology or all of it.
    pub kept: u32,
    pub consequence: MalformedNeighbourConsequence,
    /// The stored credential the device was read with. `None` from a daemon that predates it.
    #[serde(default)]
    #[schema(required)]
    pub credential_id: Option<Uuid>,
    /// The SNMP version the device answered on. `None` from a daemon that predates it.
    #[serde(default)]
    #[schema(required)]
    pub snmp_version: Option<SnmpVersion>,
}

/// One credential's attempt against one address, and what the client library said about it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct CredentialAttempt {
    /// The address the credential was tried against.
    #[schema(value_type = String)]
    pub address: IpAddr,
    pub integration: CredentialQueryPayloadDiscriminants,
    /// The stored credential this attempt used, so the report can open it rather than sending the
    /// reader to the list to find it. `integration` narrows to a type; on a network with two SNMP
    /// communities the address does not narrow to a record, which is what this is for.
    ///
    /// `None` on a warning written before the id was carried, on one from a daemon that predates
    /// it, and on the `public` fallback older daemons injected themselves, which has no stored
    /// row.
    #[serde(default)]
    #[schema(required)]
    pub credential_id: Option<Uuid>,
    /// The library's own diagnostic — free text, so it can only ever be displayed. It is the one
    /// thing the code cannot supersede: the code says which failure mode, this says what actually
    /// came back ("connection refused (os error 111)"), and it is now attributable to this one
    /// address rather than being the first message of a whole batch.
    #[schema(required)]
    pub detail: Option<String>,
}

/// A neighbour advertised by a local interface whose far end could not be placed on a host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct UnmatchedNeighbour {
    /// The local device that saw the neighbour, not the far end — the far end is what could not
    /// be identified. `None` once that host has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub host_id: Option<Uuid>,
    /// The local interface that advertised the neighbour.
    pub if_descr: String,
    /// The chassis ID (LLDP) or device id (CDP) that did not identify one host.
    pub identifier: String,
    /// The far end's advertised `sysName`, where it sent one.
    #[schema(required)]
    pub sys_name: Option<String>,
    /// The address the far end published for itself — `lldpRemManAddr`, a `NetworkAddress` port
    /// id, or `cdpCacheAddress` — where it sent a usable one.
    ///
    /// Carried because it is the difference between two reports that otherwise read identically:
    /// "the far end told us where it lives and this site holds no such address" is a device
    /// nobody has scanned, while "it told us nothing" is a device that cannot be placed no matter
    /// how much of the network is scanned. Without it, deciding which of the two a fleet is
    /// looking at costs another round trip to the operator (GH #668).
    #[schema(required)]
    pub address: Option<String>,
    /// The hosts on this site the identifier matched, for an ambiguous one: the records a person
    /// merges when they are one device. Empty for a neighbour that matched nothing, and on warnings
    /// stored before it was carried. Comes from the server's site-scoped lookups, never from a
    /// daemon's report.
    #[serde(default)]
    #[schema(required)]
    pub candidate_host_ids: Vec<Uuid>,
}

/// A range inferred from where unplaceable far ends say they live.
///
/// Carries the evidence rather than just the verdict, because "we invented a subnet" is not a
/// sentence an operator can act on: which of their devices saw it, on which ports, and what those
/// far ends call themselves is what lets them recognise a segment as real, correct the range, or
/// see that it is a device with a factory-default address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct ProvisionalSubnet {
    /// The range, in CIDR notation.
    pub cidr: String,
    /// The subnet row created for it, so the UI can link straight to it. `None` once that subnet
    /// has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub subnet_id: Option<Uuid>,
    /// The addresses that motivated it, in the order observed.
    pub addresses: Vec<String>,
    /// The far ends' own `sysName`s, where they sent any — the labels an operator recognises.
    pub sys_names: Vec<String>,
    /// The local devices that saw them.
    pub seen_by_host_ids: Vec<Uuid>,
    /// Whether a shared VLAN widened the range past the conventional prefix, rather than it being
    /// the `/24` (or `/64`) a lone address is assumed to sit in. The difference is how much the
    /// range rests on evidence versus on convention.
    pub widened_by_vlan: bool,
}

/// A host known only because another device reported it: an LLDP/CDP neighbour advertised it, or a
/// switch learned its MAC. Reported on every scan until a person confirms, merges or dismisses it,
/// or a scan reaches the device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct UnconfirmedHost {
    /// The host, so the UI can open it. `None` once it has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub host_id: Option<Uuid>,
    /// What reported it.
    pub via: crate::server::shared::types::entities::InferredVia,
    /// The identifier it is known by: a chassis id for a neighbour, a MAC for a learned device.
    pub identifier: String,
    /// The `sysName` a neighbour advertised for it, where it sent one.
    #[serde(default)]
    #[schema(required)]
    pub sys_name: Option<String>,
}

/// A device a person set at the other end of a port's link that the port's last scan did not see.
/// The link stays as set: the warning asks the person to update or remove it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct ConnectedDeviceNotSeen {
    /// The device whose port it is. `None` once that host has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub host_id: Option<Uuid>,
    /// The port, by its display name.
    pub if_descr: String,
    /// The port. `None` in a warning recorded before ports were named by id, or once the port
    /// has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub interface_id: Option<Uuid>,
    /// The device the person set. `None` once that host has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub remote_host_id: Option<Uuid>,
}

/// A neighbour whose far-end host resolved but whose far-end *port* did not.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct UnresolvedPort {
    /// The local device that saw the neighbour, and the port it saw it on. `None` once that host
    /// has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub host_id: Option<Uuid>,
    /// The local interface that advertised the neighbour.
    pub if_descr: String,
    /// The far-end device, already resolved — this is what makes it distinct from
    /// [`UnmatchedNeighbour`]. `None` once that host has been deleted.
    #[serde(default)]
    #[schema(required)]
    pub remote_host_id: Option<Uuid>,
    /// The advertised port id in `Debug` form, which carries subtype and value together
    /// (`MacAddress("00:ad:24:af:4e:00")`, `InterfaceName("2")`). Both halves are needed: the
    /// subtype says which tier ran and the value says what it looked for.
    #[schema(required)]
    pub port_id: Option<String>,
    /// `lldpRemPortDesc`, the last-resort tier. Present because "the id failed and the description
    /// was empty" and "both were tried and neither matched" call for different fixes.
    #[schema(required)]
    pub port_desc: Option<String>,
}

/// The stable identity of a warning: what crosses the wire as the tag, what labels the metric,
/// and what the UI resolves its sentence from.
///
/// Hand-declared rather than generated by `EnumDiscriminants` because it has to carry its own
/// derives to satisfy `Operation`, and a generated enum cannot.
/// [`DiscoveryWarning::code`] is an exhaustive match, so the two cannot drift.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    EnumIter,
    VariantNames,
    IntoStaticStr,
    strum::Display,
    strum::AsRefStr,
    strum::EnumDiscriminants,
)]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize
))]
pub enum DiscoveryWarningCode {
    InterfaceSetCutShort,
    InterfaceDetailsCutShort,
    SnmpWalkEntryCap,
    SnmpWalkUnsupported,
    SnmpWalkDesynchronised,
    SnmpWalkPartialDiscarded,
    SnmpWalkPartialRecorded,
    SnmpWalkBridgeMibAbsent,
    SnmpWalkNoAnswer,
    SnmpWalkFailed,
    ClaimedCountReadCutShort,
    ClaimedCountUnderRead,
    ClaimedCapabilityReadCutShort,
    ClaimedCapabilityEmpty,
    LldpLocalPortDropped,
    LldpLocalPortDroppedReadCutShort,
    LldpLocalPortMisplaced,
    MalformedNeighboursWalkCutShort,
    MalformedNeighboursGhostRows,
    MalformedNeighboursIncompleteRecords,
    MalformedNeighboursUnexpectedType,
    MalformedNeighboursUnreadableIndex,
    SnmpCollectedNothing,
    VlanRecordingFailed,
    VlanPortsUnresolved,
    EqualReachIntegrationsMerged,
    CredentialTargetNotScanned,
    CredentialTargetNotResponding,
    CredentialDaemonOsMismatch,
    CredentialNeedsNewerDaemon,
    CredentialWithoutTarget,
    CredentialLoginUnavailable,
    CredentialGateClosed,
    CredentialRejected,
    CredentialMalformed,
    CredentialTlsFailed,
    CredentialNotThisService,
    CredentialCollectionFailed,
    CredentialCollectionTimedOut,
    CredentialUnreachable,
    CredentialTimedOut,
    IntegrationWithoutCredential,
    #[serde(alias = "ProxmoxGuestOutsideScan")]
    GuestOutsideScan,
    #[serde(alias = "ProxmoxGuestBehindNode")]
    GuestBehindHypervisor,
    #[serde(alias = "ProxmoxGuestIsolated")]
    GuestIsolated,
    ConnectionsWithoutProtocolResponse,
    ScanTimeLimitWithEstimate,
    ScanTimeLimit,
    DcpSweepTimedOut,
    IcmpSweepTimedOut,
    ReverseDnsTimedOut,
    ArpSweepTruncated,
    IcmpSweepTruncated,
    SubnetProbedWithoutInterface,
    SubnetTooLargeToScan,
    ContainerSubnetScanned,
    DeepScanConcurrencyReduced,
    PortScanDescriptorsExhausted,
    InterfaceFilterMatchedNothing,
    ArpSweepUnavailable,
    IcmpSweepUnavailable,
    SessionStuckDaemonRestarted,
    LldpNeighbourNotFound,
    LldpNeighbourAmbiguous,
    LldpPortNoStrategy,
    LldpPortNotFound,
    LldpPortAmbiguous,
    ConnectedDevicePortDown,
    ConnectedDeviceNotLearned,
    ConnectedDeviceDiscovered,
    ProvisionalSubnetInferred,
    UnconfirmedHostInferred,
    NeighbourResolutionIncomplete,
    FdbResolutionIncomplete,
    OutdatedDaemonFormat,
    DaemonInDesktopVm,
    WarningsTruncated,
    /// Absorbs a code from a newer binary. Fieldless, so `#[serde(other)]` applies — the text of
    /// an unrecognised warning rides on [`DiscoveryWarning::Unknown`] instead, where no metric
    /// label or analytics property can reach it.
    #[serde(other)]
    Unknown,
}

impl DiscoveryWarning {
    /// This warning's stable code. Exhaustive, so a new variant cannot ship without one.
    pub fn code(&self) -> DiscoveryWarningCode {
        match self {
            Self::InterfaceSetCutShort { .. } => DiscoveryWarningCode::InterfaceSetCutShort,
            Self::InterfaceDetailsCutShort { .. } => DiscoveryWarningCode::InterfaceDetailsCutShort,
            Self::SnmpWalkEntryCap { .. } => DiscoveryWarningCode::SnmpWalkEntryCap,
            Self::SnmpWalkUnsupported { .. } => DiscoveryWarningCode::SnmpWalkUnsupported,
            Self::SnmpWalkDesynchronised { .. } => DiscoveryWarningCode::SnmpWalkDesynchronised,
            Self::SnmpWalkPartialDiscarded { .. } => DiscoveryWarningCode::SnmpWalkPartialDiscarded,
            Self::SnmpWalkPartialRecorded { .. } => DiscoveryWarningCode::SnmpWalkPartialRecorded,
            Self::SnmpWalkBridgeMibAbsent { .. } => DiscoveryWarningCode::SnmpWalkBridgeMibAbsent,
            Self::SnmpWalkNoAnswer { .. } => DiscoveryWarningCode::SnmpWalkNoAnswer,
            Self::SnmpWalkFailed { .. } => DiscoveryWarningCode::SnmpWalkFailed,
            Self::ClaimedCountReadCutShort { .. } => DiscoveryWarningCode::ClaimedCountReadCutShort,
            Self::ClaimedCountUnderRead { .. } => DiscoveryWarningCode::ClaimedCountUnderRead,
            Self::ClaimedCapabilityReadCutShort { .. } => {
                DiscoveryWarningCode::ClaimedCapabilityReadCutShort
            }
            Self::ClaimedCapabilityEmpty { .. } => DiscoveryWarningCode::ClaimedCapabilityEmpty,
            Self::LldpLocalPortDropped { .. } => DiscoveryWarningCode::LldpLocalPortDropped,
            Self::LldpLocalPortDroppedReadCutShort { .. } => {
                DiscoveryWarningCode::LldpLocalPortDroppedReadCutShort
            }
            Self::LldpLocalPortMisplaced { .. } => DiscoveryWarningCode::LldpLocalPortMisplaced,
            Self::MalformedNeighboursWalkCutShort(_) => {
                DiscoveryWarningCode::MalformedNeighboursWalkCutShort
            }
            Self::MalformedNeighboursGhostRows(_) => {
                DiscoveryWarningCode::MalformedNeighboursGhostRows
            }
            Self::MalformedNeighboursIncompleteRecords(_) => {
                DiscoveryWarningCode::MalformedNeighboursIncompleteRecords
            }
            Self::MalformedNeighboursUnexpectedType(_) => {
                DiscoveryWarningCode::MalformedNeighboursUnexpectedType
            }
            Self::MalformedNeighboursUnreadableIndex(_) => {
                DiscoveryWarningCode::MalformedNeighboursUnreadableIndex
            }
            Self::SnmpCollectedNothing { .. } => DiscoveryWarningCode::SnmpCollectedNothing,
            Self::VlanRecordingFailed { .. } => DiscoveryWarningCode::VlanRecordingFailed,
            Self::VlanPortsUnresolved { .. } => DiscoveryWarningCode::VlanPortsUnresolved,
            Self::EqualReachIntegrationsMerged { .. } => {
                DiscoveryWarningCode::EqualReachIntegrationsMerged
            }
            Self::CredentialTargetNotScanned { .. } => {
                DiscoveryWarningCode::CredentialTargetNotScanned
            }
            Self::CredentialTargetNotResponding { .. } => {
                DiscoveryWarningCode::CredentialTargetNotResponding
            }
            Self::CredentialDaemonOsMismatch { .. } => {
                DiscoveryWarningCode::CredentialDaemonOsMismatch
            }
            Self::CredentialNeedsNewerDaemon { .. } => {
                DiscoveryWarningCode::CredentialNeedsNewerDaemon
            }
            Self::CredentialWithoutTarget { .. } => DiscoveryWarningCode::CredentialWithoutTarget,
            Self::CredentialLoginUnavailable { .. } => {
                DiscoveryWarningCode::CredentialLoginUnavailable
            }
            Self::CredentialGateClosed { .. } => DiscoveryWarningCode::CredentialGateClosed,
            Self::CredentialRejected(_) => DiscoveryWarningCode::CredentialRejected,
            Self::CredentialMalformed(_) => DiscoveryWarningCode::CredentialMalformed,
            Self::CredentialTlsFailed(_) => DiscoveryWarningCode::CredentialTlsFailed,
            Self::CredentialNotThisService(_) => DiscoveryWarningCode::CredentialNotThisService,
            Self::CredentialCollectionFailed(_) => DiscoveryWarningCode::CredentialCollectionFailed,
            Self::CredentialCollectionTimedOut(_) => {
                DiscoveryWarningCode::CredentialCollectionTimedOut
            }
            Self::CredentialUnreachable(_) => DiscoveryWarningCode::CredentialUnreachable,
            Self::CredentialTimedOut(_) => DiscoveryWarningCode::CredentialTimedOut,
            Self::IntegrationWithoutCredential { .. } => {
                DiscoveryWarningCode::IntegrationWithoutCredential
            }
            Self::GuestOutsideScan { .. } => DiscoveryWarningCode::GuestOutsideScan,
            Self::GuestBehindHypervisor { .. } => DiscoveryWarningCode::GuestBehindHypervisor,
            Self::GuestIsolated { .. } => DiscoveryWarningCode::GuestIsolated,
            Self::ConnectionsWithoutProtocolResponse { .. } => {
                DiscoveryWarningCode::ConnectionsWithoutProtocolResponse
            }
            Self::ScanTimeLimitWithEstimate { .. } => {
                DiscoveryWarningCode::ScanTimeLimitWithEstimate
            }
            Self::ScanTimeLimit { .. } => DiscoveryWarningCode::ScanTimeLimit,
            Self::DcpSweepTimedOut { .. } => DiscoveryWarningCode::DcpSweepTimedOut,
            Self::IcmpSweepTimedOut { .. } => DiscoveryWarningCode::IcmpSweepTimedOut,
            Self::ReverseDnsTimedOut { .. } => DiscoveryWarningCode::ReverseDnsTimedOut,
            Self::ArpSweepTruncated { .. } => DiscoveryWarningCode::ArpSweepTruncated,
            Self::IcmpSweepTruncated { .. } => DiscoveryWarningCode::IcmpSweepTruncated,
            Self::SubnetProbedWithoutInterface { .. } => {
                DiscoveryWarningCode::SubnetProbedWithoutInterface
            }
            Self::SubnetTooLargeToScan { .. } => DiscoveryWarningCode::SubnetTooLargeToScan,
            Self::ContainerSubnetScanned { .. } => DiscoveryWarningCode::ContainerSubnetScanned,
            Self::DeepScanConcurrencyReduced { .. } => {
                DiscoveryWarningCode::DeepScanConcurrencyReduced
            }
            Self::PortScanDescriptorsExhausted { .. } => {
                DiscoveryWarningCode::PortScanDescriptorsExhausted
            }
            Self::InterfaceFilterMatchedNothing { .. } => {
                DiscoveryWarningCode::InterfaceFilterMatchedNothing
            }
            Self::ArpSweepUnavailable => DiscoveryWarningCode::ArpSweepUnavailable,
            Self::IcmpSweepUnavailable => DiscoveryWarningCode::IcmpSweepUnavailable,
            Self::SessionStuckDaemonRestarted { .. } => {
                DiscoveryWarningCode::SessionStuckDaemonRestarted
            }
            Self::LldpNeighbourNotFound(_) => DiscoveryWarningCode::LldpNeighbourNotFound,
            Self::LldpNeighbourAmbiguous(_) => DiscoveryWarningCode::LldpNeighbourAmbiguous,
            Self::LldpPortNoStrategy(_) => DiscoveryWarningCode::LldpPortNoStrategy,
            Self::LldpPortNotFound(_) => DiscoveryWarningCode::LldpPortNotFound,
            Self::LldpPortAmbiguous(_) => DiscoveryWarningCode::LldpPortAmbiguous,
            Self::ConnectedDevicePortDown(_) => DiscoveryWarningCode::ConnectedDevicePortDown,
            Self::ConnectedDeviceNotLearned(_) => DiscoveryWarningCode::ConnectedDeviceNotLearned,
            Self::ConnectedDeviceDiscovered(_) => DiscoveryWarningCode::ConnectedDeviceDiscovered,
            Self::ProvisionalSubnetInferred(_) => DiscoveryWarningCode::ProvisionalSubnetInferred,
            Self::UnconfirmedHostInferred(_) => DiscoveryWarningCode::UnconfirmedHostInferred,
            Self::NeighbourResolutionIncomplete { .. } => {
                DiscoveryWarningCode::NeighbourResolutionIncomplete
            }
            Self::FdbResolutionIncomplete { .. } => DiscoveryWarningCode::FdbResolutionIncomplete,
            Self::OutdatedDaemonFormat { .. } => DiscoveryWarningCode::OutdatedDaemonFormat,
            Self::DaemonInDesktopVm { .. } => DiscoveryWarningCode::DaemonInDesktopVm,
            Self::WarningsTruncated { .. } => DiscoveryWarningCode::WarningsTruncated,
            Self::Unknown { .. } => DiscoveryWarningCode::Unknown,
        }
    }

    /// The daemon's log line for this warning, written where the warning is raised.
    ///
    /// The one place a warning's condition is logged on the daemon: the line carries the code and
    /// the warning's own fields, so the log and the scan record cannot say different things, and
    /// no raise site writes a sentence of its own beside the push.
    pub fn log(&self) {
        tracing::warn!(
            code = %self.code(),
            warning = %serde_json::to_string(self).unwrap_or_default(),
            "Scan warning raised"
        );
    }

    /// The integration this warning came from, for the metric's second label.
    ///
    /// `None` is the honest answer for the scan-level and server-side findings — they belong to
    /// the pipeline and to link resolution, not to any one integration — and becomes the `none`
    /// label rather than being dropped.
    pub fn integration(&self) -> Option<CredentialQueryPayloadDiscriminants> {
        match self {
            // Every SNMP-family record is produced by the SNMP integration and nothing else.
            Self::InterfaceSetCutShort { .. }
            | Self::InterfaceDetailsCutShort { .. }
            | Self::SnmpWalkEntryCap { .. }
            | Self::SnmpWalkUnsupported { .. }
            | Self::SnmpWalkDesynchronised { .. }
            | Self::SnmpWalkPartialDiscarded { .. }
            | Self::SnmpWalkPartialRecorded { .. }
            | Self::SnmpWalkBridgeMibAbsent { .. }
            | Self::SnmpWalkNoAnswer { .. }
            | Self::SnmpWalkFailed { .. }
            | Self::ClaimedCountReadCutShort { .. }
            | Self::ClaimedCountUnderRead { .. }
            | Self::ClaimedCapabilityReadCutShort { .. }
            | Self::ClaimedCapabilityEmpty { .. }
            | Self::LldpLocalPortDropped { .. }
            | Self::LldpLocalPortDroppedReadCutShort { .. }
            | Self::LldpLocalPortMisplaced { .. }
            | Self::MalformedNeighboursWalkCutShort(_)
            | Self::MalformedNeighboursGhostRows(_)
            | Self::MalformedNeighboursIncompleteRecords(_)
            | Self::MalformedNeighboursUnexpectedType(_)
            | Self::MalformedNeighboursUnreadableIndex(_)
            | Self::SnmpCollectedNothing { .. }
            | Self::VlanRecordingFailed { .. }
            | Self::VlanPortsUnresolved { .. } => Some(CredentialQueryPayloadDiscriminants::Snmp),

            Self::CredentialTargetNotScanned { integration, .. }
            | Self::CredentialTargetNotResponding { integration, .. }
            | Self::CredentialGateClosed { integration, .. }
            | Self::CredentialDaemonOsMismatch { integration, .. }
            | Self::CredentialNeedsNewerDaemon { integration, .. } => Some(*integration),

            Self::CredentialRejected(a)
            | Self::CredentialMalformed(a)
            | Self::CredentialTlsFailed(a)
            | Self::CredentialNotThisService(a)
            | Self::CredentialCollectionFailed(a)
            | Self::CredentialCollectionTimedOut(a)
            | Self::CredentialUnreachable(a)
            | Self::CredentialTimedOut(a) => Some(a.integration),

            Self::GuestOutsideScan { integration, .. }
            | Self::GuestBehindHypervisor { integration, .. }
            | Self::GuestIsolated { integration, .. } => Some(*integration),

            // Two integrations, and neither one produced it: the merge in the daemon pipeline did.
            // Naming either would count it against an integration that did nothing wrong.
            Self::EqualReachIntegrationsMerged { .. }
            // No integration ran: this reports the absence of a credential, and the metric label
            // is a wire payload type, which an integration with two transports has no single one of.
            | Self::IntegrationWithoutCredential { .. }
            // No integration ran either: the daemon never received the credential.
            | Self::CredentialLoginUnavailable { .. }
            | Self::CredentialWithoutTarget { .. }
            | Self::ConnectionsWithoutProtocolResponse { .. }
            | Self::ScanTimeLimitWithEstimate { .. }
            | Self::ScanTimeLimit { .. }
            | Self::DcpSweepTimedOut { .. }
            | Self::IcmpSweepTimedOut { .. }
            | Self::ReverseDnsTimedOut { .. }
            | Self::ArpSweepTruncated { .. }
            | Self::IcmpSweepTruncated { .. }
            | Self::SubnetProbedWithoutInterface { .. }
            | Self::SubnetTooLargeToScan { .. }
            | Self::ContainerSubnetScanned { .. }
            | Self::DeepScanConcurrencyReduced { .. }
            | Self::PortScanDescriptorsExhausted { .. }
            | Self::InterfaceFilterMatchedNothing { .. }
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable
            | Self::SessionStuckDaemonRestarted { .. }
            | Self::LldpNeighbourNotFound(_)
            | Self::LldpNeighbourAmbiguous(_)
            | Self::LldpPortNoStrategy(_)
            | Self::LldpPortNotFound(_)
            | Self::LldpPortAmbiguous(_)
            | Self::ConnectedDevicePortDown(_)
            | Self::ConnectedDeviceNotLearned(_)
            | Self::ConnectedDeviceDiscovered(_)
            | Self::ProvisionalSubnetInferred(_)
            | Self::UnconfirmedHostInferred(_)
            | Self::NeighbourResolutionIncomplete { .. }
            | Self::FdbResolutionIncomplete { .. }
            | Self::OutdatedDaemonFormat { .. }
            | Self::DaemonInDesktopVm { .. }
            | Self::WarningsTruncated { .. }
            | Self::Unknown { .. } => None,
        }
    }

    /// The stored credential this warning is about. `None` for every warning that is not about
    /// one, and for a credential warning from a daemon that predates the id.
    pub fn credential_id(&self) -> Option<Uuid> {
        match self {
            Self::CredentialTargetNotScanned { credential_id, .. }
            | Self::CredentialTargetNotResponding { credential_id, .. }
            | Self::CredentialGateClosed { credential_id, .. }
            | Self::CredentialDaemonOsMismatch { credential_id, .. }
            | Self::CredentialNeedsNewerDaemon { credential_id, .. }
            | Self::CredentialLoginUnavailable { credential_id, .. }
            | Self::CredentialWithoutTarget { credential_id, .. } => *credential_id,

            Self::CredentialRejected(a)
            | Self::CredentialMalformed(a)
            | Self::CredentialTlsFailed(a)
            | Self::CredentialNotThisService(a)
            | Self::CredentialCollectionFailed(a)
            | Self::CredentialCollectionTimedOut(a)
            | Self::CredentialUnreachable(a)
            | Self::CredentialTimedOut(a) => a.credential_id,

            Self::SnmpWalkBridgeMibAbsent { credential_id, .. }
            | Self::SnmpWalkFailed { credential_id, .. }
            | Self::SnmpCollectedNothing { credential_id, .. }
            | Self::InterfaceSetCutShort { credential_id, .. }
            | Self::InterfaceDetailsCutShort { credential_id, .. }
            | Self::SnmpWalkEntryCap { credential_id, .. }
            | Self::SnmpWalkUnsupported { credential_id, .. }
            | Self::SnmpWalkDesynchronised { credential_id, .. }
            | Self::SnmpWalkPartialDiscarded { credential_id, .. }
            | Self::SnmpWalkPartialRecorded { credential_id, .. }
            | Self::SnmpWalkNoAnswer { credential_id, .. }
            | Self::ClaimedCountReadCutShort { credential_id, .. }
            | Self::ClaimedCountUnderRead { credential_id, .. }
            | Self::ClaimedCapabilityReadCutShort { credential_id, .. }
            | Self::ClaimedCapabilityEmpty { credential_id, .. }
            | Self::LldpLocalPortDropped { credential_id, .. }
            | Self::LldpLocalPortDroppedReadCutShort { credential_id, .. }
            | Self::LldpLocalPortMisplaced { credential_id, .. }
            | Self::VlanPortsUnresolved { credential_id, .. } => *credential_id,

            Self::MalformedNeighboursWalkCutShort(m)
            | Self::MalformedNeighboursGhostRows(m)
            | Self::MalformedNeighboursIncompleteRecords(m)
            | Self::MalformedNeighboursUnexpectedType(m)
            | Self::MalformedNeighboursUnreadableIndex(m) => m.credential_id,

            Self::VlanRecordingFailed { .. }
            | Self::EqualReachIntegrationsMerged { .. }
            | Self::IntegrationWithoutCredential { .. }
            | Self::GuestOutsideScan { .. }
            | Self::GuestBehindHypervisor { .. }
            | Self::GuestIsolated { .. }
            | Self::ConnectionsWithoutProtocolResponse { .. }
            | Self::ScanTimeLimitWithEstimate { .. }
            | Self::ScanTimeLimit { .. }
            | Self::DcpSweepTimedOut { .. }
            | Self::IcmpSweepTimedOut { .. }
            | Self::ReverseDnsTimedOut { .. }
            | Self::ArpSweepTruncated { .. }
            | Self::IcmpSweepTruncated { .. }
            | Self::SubnetProbedWithoutInterface { .. }
            | Self::SubnetTooLargeToScan { .. }
            | Self::ContainerSubnetScanned { .. }
            | Self::DeepScanConcurrencyReduced { .. }
            | Self::PortScanDescriptorsExhausted { .. }
            | Self::InterfaceFilterMatchedNothing { .. }
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable
            | Self::SessionStuckDaemonRestarted { .. }
            | Self::LldpNeighbourNotFound(_)
            | Self::LldpNeighbourAmbiguous(_)
            | Self::LldpPortNoStrategy(_)
            | Self::LldpPortNotFound(_)
            | Self::LldpPortAmbiguous(_)
            | Self::ConnectedDevicePortDown(_)
            | Self::ConnectedDeviceNotLearned(_)
            | Self::ConnectedDeviceDiscovered(_)
            | Self::ProvisionalSubnetInferred(_)
            | Self::UnconfirmedHostInferred(_)
            | Self::NeighbourResolutionIncomplete { .. }
            | Self::FdbResolutionIncomplete { .. }
            | Self::OutdatedDaemonFormat { .. }
            | Self::DaemonInDesktopVm { .. }
            | Self::WarningsTruncated { .. }
            | Self::Unknown { .. } => None,
        }
    }
}

/// Read the `warnings` array, tolerating everything four deploy directions can put in it.
///
/// Three shapes arrive here and all three have to keep the scan record readable:
///
/// - a **bare JSON string**, from a historical row written before warnings were coded or from a
///   daemon that predates them — becomes `Unknown` carrying that sentence, so scan history goes on
///   rendering exactly as it did;
/// - a **known code**, which deserializes normally;
/// - an **unrecognised code** from a newer daemon, which becomes `Unknown` carrying the raw JSON.
///
/// Per-element rather than per-array, so one unreadable warning costs that warning and not the
/// whole terminal payload. This is the reason no data migration is needed: a backfill could only
/// rewrite the old sentences into `Unknown` objects — it cannot recover codes from prose — and it
/// would not remove the need for this path anyway, since old daemons keep posting strings.
pub fn deserialize_warnings<'de, D>(deserializer: D) -> Result<Vec<DiscoveryWarning>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw: Vec<serde_json::Value> = Vec::deserialize(deserializer)?;
    Ok(raw.into_iter().map(warning_from_value).collect())
}

/// The integration a hypervisor-guest warning stored before it carried one came from: they were
/// Proxmox's alone.
fn proxmox_integration() -> CredentialQueryPayloadDiscriminants {
    CredentialQueryPayloadDiscriminants::Proxmox
}

pub fn warning_from_value(value: serde_json::Value) -> DiscoveryWarning {
    if let serde_json::Value::String(detail) = value {
        return DiscoveryWarning::Unknown { detail };
    }
    serde_json::from_value::<DiscoveryWarning>(value.clone()).unwrap_or(DiscoveryWarning::Unknown {
        detail: value.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
    use strum::IntoEnumIterator;

    fn warnings_of(json: serde_json::Value) -> Vec<DiscoveryWarning> {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "deserialize_warnings")]
            warnings: Vec<DiscoveryWarning>,
        }
        serde_json::from_value::<Holder>(serde_json::json!({ "warnings": json }))
            .expect("the warnings field must never fail to deserialize")
            .warnings
    }

    /// The three shapes the four deploy directions put in this field, and the reason there is no
    /// data migration: every stored session written before warnings were coded holds bare English
    /// sentences, and `from_row` hard-errors rather than skipping a row it cannot read. A backfill
    /// could only rewrite those sentences into `Unknown` objects — it cannot recover a code from
    /// prose — and old daemons would keep posting strings regardless.
    #[test]
    fn strings_and_unrecognised_codes_both_survive_as_unknown() {
        let mixed = warnings_of(serde_json::json!([
            "Scan hit its time limit (4h) — 12 host(s) not scanned.",
            { "code": "SnmpCollectedNothing", "address": "10.0.0.1" },
            { "code": "SomethingANewerDaemonKnowsAbout", "address": "10.0.0.2" },
        ]));

        assert_eq!(
            mixed.iter().map(DiscoveryWarning::code).collect::<Vec<_>>(),
            vec![
                DiscoveryWarningCode::Unknown,
                DiscoveryWarningCode::SnmpCollectedNothing,
                DiscoveryWarningCode::Unknown,
            ]
        );

        let DiscoveryWarning::Unknown { detail } = &mixed[0] else {
            panic!("a legacy string must keep its text: {:?}", mixed[0]);
        };
        assert_eq!(
            detail,
            "Scan hit its time limit (4h) — 12 host(s) not scanned."
        );
    }

    /// One unreadable warning costs that warning, never the terminal payload. A scan whose
    /// completion is lost because of a malformed entry in a *non-fatal* list is the failure this
    /// per-element handling exists to prevent.
    #[test]
    fn one_unreadable_warning_does_not_take_the_payload_with_it() {
        let warnings = warnings_of(serde_json::json!([
            { "code": "SnmpCollectedNothing", "address": "not-an-address" },
            { "code": "SnmpCollectedNothing", "address": "10.0.0.1" },
        ]));

        assert_eq!(
            warnings
                .iter()
                .map(DiscoveryWarning::code)
                .collect::<Vec<_>>(),
            vec![
                DiscoveryWarningCode::Unknown,
                DiscoveryWarningCode::SnmpCollectedNothing
            ]
        );
    }

    /// The payload an old daemon posts, in full. It reaches the same handler as a current one, and
    /// a 422 here loses the whole terminal update — the run never records as complete, and its
    /// scanned entities go with it.
    #[test]
    fn a_pre_coded_daemons_payload_still_deserializes() {
        let payload: DiscoveryUpdatePayload = serde_json::from_value(serde_json::json!({
            "session_id": "00000000-0000-0000-0000-000000000001",
            "daemon_id": "00000000-0000-0000-0000-000000000002",
            "site_id": "00000000-0000-0000-0000-000000000003",
            "phase": "Complete",
            "discovery_type": { "type": "Network", "subnet_ids": null },
            "progress": 100,
            "error": null,
            "warnings": ["The SNMP queries credential for 10.0.0.5 was refused."],
            "started_at": null,
            "finished_at": null,
        }))
        .expect("an old daemon's terminal payload must not 422");

        assert_eq!(payload.warnings.len(), 1);
        assert_eq!(payload.warnings[0].code(), DiscoveryWarningCode::Unknown);
    }

    /// A coded credential warning recorded before `credential_id` existed keeps its code.
    ///
    /// The field is optional precisely so this stays true. Were it required, the element would
    /// fail to parse and `warning_from_value` would fold it into `Unknown` — which loses the code,
    /// the rung it is filed under, its sentence and its action, and renders the row as raw JSON.
    /// That would hit every historical row *and* every warning from a daemon not yet on this
    /// release, since the warning is built daemon-side.
    #[test]
    fn a_walk_warning_from_before_causes_keeps_its_code_and_says_none_were_recorded() {
        let warnings = warnings_of(serde_json::json!([
            { "code": "SnmpCollectedNothing", "address": "10.91.16.1" },
            { "code": "SnmpWalkBridgeMibAbsent", "address": "10.91.16.1", "group": "BridgePortNumbering" },
            { "code": "SnmpWalkNoAnswer", "address": "10.91.16.1", "group": "Lldp" },
        ]));

        assert_eq!(
            warnings.iter().map(|w| w.code()).collect::<Vec<_>>(),
            vec![
                DiscoveryWarningCode::SnmpCollectedNothing,
                DiscoveryWarningCode::SnmpWalkBridgeMibAbsent,
                DiscoveryWarningCode::SnmpWalkNoAnswer,
            ],
            "an old daemon's walk warnings keep their codes: {warnings:?}"
        );
        assert!(matches!(
            warnings[0],
            DiscoveryWarning::SnmpCollectedNothing {
                failures: None,
                credential_id: None,
                ..
            }
        ));
    }

    #[test]
    fn a_credential_warning_from_before_ids_keeps_its_code_and_carries_none() {
        let warnings = warnings_of(serde_json::json!([
            {
                "code": "CredentialMalformed",
                "address": "192.168.4.187",
                "integration": "Snmp",
                "detail": "Failed to read community from public: No such file or directory",
            },
            {
                "code": "CredentialTargetNotResponding",
                "address": "10.0.0.9",
                "integration": "UnifiController",
            },
        ]));

        assert_eq!(
            warnings.iter().map(|w| w.code()).collect::<Vec<_>>(),
            vec![
                DiscoveryWarningCode::CredentialMalformed,
                DiscoveryWarningCode::CredentialTargetNotResponding,
            ],
            "an old row must keep its code rather than degrading to Unknown: {warnings:?}"
        );

        match &warnings[0] {
            DiscoveryWarning::CredentialMalformed(attempt) => {
                assert_eq!(attempt.credential_id, None);
                // The rest of the payload still reads, so the row renders as it always did.
                assert_eq!(attempt.address.to_string(), "192.168.4.187");
                assert!(attempt.detail.is_some());
            }
            other => panic!("expected CredentialMalformed, got {other:?}"),
        }
        assert!(matches!(
            warnings[1],
            DiscoveryWarning::CredentialTargetNotResponding {
                credential_id: None,
                ..
            }
        ));
    }

    /// The other direction: a warning that does carry an id round-trips it, so the field survives
    /// the trip through `discovery.run_type` rather than being dropped on write or read.
    #[test]
    fn a_credential_id_survives_a_round_trip_through_the_persisted_shape() {
        let credential_id = Uuid::from_u128(0x5ca0);
        let warning = DiscoveryWarning::CredentialMalformed(CredentialAttempt {
            address: "192.168.4.187".parse().unwrap(),
            integration: CredentialQueryPayloadDiscriminants::Snmp,
            detail: None,
            credential_id: Some(credential_id),
        });

        let back = warnings_of(serde_json::json!([serde_json::to_value(&warning).unwrap()]));

        assert_eq!(back, vec![warning]);
        assert!(matches!(
            &back[0],
            DiscoveryWarning::CredentialMalformed(a) if a.credential_id == Some(credential_id)
        ));
    }

    /// Every code round-trips through the tag it serializes as, which is also the metric label and
    /// the fixture id the UI resolves its sentence from. A code whose tag does not deserialize
    /// back to itself would silently become `Unknown` on the next read of its own record.
    #[test]
    fn every_code_round_trips_through_its_serialized_name() {
        for code in DiscoveryWarningCode::iter() {
            let json = serde_json::to_value(code).expect("serializable");
            let back: DiscoveryWarningCode =
                serde_json::from_value(json.clone()).expect("deserializable");
            assert_eq!(back, code, "{json} did not round-trip");
        }
    }

    /// A code that declares an `snmp_check` is one the UI builds commands for, from the warning's
    /// address, its group (named on the wire, in its failures, or implied by the code) and the stored credential it
    /// names. A checkable code missing any of the three would render a command with a hole in it.
    #[test]
    fn every_checkable_code_carries_what_its_commands_are_built_from() {
        let credential_id = Uuid::from_u128(0xc1);
        for code in DiscoveryWarningCode::iter().filter(|c| c.snmp_check().is_some()) {
            let warning = warnings_of(serde_json::json!([{
                "code": code,
                "address": "10.0.0.1",
                "group": "Lldp",
                "cause": "TimedOut",
                "failures": [{ "group": "Interfaces", "cause": "TimedOut" }],
                "limit": 10000,
                "source": "IfNumber",
                "expected": 23,
                "observed": 1,
                "collected": 3,
                "dropped": 1,
                "total": 4,
                "misplaced": 2,
                "discarded": 14,
                "kept": 0,
                "consequence": "AllLinksLost",
                "credential_id": credential_id,
            }]))
            .remove(0);

            assert_eq!(
                warning.code(),
                code,
                "{code:?} did not deserialize as itself"
            );
            assert_eq!(
                warning.credential_id(),
                Some(credential_id),
                "{code:?} drops the credential its commands are authenticated with"
            );
            let wire = serde_json::to_value(&warning).expect("serializable");
            assert!(
                wire.get("group").is_some()
                    || wire.get("failures").is_some()
                    || code.snmp_check_group().is_some(),
                "{code:?} names no group to check, on the wire or by declaration"
            );
        }
    }

    /// The metric's `integration` label has to be bounded, and `Unknown` is the one code that can
    /// carry arbitrary text. It must never name an integration, or the label picks up whatever a
    /// newer daemon or a historical row happened to contain.
    #[test]
    fn an_unknown_warning_names_no_integration() {
        let warning = DiscoveryWarning::Unknown {
            detail: "anything at all".to_string(),
        };
        assert_eq!(warning.integration(), None);
    }
}

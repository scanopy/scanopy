//! The English behind each code, and the contract the UI fills it from.
//!
//! [`TypeMetadataProvider::description`] is a *template*: named slots the UI substitutes from the
//! warnings carrying that code. It reaches the browser as `meta_warning_codes_<Code>_description`
//! through the fixture and paraglide, which is what makes a scan warning translatable for the
//! first time.
//!
//! Slot names are declared once, by [`DiscoveryWarningCode::slots`], and published in the
//! fixture's `metadata` so the UI renderer is checked against the same list the template is. Two
//! things enforce the agreement rather than author discipline: `slots()` is an exhaustive match,
//! so a new code cannot compile without declaring its slots, and the test at the bottom of this
//! file walks every code and fails if a template's slots and its declared slots disagree.
//!
//! The joining is deliberately *not* done here. `{addresses}` arrives already joined by
//! `Intl.ListFormat` in the reader's locale, which is strictly better than the English "A, B, and
//! C" this code used to build.

use serde_json::json;

use super::{DiscoveryWarningCode, SnmpCheck, SnmpWalkGroup, WarningRemedy};
use crate::server::issues::types::IssueCategory;
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

/// How much a warning cost the scan, which is what its colour and icon say at a glance.
///
/// Deliberately *not* the hierarchy the warning list is organised by. It measures what the scan
/// lost, which is a different question from what the reader has to do about it, and the two come
/// apart hard: every credential failure is `Lost`, and so is every malformed-neighbour record
/// whose own sentence ends "Rescanning will not change this". [`WarningRemedy`] is the axis that
/// orders the list; this one stays the glyph on each row, which is what it was written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Severity {
    /// Data is missing or a credential does not work. Acting on it changes the next scan.
    Lost,
    /// Something is incomplete or uncertain, and a later scan may well fix it.
    Degraded,
    /// A fact about the device, not a fault. Nothing to fix.
    Informational,
}

impl DiscoveryWarningCode {
    /// The named slots this code's description interpolates.
    ///
    /// Exhaustive, so a new code cannot ship without declaring what fills it.
    pub fn slots(&self) -> &'static [&'static str] {
        match self {
            Self::InterfaceSetCutShort
            | Self::InterfaceDetailsCutShort
            | Self::VlanRecordingFailed => &["addresses"],

            // `failures` renders as one clause per cause, naming the groups that ended that way.
            Self::SnmpCollectedNothing => &["addresses", "failures"],

            Self::SnmpWalkFailed => &["addresses", "groups", "cause"],

            // Shaped like the credential family: the integrations identify the statement and the
            // addresses aggregate, so hosts read by the same pair in the same order share a
            // sentence and a different pair gets its own.
            Self::EqualReachIntegrationsMerged => &["addresses", "first", "second"],

            Self::SnmpWalkEntryCap => &["addresses", "groups", "limit"],

            Self::SnmpWalkUnsupported
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkPartialRecorded
            | Self::SnmpWalkBridgeMibAbsent
            | Self::SnmpWalkNoAnswer => &["addresses", "groups"],

            Self::ClaimedCountReadCutShort | Self::ClaimedCountUnderRead => {
                &["addresses", "source", "expected", "observed"]
            }
            Self::ClaimedCapabilityReadCutShort | Self::ClaimedCapabilityEmpty => {
                &["addresses", "source", "group"]
            }

            Self::LldpLocalPortDropped | Self::LldpLocalPortDroppedReadCutShort => {
                &["addresses", "dropped", "total"]
            }
            Self::LldpLocalPortMisplaced => &["addresses", "misplaced"],
            Self::VlanPortsUnresolved => &["addresses", "unresolved"],

            Self::MalformedNeighboursWalkCutShort
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex => {
                &["addresses", "discarded", "consequence"]
            }

            Self::CredentialTargetNotScanned | Self::CredentialTargetNotResponding => {
                &["credential", "addresses"]
            }
            Self::CredentialGateClosed => &["credential", "addresses", "ports"],
            Self::CredentialDaemonOsMismatch => &["credential", "declared", "daemon", "actual"],
            Self::CredentialNeedsNewerDaemon => {
                &["credential", "gap", "required", "daemon", "version"]
            }
            Self::CredentialWithoutTarget => &["credential"],
            Self::CredentialLoginUnavailable => &["credential"],
            // The daemon names whose configuration accepts a self-signed certificate.
            Self::CredentialTlsFailed => &["credential", "addresses", "daemon", "detail"],
            Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialCollectionTimedOut
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut => &["credential", "addresses", "detail"],

            // The integration identifies the statement and the hosts aggregate, so one sentence
            // per integration names every host it was found on. `discovers` is the integration's
            // own "what's discovered" text, which says what a credential adds.
            Self::IntegrationWithoutCredential => &["integration", "count", "discovers"],

            // `addresses` renders each guest as its name and address, joined like any other.
            // `integration` names the hypervisor product, so Proxmox and libvirt guests are separate
            // sentences.
            Self::GuestOutsideScan => &["addresses", "integration"],
            Self::GuestBehindHypervisor => &["addresses", "integration", "bridge", "hypervisor"],
            Self::GuestIsolated => &["addresses", "integration", "bridge"],

            Self::ConnectionsWithoutProtocolResponse => &["cidr", "declined", "ports"],

            Self::ScanTimeLimitWithEstimate => &["hours", "hosts_not_scanned", "minutes_remaining"],
            Self::ScanTimeLimit => &["hours", "hosts_not_scanned"],
            Self::DcpSweepTimedOut | Self::IcmpSweepTimedOut => &["seconds"],
            Self::ReverseDnsTimedOut => &["count"],

            // One sentence per subnet: `cidr` identifies the statement and nothing aggregates.
            Self::ArpSweepTruncated => &["cidr", "addresses_swept", "subnet_addresses", "cutoff"],
            Self::IcmpSweepTruncated => &["addresses_pinged", "cutoff", "cidrs"],
            Self::SubnetProbedWithoutInterface => &["cidr", "addresses", "minutes"],
            Self::ContainerSubnetScanned => &["cidr"],
            Self::DeepScanConcurrencyReduced => {
                &["daemon", "fd_limit", "concurrency", "expected_concurrency"]
            }
            Self::PortScanDescriptorsExhausted => &["reductions", "lowest_batch_size"],
            Self::InterfaceFilterMatchedNothing => &["daemon", "filters", "interfaces"],
            Self::ArpSweepUnavailable | Self::IcmpSweepUnavailable => &["daemon"],

            // No `examples` slot: the pairs these name are a list, and the UI renders them as one
            // under the sentence rather than joining eight of them into its last clause.
            Self::LldpNeighbourNotFound
            | Self::LldpNeighbourAmbiguous
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::LldpPortAmbiguous
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered => &["count"],

            Self::ProvisionalSubnetInferred | Self::UnconfirmedHostInferred => &["count"],

            Self::NeighbourResolutionIncomplete => &["budget_seconds", "neighbours"],
            Self::FdbResolutionIncomplete => &["budget_seconds", "interfaces"],

            Self::OutdatedDaemonFormat => &["daemon_version"],
            Self::DaemonInDesktopVm => &["daemon", "vm"],

            Self::WarningsTruncated => &["elided"],
            Self::Unknown => &["detail"],
        }
    }

    fn severity(&self) -> Severity {
        match self {
            // Nothing was recorded, or the credential cannot be used as configured.
            Self::SnmpWalkPartialDiscarded
            | Self::VlanRecordingFailed
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::MalformedNeighboursWalkCutShort
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::CredentialTargetNotScanned
            | Self::CredentialTargetNotResponding
            | Self::CredentialGateClosed
            | Self::CredentialDaemonOsMismatch
            | Self::CredentialNeedsNewerDaemon
            | Self::CredentialLoginUnavailable
            | Self::CredentialWithoutTarget
            | Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialTlsFailed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialCollectionTimedOut
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut
            // Recorded, and with nothing on them identified.
            | Self::GuestOutsideScan
            | Self::GuestBehindHypervisor
            | Self::GuestIsolated
            // ARP, mDNS and LLDP never leave the VM, so whatever only they find is missing.
            | Self::DaemonInDesktopVm
            | Self::ScanTimeLimitWithEstimate
            | Self::ScanTimeLimit
            | Self::DcpSweepTimedOut
            | Self::IcmpSweepTimedOut
            // Hosts past the cutoff, on the daemon's own subnets, or reachable only by ARP or
            // ping were never looked for, and ports that hit the limit were never probed.
            | Self::ArpSweepTruncated
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable
            | Self::PortScanDescriptorsExhausted => Severity::Lost,

            // The host is still recorded; it is only missing a name DNS would have given it.
            Self::ReverseDnsTimedOut => Severity::Degraded,

            // Addresses the ping sweep skipped are still probed over TCP, and the other three
            // cost time rather than data.
            Self::IcmpSweepTruncated
            | Self::SubnetProbedWithoutInterface
            | Self::ContainerSubnetScanned
            | Self::DeepScanConcurrencyReduced => Severity::Degraded,

            // Not `Lost`: nothing was lost. Addresses that answered a handshake and nothing else
            // were declined, and on the evidence they hold nothing. What the reader has to decide
            // is whether that is true of their network — which is a decision, not a shortfall.
            Self::ConnectionsWithoutProtocolResponse => Severity::Degraded,

            // Incomplete, or resolved to less than it could have been.
            Self::InterfaceSetCutShort
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkPartialRecorded
            | Self::SnmpWalkNoAnswer
            | Self::SnmpWalkFailed
            | Self::ClaimedCountReadCutShort
            | Self::ClaimedCountUnderRead
            | Self::ClaimedCapabilityReadCutShort
            | Self::ClaimedCapabilityEmpty
            | Self::LldpLocalPortMisplaced
            | Self::VlanPortsUnresolved
            | Self::SnmpCollectedNothing
            | Self::LldpNeighbourNotFound
            | Self::LldpNeighbourAmbiguous
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::LldpPortAmbiguous
            // The scan contradicts a device a person set, which may be stale or may be a device
            // that went idle: uncertain, and the next scan can clear it.
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::WarningsTruncated => Severity::Degraded,

            // True of the device, and no scan will change it.
            Self::InterfaceDetailsCutShort
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkUnsupported
            | Self::SnmpWalkBridgeMibAbsent
            // A range Scanopy proposes, not a fault: the segment is probably real and the operator
            // is being asked to confirm it, which is a different thing from something going wrong.
            | Self::ProvisionalSubnetInferred
            | Self::UnconfirmedHostInferred
            // The old format was translated, so this scan lost nothing. It reports a daemon
            // that will lose something once the compatibility window closes.
            | Self::OutdatedDaemonFormat
            // Running two full-ifTable integrations against one device is supported. Nothing was
            // lost that the configuration did not choose.
            | Self::EqualReachIntegrationsMerged
            // Nothing failed: the scan found something more it could read with a credential.
            // Discovery agrees with a device a person set: nothing is wrong with the map.
            | Self::ConnectedDeviceDiscovered
            | Self::IntegrationWithoutCredential
            | Self::Unknown => Severity::Informational,
            // Links are missing that the device did advertise, which is data loss for this scan
            // rather than something for the operator to confirm.
            Self::NeighbourResolutionIncomplete
            | Self::FdbResolutionIncomplete => Severity::Degraded,
        }
    }

    /// What this code asks of the person reading it.
    ///
    /// Exhaustive, so a new code cannot ship without someone deciding whether it is work for the
    /// reader — which is the question the warning list is organised around and the one the old
    /// flat list never answered.
    pub fn remedy(&self) -> WarningRemedy {
        match self {
            // The credential family stays whole. Several of these sentences straddle Scanopy and
            // the far end ("check the address and port, and that the service is listening"), and
            // splitting them on where the fault lies would be a guess the diagnostic cannot
            // support. What they share is certain: a person has to look at that credential, and
            // the credential is a Scanopy record.
            Self::CredentialTargetNotScanned
            | Self::CredentialTargetNotResponding
            | Self::CredentialGateClosed
            | Self::CredentialDaemonOsMismatch
            | Self::CredentialNeedsNewerDaemon
            | Self::CredentialLoginUnavailable
            | Self::CredentialWithoutTarget
            | Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialTlsFailed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut
            // Adding the credential is the fix, and the create flow opens pre-filled from the row.
            | Self::IntegrationWithoutCredential
            // A daemon where the guest is, or the guest's subnet in the scan.
            | Self::GuestOutsideScan
            | Self::GuestBehindHypervisor
            | Self::GuestIsolated
            // A daemon on the subnet, for the middlebox case.
            | Self::ConnectionsWithoutProtocolResponse
            // Scan settings: the duration to raise.
            | Self::ScanTimeLimitWithEstimate
            | Self::ScanTimeLimit
            // The cutoff to lower, or the subnet to narrow or take out of the scan's targets.
            | Self::ArpSweepTruncated
            | Self::IcmpSweepTruncated
            | Self::SubnetProbedWithoutInterface
            | Self::ContainerSubnetScanned
            // The daemon is Scanopy's own component: its file-descriptor limit, its interface
            // filter and its raw-socket rights are set where it is installed.
            | Self::DeepScanConcurrencyReduced
            | Self::PortScanDescriptorsExhausted
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable
            // The one warning with a resolution flow of its own, and the one that repeats on
            // every scan until someone answers it.
            | Self::ProvisionalSubnetInferred
            | Self::UnconfirmedHostInferred
            // A device a person set, which they update or remove in the port's Connected Devices.
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered
            // Duplicate host records are a Scanopy-side data problem, and merging them is a
            // shipped action.
            | Self::LldpNeighbourAmbiguous
            // Upgrading the daemon is the fix, and the daemon is Scanopy's own component.
            | Self::OutdatedDaemonFormat
            // Installing the daemon on the host itself is the fix, from the create-daemon flow.
            | Self::DaemonInDesktopVm => WarningRemedy::FixInScanopy,

            // The device says one thing and serves another. No Scanopy setting reaches these:
            // what has to change is the agent's view of its own tables.
            Self::ClaimedCapabilityEmpty
            | Self::ClaimedCountUnderRead
            | Self::SnmpCollectedNothing => WarningRemedy::CheckTheDevice,

            // Every request for the table failed the same way, with a cause the daemon saw: an
            // error status the device returned, or silence on the path to it. A rescan repeats it
            // until something on the device or the path changes.
            Self::SnmpWalkFailed => WarningRemedy::CheckTheDevice,

            // A read that stopped early or a write that failed once. Their own sentences already
            // say the values held were kept.
            Self::InterfaceSetCutShort
            | Self::InterfaceDetailsCutShort
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkNoAnswer
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkPartialRecorded
            | Self::ClaimedCountReadCutShort
            | Self::ClaimedCapabilityReadCutShort
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::MalformedNeighboursWalkCutShort
            | Self::VlanRecordingFailed
            // A sweep or lookup that did not answer in time, so the run went on without it. A
            // collection that ran past its integration's fixed per-host limit is the same: no
            // setting moves that limit, and the next scan tries again.
            | Self::CredentialCollectionTimedOut
            | Self::DcpSweepTimedOut
            | Self::IcmpSweepTimedOut
            | Self::ReverseDnsTimedOut
            // The run raised more warnings than its record holds. A later run that raises fewer
            // records them all.
            | Self::WarningsTruncated
            // The pass covers the whole site on the server and normally takes well under a
            // second, so no scan setting moves it. The next scan runs it again, and a repeat is a
            // fault to report.
            | Self::NeighbourResolutionIncomplete
            | Self::FdbResolutionIncomplete => WarningRemedy::ClearsOnTheNextScan,

            // Facts about a device, or about data that arrived malformed and stays that way.
            Self::SnmpWalkUnsupported
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkBridgeMibAbsent
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortMisplaced
            | Self::VlanPortsUnresolved
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::LldpNeighbourNotFound
            | Self::LldpPortNotFound
            | Self::LldpPortAmbiguous
            | Self::LldpPortNoStrategy
            // A supported configuration, reported so a missing link can be traced to the merge.
            | Self::EqualReachIntegrationsMerged
            // Carries whatever a newer binary sent, so there is nothing here to classify.
            | Self::Unknown => WarningRemedy::NothingToDo,
        }
    }

    /// Whether a daemon's latest run carrying this code is an Issue on the Setup list.
    pub fn is_setup_issue(&self) -> bool {
        self.issue_category().is_some()
    }

    /// Where a daemon's latest run carrying this code groups on the Setup list, or `None` when it
    /// is no Issue there: an Issue is a scan that left data missing that a person can act on.
    ///
    /// Exhaustive, so a new code has to say whether it belongs on Home, and under what.
    pub fn issue_category(&self) -> Option<IssueCategory> {
        Some(match self {
            Self::CredentialNeedsNewerDaemon
            | Self::DaemonInDesktopVm
            | Self::DeepScanConcurrencyReduced
            | Self::PortScanDescriptorsExhausted
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable => IssueCategory::Daemons,

            Self::CredentialTargetNotScanned
            | Self::CredentialTargetNotResponding
            | Self::CredentialDaemonOsMismatch
            | Self::CredentialLoginUnavailable
            | Self::CredentialGateClosed
            | Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialTlsFailed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut => IssueCategory::Credentials,

            // Not actionable by its remedy, but a silent SNMP device has no interfaces or
            // neighbours, and the issue leads to its credential.
            Self::SnmpWalkNoAnswer
            | Self::SnmpWalkFailed
            | Self::ClaimedCountUnderRead
            | Self::ClaimedCapabilityEmpty
            // A device a person set that the switch's scan no longer sees on its port, or that
            // discovery now reports there too.
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered
            | Self::SnmpCollectedNothing => IssueCategory::Devices,

            Self::GuestOutsideScan
            | Self::GuestBehindHypervisor
            | Self::GuestIsolated
            | Self::ConnectionsWithoutProtocolResponse
            | Self::ScanTimeLimit
            | Self::ScanTimeLimitWithEstimate
            | Self::ArpSweepTruncated
            | Self::IcmpSweepTruncated
            | Self::SubnetProbedWithoutInterface
            | Self::ContainerSubnetScanned => IssueCategory::Scans,

            // Live Setup items cover these: TargetlessCredential, UncoveredIntegration,
            // ReviewUnconfirmed and the daemon's Outdated health.
            Self::CredentialWithoutTarget
            | Self::IntegrationWithoutCredential
            | Self::ProvisionalSubnetInferred
            | Self::UnconfirmedHostInferred
            | Self::OutdatedDaemonFormat
            // Duplicates to merge and the report's own length: no data is missing.
            | Self::LldpNeighbourAmbiguous
            | Self::WarningsTruncated
            // Each clears on the next scan or needs no action.
            | Self::CredentialCollectionTimedOut
            | Self::InterfaceSetCutShort
            | Self::InterfaceDetailsCutShort
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkUnsupported
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkPartialRecorded
            | Self::SnmpWalkBridgeMibAbsent
            | Self::ClaimedCountReadCutShort
            | Self::ClaimedCapabilityReadCutShort
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::LldpLocalPortMisplaced
            | Self::MalformedNeighboursWalkCutShort
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::VlanRecordingFailed
            | Self::VlanPortsUnresolved
            | Self::EqualReachIntegrationsMerged
            | Self::DcpSweepTimedOut
            | Self::IcmpSweepTimedOut
            | Self::ReverseDnsTimedOut
            | Self::NeighbourResolutionIncomplete
            | Self::FdbResolutionIncomplete
            | Self::LldpNeighbourNotFound
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::LldpPortAmbiguous
            | Self::Unknown => return None,
        })
    }
}

impl HasId for DiscoveryWarningCode {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for DiscoveryWarningCode {
    fn color(&self) -> Color {
        match self.severity() {
            Severity::Lost => Color::Red,
            Severity::Degraded => Color::Amber,
            Severity::Informational => Color::Gray,
        }
    }

    fn icon(&self) -> Icon {
        match self.severity() {
            Severity::Lost => Icon::OctagonAlert,
            Severity::Degraded => Icon::TriangleAlert,
            Severity::Informational => Icon::Info,
        }
    }
}

impl TypeMetadataProvider for DiscoveryWarningCode {
    fn name(&self) -> &'static str {
        match self {
            Self::InterfaceSetCutShort => "Interface list cut short",
            Self::InterfaceDetailsCutShort => "Interface details cut short",
            Self::SnmpWalkEntryCap => "Table larger than one scan reads",
            Self::SnmpWalkUnsupported => "Not implemented over SNMP",
            Self::SnmpWalkDesynchronised => "Agent answered out of step",
            Self::SnmpWalkPartialDiscarded => "Partial read discarded",
            Self::SnmpWalkPartialRecorded => "Partial read recorded",
            Self::SnmpWalkBridgeMibAbsent => "Bridge MIB not served",
            Self::SnmpWalkNoAnswer => "Table read returned nothing",
            Self::SnmpWalkFailed => "Table read failed",
            Self::ClaimedCountReadCutShort => "Claimed count, read cut short",
            Self::ClaimedCountUnderRead => "Fewer rows than the device claims",
            Self::ClaimedCapabilityReadCutShort => "Claimed capability, read cut short",
            Self::ClaimedCapabilityEmpty => "Claimed capability, nothing served",
            Self::LldpLocalPortDropped => "LLDP neighbours discarded",
            Self::LldpLocalPortDroppedReadCutShort => "LLDP port table read cut short",
            Self::LldpLocalPortMisplaced => "LLDP neighbours possibly misplaced",
            Self::MalformedNeighboursWalkCutShort => "Neighbour identifiers cut short",
            Self::MalformedNeighboursGhostRows => "Neighbour rows without identifiers",
            Self::MalformedNeighboursIncompleteRecords => "Neighbours listed without identifiers",
            Self::MalformedNeighboursUnexpectedType => "Neighbour identifier of the wrong type",
            Self::MalformedNeighboursUnreadableIndex => "Neighbour position unreadable",
            Self::SnmpCollectedNothing => "SNMP answered but returned nothing",
            Self::VlanRecordingFailed => "VLANs could not be saved",
            Self::VlanPortsUnresolved => "VLAN members without an interface",
            Self::EqualReachIntegrationsMerged => "Interfaces merged from two integrations",
            Self::CredentialTargetNotScanned => "Credential target outside the scan",
            Self::CredentialTargetNotResponding => "Credential target did not respond",
            Self::CredentialGateClosed => "Credential port not open",
            Self::CredentialDaemonOsMismatch => "Credential set up for another OS",
            Self::CredentialNeedsNewerDaemon => "Daemon too old for part of a credential",
            Self::CredentialWithoutTarget => "Credential has no target",
            Self::CredentialLoginUnavailable => "Credential's login unavailable",
            Self::CredentialRejected => "Credential refused",
            Self::CredentialMalformed => "Credential incomplete",
            Self::CredentialTlsFailed => "TLS negotiation failed",
            Self::CredentialNotThisService => "Not the expected service",
            Self::CredentialCollectionFailed => "Collection failed after authenticating",
            Self::CredentialCollectionTimedOut => "Collection timed out after authenticating",
            Self::CredentialUnreachable => "Credential target unreachable",
            Self::CredentialTimedOut => "Credential attempt timed out",
            Self::IntegrationWithoutCredential => "{integration} found without a credential",
            Self::GuestOutsideScan => "{integration} guests outside the scan",
            Self::GuestBehindHypervisor => {
                "{integration} guests reachable only from their hypervisor"
            }
            Self::GuestIsolated => "{integration} guests on an isolated bridge",
            Self::ConnectionsWithoutProtocolResponse => "Handshakes with nothing behind them",
            Self::ScanTimeLimitWithEstimate => "Scan hit its time limit",
            Self::ScanTimeLimit => "Scan hit its time limit",
            Self::DcpSweepTimedOut => "PROFINET sweep timed out",
            Self::IcmpSweepTimedOut => "Ping sweep timed out",
            Self::ReverseDnsTimedOut => "Reverse DNS lookups timed out",
            Self::ArpSweepTruncated => "Subnet larger than the ARP Scan Cutoff",
            Self::IcmpSweepTruncated => "Ping sweep stopped at the ARP Scan Cutoff",
            Self::SubnetProbedWithoutInterface => "Slow subnet with no daemon interface",
            Self::ContainerSubnetScanned => "Container network scanned over the network",
            Self::DeepScanConcurrencyReduced => "File-descriptor limit slowed the deep scan",
            Self::PortScanDescriptorsExhausted => "Port scan ran out of file descriptors",
            Self::InterfaceFilterMatchedNothing => "Interface filter matched no interface",
            Self::ArpSweepUnavailable => "ARP unavailable to the daemon",
            Self::IcmpSweepUnavailable => "Ping unavailable to the daemon",
            Self::LldpNeighbourNotFound => "Neighbour device not discovered",
            Self::LldpNeighbourAmbiguous => "Neighbour device identifier not unique",
            Self::LldpPortNoStrategy => "No lookup for the advertised port id",
            Self::LldpPortNotFound => "Advertised port not found",
            Self::LldpPortAmbiguous => "Advertised port not unique",
            Self::ConnectedDevicePortDown => "Connected device on a port that is down",
            Self::ConnectedDeviceNotLearned => "Connected device not seen on its port",
            Self::ConnectedDeviceDiscovered => "Connected device now discovered",
            Self::ProvisionalSubnetInferred => "Address range assumed, please confirm",
            Self::UnconfirmedHostInferred => "Host known only from another device, please confirm",
            Self::NeighbourResolutionIncomplete => "Link resolution did not finish",
            Self::FdbResolutionIncomplete => "FDB link resolution did not finish",
            Self::OutdatedDaemonFormat => "Daemon is outdated",
            Self::DaemonInDesktopVm => "Daemon runs inside {vm}",
            Self::WarningsTruncated => "Some warnings not recorded",
            Self::Unknown => "Warning from another version",
        }
    }

    /// The sentence, with `{named}` slots the UI fills. Every slot here must appear in
    /// [`DiscoveryWarningCode::slots`] and vice versa — the test below enforces it.
    fn description(&self) -> &'static str {
        match self {
            Self::InterfaceSetCutShort => {
                "The SNMP interface list read from {addresses} stopped partway, so some interfaces are missing."
            }
            Self::InterfaceDetailsCutShort => {
                "{addresses} returned every SNMP interface, but the read of their details stopped partway, so some descriptions or speeds may be blank."
            }
            Self::SnmpWalkEntryCap => {
                "{addresses} has more {groups} than one scan reads — collection stops at {limit} entries per table, so the rest were not read. The data recorded is correct as far as it goes."
            }
            Self::SnmpWalkUnsupported => {
                "{addresses} does not implement {groups} over SNMP, so it cannot be read from the device at all. Previously discovered values were kept."
            }
            Self::SnmpWalkDesynchronised => {
                "{addresses} answered out of step with what was asked for {groups}, which usually means the agent is under load. Previously discovered values were kept and refresh on the next complete scan."
            }
            Self::SnmpWalkPartialDiscarded => {
                "{addresses} did not finish reporting {groups}, so what it did answer was not recorded — a partial read cannot tell a value that has gone from one that was not reached. Previously discovered values were kept, and refresh on the next complete scan."
            }
            Self::SnmpWalkPartialRecorded => {
                "{addresses} did not finish reporting {groups}, so what it read was recorded and the rest refreshes on the next complete scan."
            }
            Self::SnmpWalkBridgeMibAbsent => {
                "{addresses} did not answer for {groups}, which these switches commonly do not implement. Their MAC-address-table and VLAN membership cannot be read over SNMP."
            }
            Self::SnmpWalkNoAnswer => {
                "{addresses} returned no {groups} data, which usually means the SNMP view the device grants this credential's community or user leaves those tables out. Earlier values stay until a scan reads them."
            }
            Self::SnmpWalkFailed => {
                "The read of {groups} from {addresses} returned nothing: its last request {cause} after retries. Earlier values stay until a scan reads them."
            }
            Self::ClaimedCountReadCutShort => {
                "{addresses} reported {source} as {expected}, and the read ended at {observed} without finishing. That is how much of the table is missing. The Partial read discarded or Partial read recorded warning for the same device says why it ended. What was read is recorded."
            }
            Self::ClaimedCountUnderRead => {
                "{addresses} reported {source} as {expected}, but only {observed} could be read. What was read is recorded; a device may be misreporting its own count, or may be declining to serve the rest of the table to this credential."
            }
            Self::ClaimedCapabilityReadCutShort => {
                "{addresses} advertised {source}, and the read of that {group} ended without returning any. The Partial read discarded or Partial read recorded warning for the same device says why it ended; what a device advertises is why this is worth reading again rather than treating as empty."
            }
            Self::ClaimedCapabilityEmpty => {
                "{addresses} advertised {source}, but returned no {group} at all. A device that says it does this and then reports none of it is usually restricting what the credential may see — an SNMP view, or a VLAN context the query has to name."
            }
            Self::LldpLocalPortDropped => {
                "{addresses} reported LLDP neighbours on a local port that matches no interface on the device ({dropped} of {total}), so they are discarded and draw no links — those devices will look as though they have no LLDP neighbours. This usually means the switch numbers its LLDP ports separately from its interfaces, or did not answer for its LLDP port table."
            }
            Self::LldpLocalPortDroppedReadCutShort => {
                "{addresses} reported LLDP neighbours on a local port that matches no interface on the device ({dropped} of {total}), so they are discarded and draw no links — those devices will look as though they have no LLDP neighbours. The read of their own port numbering did not finish, so the numbering could not be matched up; the Partial read discarded or Partial read recorded warning for the same device says which table stopped and why. A complete scan may place these neighbours."
            }
            Self::LldpLocalPortMisplaced => {
                "{addresses} reported LLDP neighbours whose local port could not be identified but does match an interface number ({misplaced} in total), so they are drawn against a port that may not be the right one."
            }
            Self::MalformedNeighboursWalkCutShort => {
                "{addresses} reported neighbour records without the identifier needed to match the far end ({discarded} in total), so {consequence}. The read of the column identifying the far end stopped before its end, so these records may come back on the next complete scan."
            }
            Self::MalformedNeighboursGhostRows => {
                "{addresses} reported neighbour records without the identifier needed to match the far end ({discarded} in total), so {consequence}. The rows appeared only in the columns describing each neighbour, never in the one identifying it, so there was no identifier to lose. Rescanning will not change this."
            }
            Self::MalformedNeighboursIncompleteRecords => {
                "{addresses} reported neighbour records without the identifier needed to match the far end ({discarded} in total), so {consequence}. These neighbours were listed and then no identifier was supplied for them. The read finished, so rescanning will not change this."
            }
            Self::MalformedNeighboursUnexpectedType => {
                "{addresses} reported neighbour records without the identifier needed to match the far end ({discarded} in total), so {consequence}. The identifying column came back with a value of a type it cannot hold. Rescanning will not change this."
            }
            Self::MalformedNeighboursUnreadableIndex => {
                "{addresses} reported neighbour records without the identifier needed to match the far end ({discarded} in total), so {consequence}. Their position in the neighbour table could not be read, so they could not be tied to a local port. Rescanning will not change this."
            }
            Self::SnmpCollectedNothing => {
                "{addresses} answered the SNMP probe but returned no interfaces, neighbours, addresses or forwarding data at all. {failures}"
            }
            Self::VlanRecordingFailed => {
                "The VLANs reported by {addresses} could not be saved, so VLAN membership is missing from their interfaces. The devices answered correctly and saving the result failed. The next scan tries again. If it repeats, report a bug."
            }
            Self::VlanPortsUnresolved => {
                "{addresses} listed VLAN members that match no interface on the device ({unresolved} in total), so those members have no VLAN membership. They are link aggregation groups, or port names missing from the device's port table. Every other port on the device has its VLANs."
            }
            Self::EqualReachIntegrationsMerged => {
                "{addresses} answered both {first} and {second}, and both integrations reported a full interface table. Scanopy merged the two sets. On a port both describe, {first} answered first, so Scanopy used its row and its neighbours. Running both is supported."
            }
            Self::CredentialTargetNotScanned => {
                "The {credential} credential for {addresses} was not tried: no subnet this scan covers contains that address. Point the credential at a host this scan reaches."
            }
            Self::CredentialTargetNotResponding => {
                "The {credential} credential for {addresses} was not tried, because nothing answered there during the scan: the address is wrong, or the host was offline. Check the credential's target."
            }
            Self::CredentialGateClosed => {
                "The {credential} credential for {addresses} was not tried, because port {ports} was not open there — check the port configured on the credential."
            }
            Self::CredentialDaemonOsMismatch => {
                "The {credential} credential is set to read files on {declared} daemons, and {daemon} runs {actual}, so it skipped the credential. Change the credential's Daemon OS."
            }
            Self::CredentialNeedsNewerDaemon => {
                "The {credential} credential {gap}. That needs a daemon newer than {required}, and {daemon} runs {version}. Upgrade the daemon to use it."
            }
            Self::CredentialWithoutTarget => {
                "The {credential} credential is not assigned to a site or host, and no discovery targets it, so no daemon receives it. Add a target to the credential to use it."
            }
            Self::CredentialLoginUnavailable => {
                "The {credential} credential runs over an SSH login that no longer exists or is not a login, so no daemon received it. Choose a login for the credential to use it."
            }
            Self::CredentialRejected => {
                "The {credential} credential for {addresses} was refused — check the username, password or community string. ({detail})"
            }
            Self::CredentialMalformed => {
                "The {credential} credential for {addresses} is incomplete and could not be used — re-enter it. ({detail})"
            }
            Self::CredentialTlsFailed => {
                "The {credential} credential for {addresses} could not negotiate TLS. If the appliance serves a self-signed certificate, turn on Accept Invalid Scan Certificates in {daemon}'s configuration and restart it. ({detail})"
            }
            Self::CredentialNotThisService => {
                "The {credential} credential for {addresses} reached something that is not the expected service — check the port on the credential. ({detail})"
            }
            Self::CredentialCollectionFailed => {
                "The {credential} credential for {addresses} signed in, then failed while collecting. ({detail}) A credential without permission to read everything is the usual cause."
            }
            Self::CredentialCollectionTimedOut => {
                "The {credential} credential for {addresses} signed in, then ran past this integration's time limit on one host before it finished. ({detail}) The next scan tries again."
            }
            Self::CredentialUnreachable => {
                "The {credential} credential for {addresses} could not be reached: the address or port on the credential is wrong, or the service is not running on that host. Check the credential's address and port. ({detail})"
            }
            Self::CredentialTimedOut => {
                "The {credential} credential for {addresses} got no answer before it timed out: the address or port on the credential is wrong, or the service is not running on that host. Check the credential's address and port. ({detail})"
            }
            Self::IntegrationWithoutCredential => {
                "Scans found {integration} on {count} host(s), and no {integration} credential has connected to them. Create one for these hosts to {discovers}."
            }
            Self::GuestOutsideScan => {
                "{addresses} run on {integration} at addresses no subnet this scan covers, so they were recorded without ports or services. Add their subnet to the scan's targets."
            }
            Self::GuestBehindHypervisor => {
                "{addresses} run on {integration} on {bridge}, a bridge with no uplink that only {hypervisor} has an address on, so this scan reached no ports or services on them. Run a daemon on {hypervisor} to scan them."
            }
            Self::GuestIsolated => {
                "{addresses} run on {integration} on {bridge}, a bridge with no uplink and no hypervisor address, so no daemon outside it reaches them and they were recorded without ports or services. Install a daemon on a guest attached to {bridge} to scan them."
            }
            Self::ConnectionsWithoutProtocolResponse => {
                "{declined} address(es) in {cidr} completed a TCP connection on {ports} and then answered nothing, so no host was recorded at any of them. Something in the path — a firewall session helper, a load balancer, a scrubbing appliance — answers for addresses that hold no device, and a bare handshake cannot tell one from the other. If those addresses hold devices, install a daemon on {cidr} to scan them from inside it."
            }
            Self::ScanTimeLimitWithEstimate => {
                "Scan hit its time limit ({hours}h) — {hosts_not_scanned} host(s) not scanned (~{minutes_remaining} min of estimated work remaining). Raise Max Discovery Duration on the scan's Performance tab."
            }
            Self::ScanTimeLimit => {
                "Scan hit its time limit ({hours}h) — {hosts_not_scanned} host(s) not scanned. Raise Max Discovery Duration on the scan's Performance tab."
            }
            Self::DcpSweepTimedOut => {
                "The PROFINET device sweep did not finish within {seconds}s, so devices that answer only to it are missing from this scan. The next scan runs the sweep again. If it repeats, report a bug."
            }
            Self::IcmpSweepTimedOut => {
                "The ping sweep did not finish within {seconds}s, so hosts that answer only to ping are missing from this scan. The next scan runs the sweep again. If it repeats, report a bug."
            }
            Self::ReverseDnsTimedOut => {
                "{count} reverse DNS lookup(s) got no answer in time from the DNS resolver the daemon's host uses, so those hosts have no hostname from DNS in this scan."
            }
            Self::ArpSweepTruncated => {
                "{cidr} holds {subnet_addresses} addresses and the ARP sweep covered the first {addresses_swept}, the most that ARP Scan Cutoff /{cutoff} allows, so hosts past that point were not found. Lower ARP Scan Cutoff on the scan's Performance tab to cover the subnet."
            }
            Self::IcmpSweepTruncated => {
                "The ping sweep stopped after {addresses_pinged} addresses, the most that ARP Scan Cutoff /{cutoff} allows, so {cidrs} were not pinged in full and hosts there that answer only to ping were not found. Lower ARP Scan Cutoff on the scan's Performance tab."
            }
            Self::SubnetProbedWithoutInterface => {
                "This scan spent about {minutes} minutes on {addresses} addresses in {cidr} that hold nothing. The daemon has no interface on that subnet, so it probed each address over TCP, where a daemon on the subnet sweeps it with ARP in seconds. Narrow the target to the part that holds hosts, or remove it from the scan's targets."
            }
            Self::ContainerSubnetScanned => {
                "{cidr} is a container bridge network, and this scan probed it over the network. Docker and Podman discovery read the same containers from the runtime in seconds. Remove it from the scan's targets."
            }
            Self::DeepScanConcurrencyReduced => {
                "{daemon} has a file-descriptor limit of {fd_limit}, so it deep-scanned {concurrency} host(s) at a time where it otherwise scans {expected_concurrency}, and the scan took longer. Raise the hard file-descriptor limit for the daemon and restart it."
            }
            Self::PortScanDescriptorsExhausted => {
                "The port scan ran out of file descriptors and cut its batch {reductions} time(s), down to {lowest_batch_size} ports at once. Ports probed at those moments returned no result, so open ports may be missing from hosts in this scan. Raise the daemon's hard file-descriptor limit and restart it."
            }
            Self::InterfaceFilterMatchedNothing => {
                "Interfaces in {daemon}'s configuration is set to {filters}, and its host has {interfaces}, so the daemon found no subnet of its own to scan. Set Interfaces to names from that list, or clear it, and restart the daemon."
            }
            Self::ArpSweepUnavailable => {
                "{daemon} could not send ARP, so this scan found hosts only where a probed port answered, recorded no MAC addresses, and took longer. Sending ARP takes root or the NET_RAW and NET_ADMIN capabilities, and on Windows with Use Npcap ARP on, an Npcap install."
            }
            Self::IcmpSweepUnavailable => {
                "{daemon} could not open a raw ICMP socket, which takes root or the NET_RAW capability, so hosts that answer only to ping were not found."
            }
            Self::LldpNeighbourNotFound => {
                "LLDP/CDP neighbours name devices this site has not discovered ({count} in total), so they draw no links. This is expected where the far end is an endpoint or unmanaged device; a device that should have been scanned means the identifier it advertises is not one this site holds."
            }
            Self::LldpNeighbourAmbiguous => {
                "LLDP/CDP neighbours advertise an identifier that several hosts on this site hold ({count} in total), so no link is drawn to any of them. If those hosts are one device recorded twice, merge them and the link resolves. If they are separate devices, they share a default identifier such as a sysName, and no link is drawn until one of them advertises another."
            }
            Self::LldpPortNoStrategy => {
                "LLDP/CDP neighbours resolved to a device but advertise a port id of a subtype there is no lookup for ({count} in total), so Physical Topology draws a dashed device-level link instead of a port-to-port one."
            }
            Self::LldpPortNotFound => {
                "LLDP/CDP neighbours resolved to a device but no port on it matches the advertised port id ({count} in total), so Physical Topology draws a dashed device-level link instead of a port-to-port one."
            }
            Self::LldpPortAmbiguous => {
                "LLDP/CDP neighbours resolved to a device but several of its ports match the advertised port id ({count} in total), so it identifies none and Physical Topology draws a dashed device-level link instead of a port-to-port one."
            }
            Self::ConnectedDevicePortDown => {
                "{count} device(s) set as connected to a switch port are on a port the switch reports down, so nothing is reachable through it now. If a device was unplugged or moved, update or remove it in the port's Connected Devices."
            }
            Self::ConnectedDeviceNotLearned => {
                "{count} device(s) set as connected to a switch port weren't in the port's forwarding table at this scan. If a device moved to another port, update or remove it in the port's Connected Devices. A device that was idle can drop out of the table and reappear on a later scan."
            }
            Self::ConnectedDeviceDiscovered => {
                "{count} device(s) set as connected to a switch port are now reported on that port by discovery too, which draws the link on its own. Remove the entry you set in the port's Connected Devices."
            }
            Self::ProvisionalSubnetInferred => {
                "{count} subnet(s) on this site have a range Scanopy assumed rather than read, because devices reported addresses in them that nothing scanned holds. Nothing advertises a netmask, so the range around an address is a convention — confirm or correct it on the subnet. No daemon has an interface on these ranges, and they are reported on every scan until confirmed."
            }
            Self::UnconfirmedHostInferred => {
                "{count} host(s) on this site are known only because another device reported them: an LLDP/CDP neighbour advertised them, or a switch learned their MAC on one of its ports. No scan has reached them. Confirm and label, merge or dismiss each one on the host. They are reported on every scan until confirmed."
            }
            Self::NeighbourResolutionIncomplete => {
                "Matching LLDP/CDP neighbours to the devices and ports they name was stopped after {budget_seconds}s, with {neighbours} interface(s) advertising a neighbour on this site. Physical Topology is missing links this scan would otherwise have drawn, and the next scan runs the match again. If it happens again, report a bug."
            }
            Self::FdbResolutionIncomplete => {
                "Matching single-MAC forwarding-table entries to the devices they name was stopped after {budget_seconds}s, with {interfaces} interface(s) still carrying one. Physical Topology is missing links this scan would otherwise have drawn, and the next scan runs the match again. If it happens again, report a bug."
            }
            Self::OutdatedDaemonFormat => {
                "The daemon that ran this scan is on {daemon_version}. Upgrade it."
            }
            Self::DaemonInDesktopVm => {
                "{daemon} runs inside {vm}'s virtual machine, so it can't see ARP, mDNS or LLDP traffic on your network: hosts get no MAC addresses or mDNS names, and switches no LLDP links. Install a daemon directly on the machine, outside {vm}."
            }
            Self::WarningsTruncated => {
                "{elided} further warnings from this scan were not recorded, because it produced more than the scan record holds. A later scan that raises fewer warnings records them."
            }
            // The UI fills this with the legacy sentence as written, or, for a code from a newer
            // daemon, with a sentence saying to upgrade the server and rescan.
            Self::Unknown => "{detail}",
        }
    }

    /// Publishes the slot contract to the UI, which builds its parameters from the same list.
    /// The rung this code sits on, which is the section the UI files it under.
    ///
    /// `category` rather than a new field: `TypeMetadata` already has one, documented as the group
    /// a type is listed under, and warning codes were the registry leaving it null.
    fn category(&self) -> &'static str {
        self.remedy().id()
    }

    fn metadata(&self) -> serde_json::Value {
        json!({
            "slots": self.slots(),
            "concerns_credential": self.concerns_credential(),
            "is_setup_issue": self.is_setup_issue(),
            "issue_category": self.issue_category().map(|c| c.id()),
            "snmp_check": self.snmp_check(),
            "snmp_check_group": self.snmp_check_group(),
            "docs_path": self.docs_path(),
        })
    }
}

/// The docs section listing every scan setting.
const SCAN_SETTINGS_DOCS_PATH: &str = "/docs/using-scanopy/discovery/scans/#scan-settings";
/// The firewalled-segments guide's section on credentials for hosts behind the firewall.
const FIREWALLED_SEGMENT_CREDENTIALS_DOCS_PATH: &str =
    "/docs/guides/networking/firewalled-segments/#credentials-for-hosts-in-the-segment";

impl DiscoveryWarningCode {
    /// The one docs page for this code, as a root-relative path the UI turns into a link beside the
    /// row. `None` for a code with no page.
    ///
    /// Where the row has an action button that opens the setting, the link may explain the warning
    /// instead. Where there is no action, a description that tells the reader to change a setting
    /// links to where that setting is documented, and the test below holds every scan-setting label
    /// to that.
    pub fn docs_path(&self) -> Option<&'static str> {
        match self {
            Self::ArpSweepTruncated
            | Self::IcmpSweepTruncated
            | Self::ArpSweepUnavailable
            | Self::ScanTimeLimit
            | Self::ScanTimeLimitWithEstimate => Some(SCAN_SETTINGS_DOCS_PATH),

            // `CredentialTlsFailed` and `InterfaceFilterMatchedNothing` name daemon settings, and
            // their rows' buttons open the daemon configuration guide.

            // The row's button opens the credential's targets; the guide explains why a host past a
            // firewall was not scanned.
            Self::CredentialTargetNotScanned => Some(FIREWALLED_SEGMENT_CREDENTIALS_DOCS_PATH),

            _ => None,
        }
    }

    /// Whether this code reports on one credential, so a run shows it with that credential's
    /// results on the Credentials tab rather than among the scan's own warnings. Each code is on
    /// exactly one of the two.
    ///
    /// Exhaustive, so a new code has to say which.
    pub fn concerns_credential(&self) -> bool {
        match self {
            Self::CredentialTargetNotScanned
            | Self::CredentialTargetNotResponding
            | Self::CredentialGateClosed
            | Self::CredentialDaemonOsMismatch
            | Self::CredentialNeedsNewerDaemon
            | Self::CredentialLoginUnavailable
            | Self::CredentialWithoutTarget
            | Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialTlsFailed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialCollectionTimedOut
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut => true,

            Self::ClaimedCapabilityEmpty
            | Self::ClaimedCapabilityReadCutShort
            | Self::ClaimedCountReadCutShort
            | Self::ClaimedCountUnderRead
            | Self::ConnectionsWithoutProtocolResponse
            | Self::DcpSweepTimedOut
            | Self::EqualReachIntegrationsMerged
            | Self::FdbResolutionIncomplete
            | Self::IcmpSweepTimedOut
            | Self::InterfaceDetailsCutShort
            | Self::InterfaceSetCutShort
            // About a host with no credential, so there is no credential's results to file it
            // under. It sits with the scan's findings, where its row opens the create flow.
            | Self::IntegrationWithoutCredential
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::LldpLocalPortMisplaced
            | Self::LldpNeighbourAmbiguous
            | Self::LldpNeighbourNotFound
            | Self::LldpPortAmbiguous
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::MalformedNeighboursWalkCutShort
            | Self::NeighbourResolutionIncomplete
            | Self::OutdatedDaemonFormat
            | Self::DaemonInDesktopVm
            | Self::ProvisionalSubnetInferred
            | Self::UnconfirmedHostInferred
            | Self::GuestBehindHypervisor
            | Self::GuestIsolated
            | Self::GuestOutsideScan
            | Self::ReverseDnsTimedOut
            | Self::ScanTimeLimit
            | Self::ScanTimeLimitWithEstimate
            | Self::SnmpCollectedNothing
            | Self::SnmpWalkBridgeMibAbsent
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkFailed
            | Self::SnmpWalkNoAnswer
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkPartialRecorded
            | Self::SnmpWalkUnsupported
            | Self::Unknown
            | Self::VlanRecordingFailed
            | Self::VlanPortsUnresolved
            | Self::WarningsTruncated
            | Self::ArpSweepTruncated
            | Self::IcmpSweepTruncated
            | Self::SubnetProbedWithoutInterface
            | Self::ContainerSubnetScanned
            | Self::DeepScanConcurrencyReduced
            | Self::PortScanDescriptorsExhausted
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable => false,
        }
    }

    /// The net-snmp check that tests this code against the device, for every code about what a
    /// device returned to a read. `None` for the rest: matching against the inventory, saving,
    /// credentials and the scan as a whole come from no single read a command could repeat.
    ///
    /// Exhaustive, so a new code has to say whether an operator can check it.
    pub fn snmp_check(&self) -> Option<SnmpCheck> {
        match self {
            Self::SnmpWalkFailed
            | Self::SnmpWalkBridgeMibAbsent
            | Self::SnmpWalkNoAnswer
            | Self::SnmpCollectedNothing => Some(SnmpCheck::Repeat),

            Self::SnmpWalkPartialRecorded
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkUnsupported
            | Self::InterfaceSetCutShort
            | Self::InterfaceDetailsCutShort
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort => Some(SnmpCheck::Recount),

            Self::ClaimedCountReadCutShort
            | Self::ClaimedCountUnderRead
            | Self::ClaimedCapabilityReadCutShort
            | Self::ClaimedCapabilityEmpty => Some(SnmpCheck::Claim),

            Self::SnmpWalkDesynchronised => Some(SnmpCheck::Unordered),

            Self::MalformedNeighboursWalkCutShort
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::LldpLocalPortMisplaced => Some(SnmpCheck::Table),

            Self::CredentialTargetNotScanned
            | Self::CredentialTargetNotResponding
            | Self::CredentialGateClosed
            | Self::CredentialDaemonOsMismatch
            | Self::CredentialNeedsNewerDaemon
            | Self::CredentialLoginUnavailable
            | Self::CredentialWithoutTarget
            | Self::CredentialRejected
            | Self::CredentialMalformed
            | Self::CredentialTlsFailed
            | Self::CredentialNotThisService
            | Self::CredentialCollectionFailed
            | Self::CredentialCollectionTimedOut
            | Self::CredentialUnreachable
            | Self::CredentialTimedOut
            | Self::ConnectionsWithoutProtocolResponse
            | Self::DcpSweepTimedOut
            | Self::EqualReachIntegrationsMerged
            | Self::FdbResolutionIncomplete
            | Self::IcmpSweepTimedOut
            | Self::IntegrationWithoutCredential
            | Self::LldpNeighbourAmbiguous
            | Self::LldpNeighbourNotFound
            | Self::LldpPortAmbiguous
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered
            | Self::NeighbourResolutionIncomplete
            | Self::OutdatedDaemonFormat
            | Self::DaemonInDesktopVm
            | Self::ProvisionalSubnetInferred
            | Self::UnconfirmedHostInferred
            | Self::GuestOutsideScan
            | Self::GuestBehindHypervisor
            | Self::GuestIsolated
            | Self::ReverseDnsTimedOut
            | Self::ScanTimeLimit
            | Self::ScanTimeLimitWithEstimate
            | Self::Unknown
            | Self::VlanRecordingFailed
            | Self::VlanPortsUnresolved
            | Self::WarningsTruncated
            | Self::ArpSweepTruncated
            | Self::IcmpSweepTruncated
            | Self::SubnetProbedWithoutInterface
            | Self::ContainerSubnetScanned
            | Self::DeepScanConcurrencyReduced
            | Self::PortScanDescriptorsExhausted
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable => None,
        }
    }

    /// The group a checkable code is about when its warning carries none: the interface walk for
    /// the interface codes, LLDP local port numbering for the local-port codes. Every other
    /// checkable code names its group on the wire.
    pub fn snmp_check_group(&self) -> Option<SnmpWalkGroup> {
        match self {
            Self::InterfaceSetCutShort | Self::InterfaceDetailsCutShort => {
                Some(SnmpWalkGroup::Interfaces)
            }
            Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::LldpLocalPortMisplaced => Some(SnmpWalkGroup::LldpLocalPorts),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::types::metadata::TypeMetadataProvider;
    use std::collections::BTreeSet;
    use strum::IntoEnumIterator;

    /// Slots in a description have to match the slots the code declares, or the UI passes
    /// parameters paraglide does not expect and the sentence renders with holes in it.
    ///
    /// The pairing is otherwise pure author discipline across two files and a language boundary:
    /// the template here, the parameters the TypeScript renderer builds, and the paraglide message
    /// signature generated from this very string. Checking it here is the cheapest place to fail.
    #[test]
    fn every_description_interpolates_exactly_the_slots_it_declares() {
        let mut mismatched = Vec::new();

        for code in DiscoveryWarningCode::iter() {
            let in_template: BTreeSet<String> =
                crate::server::shared::types::metadata::extract_slots(code.description())
                    .into_iter()
                    .collect();
            let declared: BTreeSet<String> =
                code.slots().iter().map(|s| (*s).to_string()).collect();

            if in_template != declared {
                mismatched.push(format!(
                    "  {}\n    template declares: {:?}\n    slots() declares:  {:?}",
                    code.id(),
                    in_template,
                    declared,
                ));
            }
        }

        assert!(
            mismatched.is_empty(),
            "description templates and slots() disagree:\n{}",
            mismatched.join("\n")
        );
    }

    /// A name may be a template too, and splits the run report into one row per distinct title. It
    /// can only use slots the description declares, since those are the only parameters the UI
    /// builds for the code.
    #[test]
    fn every_name_interpolates_only_declared_slots() {
        for code in DiscoveryWarningCode::iter() {
            let declared: BTreeSet<String> =
                code.slots().iter().map(|s| (*s).to_string()).collect();
            let undeclared: Vec<String> =
                crate::server::shared::types::metadata::extract_slots(code.name())
                    .into_iter()
                    .filter(|slot| !declared.contains(slot))
                    .collect();
            assert!(
                undeclared.is_empty(),
                "{}'s name uses undeclared slots {undeclared:?}",
                code.id()
            );
        }
    }

    /// A setup issue asks for work, so it sits on an actionable rung. SnmpWalkNoAnswer is the one
    /// exception: its remedy says it clears, but a device that never answers stays empty.
    #[test]
    fn setup_issues_are_actionable_codes_plus_snmp_walk_no_answer() {
        for code in DiscoveryWarningCode::iter().filter(|c| c.is_setup_issue()) {
            assert!(
                code.remedy().is_actionable() || code == DiscoveryWarningCode::SnmpWalkNoAnswer,
                "{} is a setup issue on a rung that asks for nothing",
                code.id()
            );
        }
    }

    /// A description that names a scan setting links the page documenting it. Walks the scan
    /// settings' own labels, so a setting added later is held to the same rule.
    #[test]
    fn every_description_naming_a_scan_setting_links_its_docs() {
        use crate::server::discovery::r#impl::scan_settings::ScanSettings;

        let labels: Vec<String> = ScanSettings::field_definitions()
            .into_iter()
            .map(|field| {
                field
                    .label
                    .split(" (")
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert!(!labels.is_empty());

        for code in DiscoveryWarningCode::iter() {
            let named = labels
                .iter()
                .find(|label| code.description().contains(label.as_str()));
            if let Some(label) = named {
                assert!(
                    code.docs_path().is_some(),
                    "{} names {label} and links no docs page",
                    code.id()
                );
            }
        }
    }

    /// A slot value the UI cannot resolve renders as an empty string, so every code has to have
    /// something to say even when it takes no parameters at all.
    #[test]
    fn every_code_has_a_name_and_a_description() {
        for code in DiscoveryWarningCode::iter() {
            assert!(!code.name().is_empty(), "{} has no name", code.id());
            assert!(
                !code.description().is_empty(),
                "{} has no description",
                code.id()
            );
        }
    }
}

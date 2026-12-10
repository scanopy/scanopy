//! What a RunWarnings Issue reads from its warning code: name, category, sentence and fix.

use super::{DiscoveryWarningCode, WarningRemedy};
use crate::server::issues::types::{IssueAction, IssueCategory, IssueFix, IssueOverrides, docs};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// A RunWarnings Issue reads as its code: the code's name and category, a slot-free sentence, and
/// the code's fix. The fix is also the button on the code's row in a run's report, so a code that
/// raises no Issue may still name one.
impl IssueOverrides for DiscoveryWarningCode {
    /// The code's own name. Its `{integration}` or `{vm}` slot is filled from the Issue
    /// ([`crate::server::issues::types::Issue::title`]). IntegrationWithoutCredential names the
    /// UncoveredIntegration Issue, which no run raises.
    fn issue_name(&self) -> Option<&'static str> {
        Some(self.name())
    }

    /// What is wrong, for the Issue row and the Issue emails. Slot-free: the addresses, devices and
    /// details are the row's chips and the run's report. Every code that raises an Issue has one,
    /// which a test below enforces.
    fn issue_sentence(&self) -> Option<&'static str> {
        Some(match self {
            Self::CredentialNeedsNewerDaemon => {
                "Part of this credential needs a newer daemon than the one that ran the scan, so the daemon skipped it."
            }
            Self::DaemonInDesktopVm => {
                "The daemon runs inside a desktop virtual machine, so it can't see ARP, mDNS or LLDP traffic on your network."
            }
            Self::DeepScanConcurrencyReduced => {
                "The daemon's file-descriptor limit made it deep-scan fewer hosts at a time, so the scan took longer."
            }
            Self::PortScanDescriptorsExhausted => {
                "The port scan ran out of file descriptors, so open ports may be missing from hosts in this scan."
            }
            Self::InterfaceFilterMatchedNothing => {
                "The daemon's Interfaces setting matches none of its host's interfaces, so it found no subnet of its own to scan."
            }
            Self::ArpSweepUnavailable => {
                "The daemon couldn't send ARP, so the scan found fewer hosts and recorded no MAC addresses."
            }
            Self::IcmpSweepUnavailable => {
                "The daemon couldn't send ping, so hosts that answer only to ping weren't found."
            }
            Self::CredentialTargetNotScanned => {
                "The credential targets an address outside every subnet this scan covers, so it wasn't tried."
            }
            Self::CredentialTargetNotResponding => {
                "Nothing answered at the credential's target during the scan, so the credential wasn't tried."
            }
            Self::CredentialDaemonOsMismatch => {
                "The credential reads files on a different OS than the daemon runs, so the daemon skipped it."
            }
            Self::CredentialLoginUnavailable => {
                "The SSH login this credential runs over no longer exists, so no daemon received it."
            }
            Self::CredentialGateClosed => {
                "The port the credential uses wasn't open on its target, so the credential wasn't tried."
            }
            Self::CredentialRejected => {
                "The device refused the credential's username, password or community string."
            }
            Self::CredentialMalformed => {
                "The credential is incomplete, so the daemon couldn't use it."
            }
            Self::CredentialTlsFailed => {
                "The credential's target and the daemon couldn't negotiate TLS."
            }
            Self::CredentialNotThisService => {
                "The credential reached a different service than the one it's for."
            }
            Self::CredentialCollectionFailed => {
                "The credential signed in, then failed while collecting data."
            }
            Self::CredentialUnreachable => {
                "The daemon couldn't reach the service at the credential's address and port."
            }
            Self::CredentialTimedOut => {
                "The credential's target didn't answer before the attempt timed out."
            }
            Self::SnmpWalkNoAnswer => {
                "A device returned no data for part of its SNMP tables, which usually means the credential's SNMP view leaves them out."
            }
            Self::SnmpWalkFailed => "Reading part of a device's SNMP tables failed after retries.",
            Self::ClaimedCountUnderRead => {
                "A device served fewer table rows than it reports having."
            }
            Self::ClaimedCapabilityEmpty => {
                "A device advertised a capability over SNMP, then returned no data for it."
            }
            Self::ConnectedDevicePortDown => {
                "A device set as connected to a switch port is on a port the switch reports down."
            }
            Self::ConnectedDeviceNotLearned => {
                "A device set as connected to a switch port wasn't in that port's forwarding table at this scan."
            }
            Self::ConnectedDeviceDiscovered => {
                "Discovery now reports a device on the switch port it was set on by hand, and draws the link on its own."
            }
            Self::SnmpCollectedNothing => {
                "A device answered SNMP but returned no interfaces, neighbors, addresses or forwarding data."
            }
            Self::GuestOutsideScan => {
                "Guests run at addresses outside every subnet this scan covers, so they were recorded without ports or services."
            }
            Self::GuestBehindHypervisor => {
                "Guests sit on a bridge only their hypervisor reaches, so the scan found no ports or services on them."
            }
            Self::GuestIsolated => {
                "Guests sit on an isolated bridge no daemon reaches, so they were recorded without ports or services."
            }
            Self::ConnectionsWithoutProtocolResponse => {
                "Addresses on a subnet accepted a TCP connection and then answered nothing, so no host was recorded there."
            }
            Self::ScanTimeLimit | Self::ScanTimeLimitWithEstimate => {
                "The scan hit its time limit before it scanned every host."
            }
            Self::ArpSweepTruncated => {
                "The subnet is larger than ARP Scan Cutoff allows, so hosts past the cutoff weren't found."
            }
            Self::IcmpSweepTruncated => {
                "The ping sweep stopped at the ARP Scan Cutoff, so hosts that answer only to ping may be missing."
            }
            Self::SubnetProbedWithoutInterface => {
                "The scan spent a long time probing empty addresses on a subnet the daemon has no interface on."
            }
            Self::ContainerSubnetScanned => {
                "The scan probed a container bridge network over the network, which Docker and Podman discovery read faster."
            }
            _ => return None,
        })
    }

    /// The button on this code's row in a run's report, and the fix of the Issue it raises. `None`
    /// for a fact with nothing to change, which shows no button. A code that raises an Issue with
    /// no fix in Scanopy opens the run: its report says what to check on the device.
    fn issue_fix(&self) -> Option<IssueFix> {
        use IssueAction as A;
        Some(match self {
            Self::OutdatedDaemonFormat | Self::CredentialNeedsNewerDaemon => {
                IssueFix::new(A::UpgradeDaemon)
            }
            Self::ProvisionalSubnetInferred => IssueFix::new(A::ResolveAssumedRange),
            Self::UnconfirmedHostInferred => IssueFix::new(A::ResolveUnconfirmedHost),
            Self::LldpNeighbourAmbiguous => IssueFix::new(A::MergeDuplicateHosts),
            Self::IntegrationWithoutCredential => IssueFix::new(A::CreateCredential),
            Self::GuestBehindHypervisor => IssueFix::new(A::InstallDaemonOnHypervisor),
            Self::GuestIsolated => IssueFix::new(A::InstallDaemonOnBridge),
            Self::DaemonInDesktopVm => IssueFix::new(A::InstallDaemonOnHost),
            Self::ConnectionsWithoutProtocolResponse => IssueFix::new(A::InstallDaemonOnSubnet),
            Self::ScanTimeLimit | Self::ScanTimeLimitWithEstimate => {
                IssueFix::new(A::RaiseMaxDuration)
            }
            Self::ArpSweepTruncated | Self::IcmpSweepTruncated => IssueFix::new(A::LowerArpCutoff),
            Self::GuestOutsideScan => IssueFix::new(A::AddSubnetToScan),
            Self::SubnetProbedWithoutInterface | Self::SubnetTooLargeToScan => {
                IssueFix::new(A::NarrowScan)
            }
            Self::ContainerSubnetScanned => IssueFix::new(A::RemoveSubnetFromScan),
            Self::NeighbourResolutionIncomplete
            | Self::FdbResolutionIncomplete
            | Self::VlanRecordingFailed
            | Self::DcpSweepTimedOut
            | Self::IcmpSweepTimedOut
            | Self::SessionStuckDaemonRestarted => IssueFix::new(A::ReportBug),
            Self::DeepScanConcurrencyReduced | Self::PortScanDescriptorsExhausted => {
                IssueFix::with_docs(A::RaiseFdLimit, docs::FD_LIMIT)
            }
            // Accepting a self-signed certificate, the interface filter, and the raw-socket rights
            // ARP and ping need are the scanning daemon's own configuration.
            Self::CredentialTlsFailed
            | Self::InterfaceFilterMatchedNothing
            | Self::ArpSweepUnavailable
            | Self::IcmpSweepUnavailable => {
                IssueFix::with_docs(A::OpenDaemonConfigGuide, docs::DAEMON_CONFIGURATION)
            }
            Self::CredentialTargetNotScanned => IssueFix::new(A::ChangeCredentialTarget),
            Self::CredentialWithoutTarget => IssueFix::new(A::AssignCredentialTargets),
            Self::CredentialTargetNotResponding => IssueFix::new(A::CheckCredentialTarget),
            Self::CredentialUnreachable | Self::CredentialTimedOut => {
                IssueFix::new(A::CheckCredentialAddress)
            }
            Self::CredentialGateClosed | Self::CredentialNotThisService => {
                IssueFix::new(A::CheckCredentialPort)
            }
            Self::CredentialRejected => IssueFix::new(A::UpdateCredentialSecret),
            Self::CredentialMalformed => IssueFix::new(A::ReenterCredential),
            Self::CredentialDaemonOsMismatch => IssueFix::new(A::SetCredentialDaemonOs),
            Self::CredentialLoginUnavailable => IssueFix::new(A::ChooseSshLogin),
            Self::SnmpWalkNoAnswer => IssueFix::new(A::CheckSnmpCredential),
            // The detail names the cause, and the credential is where to look.
            Self::CredentialCollectionFailed | Self::CredentialCollectionTimedOut => {
                IssueFix::new(A::OpenCredential)
            }
            Self::ConnectedDevicePortDown
            | Self::ConnectedDeviceNotLearned
            | Self::ConnectedDeviceDiscovered => IssueFix::new(A::OpenConnectedPort),
            // Facts about a device or a run, with nothing in Scanopy to change. One that raises an
            // Issue opens the run that found it.
            Self::SnmpWalkFailed
            | Self::SnmpCollectedNothing
            | Self::ClaimedCountUnderRead
            | Self::ClaimedCapabilityEmpty => match self.remedy() {
                WarningRemedy::CheckTheDevice => IssueFix::new(A::TroubleshootDevice),
                _ => IssueFix::new(A::OpenScanRun),
            },
            Self::SnmpWalkBridgeMibAbsent
            | Self::InterfaceSetCutShort
            | Self::InterfaceDetailsCutShort
            | Self::SnmpWalkEntryCap
            | Self::SnmpWalkUnsupported
            | Self::SnmpWalkDesynchronised
            | Self::SnmpWalkPartialDiscarded
            | Self::SnmpWalkPartialRecorded
            | Self::ClaimedCountReadCutShort
            | Self::ClaimedCapabilityReadCutShort
            | Self::LldpLocalPortDropped
            | Self::LldpLocalPortDroppedReadCutShort
            | Self::LldpLocalPortMisplaced
            | Self::VlanPortsUnresolved
            | Self::MalformedNeighboursWalkCutShort
            | Self::MalformedNeighboursGhostRows
            | Self::MalformedNeighboursIncompleteRecords
            | Self::MalformedNeighboursUnexpectedType
            | Self::MalformedNeighboursUnreadableIndex
            | Self::LldpNeighbourNotFound
            | Self::LldpPortNoStrategy
            | Self::LldpPortNotFound
            | Self::LldpPortAmbiguous
            | Self::EqualReachIntegrationsMerged
            | Self::ReverseDnsTimedOut
            | Self::WarningsTruncated
            // A code this build doesn't know. The run report still opens a credential it names.
            | Self::Unknown => return None,
        })
    }

    /// Where a daemon's latest run carrying this code groups on the Setup list, or `None` when it
    /// is no Issue there: an Issue is a scan that left data missing that a person can act on.
    ///
    /// Exhaustive, so a new code has to say whether it belongs on Home, and under what.
    fn issue_category(&self) -> Option<IssueCategory> {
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
            // It ends the run Failed with SessionStoppedResponding, so that reason's FailedScans
            // Issue carries it. RunWarnings reads completed runs only.
            | Self::SessionStuckDaemonRestarted
            // An IPv6 /64 on the daemon's own host raises it on every run, so it stays in the run's
            // report rather than on Home.
            | Self::SubnetTooLargeToScan
            | Self::Unknown => return None,
        })
    }
}

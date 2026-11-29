import type { components } from '#lib/api/schema';
import { closeModal, navigateToEntity, openModal } from '#lib/shared/stores/modal-registry.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import { credentialIntegrations, entities } from '#lib/shared/stores/metadata.ts';
import {
	createIntegrationCredentialLabel,
	openCredentialCreate
} from '#lib/features/credentials/utils/prefill.ts';
import { createIconComponent } from '#lib/shared/utils/styling.ts';
import type { IconComponent } from '#lib/shared/utils/types.ts';
import {
	credentials_sshLoginRequired,
	daemons_upgradeDaemon,
	discovery_fixAddCredentialTarget,
	discovery_fixAddSubnetToScan,
	discovery_fixDaemonConfigGuide,
	discovery_fixChangeCredentialTarget,
	discovery_fixCheckAddressAndPort,
	discovery_fixCheckCredentialPort,
	discovery_fixCheckCredentialTarget,
	discovery_fixCheckSnmpCredential,
	discovery_fixDaemonOnBridge,
	discovery_fixDaemonOnHost,
	discovery_fixDaemonOnHypervisor,
	discovery_fixDaemonOnSubnet,
	discovery_fixLowerArpCutoff,
	discovery_fixNarrowScan,
	discovery_fixOpenCredential,
	discovery_fixOpenPort,
	discovery_fixOpenPorts,
	discovery_fixRaiseFdLimitGuide,
	discovery_fixRaiseTimeLimit,
	discovery_fixReenterCredential,
	discovery_fixRemoveSubnetFromScan,
	discovery_fixSetDaemonOs,
	discovery_fixUpdateSecret,
	hosts_mergeDuplicates,
	hosts_resolveUnconfirmed,
	subnets_resolveRange,
	support_reportBug
} from '#lib/paraglide/messages.js';
import { BUG_REPORT_URL } from '#lib/features/support/support.ts';
import { docsUrl } from '#lib/shared/utils/docs.ts';
import { credentialIdsOf, type DiscoveryWarningCode, type WarningEntry } from './warnings';
import type { CredentialLookup } from './snmpCheck';

type CredentialIntegration = components['schemas']['CredentialIntegration'];

/** A warning row's hand-off: the button's label and icon, and what it opens. */
export interface WarningAction {
	label: string;
	icon: IconComponent;
	run: () => void;
}

/** The run a row's warnings came from, which the actions read their ids off. */
export interface WarningRunContext {
	/** The daemon that ran the scan. One session has exactly one daemon. */
	daemonId: string;
	siteId: string;
	/** The scan whose settings the run used. `null` for a rescan, whose discovery is gone. */
	scanId: string | null;
	/** The stored credential a warning names, when it has loaded. */
	credentialOf: CredentialLookup;
}

/** Credential editor tab ids (`CredentialEditModal.svelte`). */
type CredentialTab = 'details' | 'credential' | 'assignments';

/**
 * Where a warning code's row hands off to. Each names one destination; the ids it opens come off
 * the row's warnings or its run when the action is built.
 */
type ActionDestination =
	/** Upgrade the daemon that ran the scan. */
	| { type: 'UpgradeDaemon' }
	/** Resolve the assumed range, or the list of them. */
	| { type: 'ResolveRange' }
	/** Resolve the unconfirmed host, or the list of them. */
	| { type: 'ResolveUnconfirmed' }
	/** Merge the host records a neighbour's identifier matched. */
	| { type: 'MergeDuplicates' }
	/** Create a credential for the integration, with its hosts assigned. */
	| { type: 'CreateCredential' }
	/** Install a new daemon, where `label` says. */
	| { type: 'CreateDaemon'; label: () => string }
	/** Change a setting on the scan's editor `tab`. */
	| { type: 'ScanSetting'; tab: string; label: () => string }
	/** A fault in Scanopy with no setting to change: a repeat is a bug to report. */
	| { type: 'ReportBug' }
	/** Raise the daemon's file-descriptor limit. */
	| { type: 'FdLimitGuide' }
	/** The daemon's own configuration, which only its host can change. */
	| { type: 'DaemonConfigGuide' }
	/** Change the credential on its editor `tab`. */
	| { type: 'CredentialFix'; tab: CredentialTab; label: () => string }
	/** Open the credential, whose fix only the warning's detail names. */
	| { type: 'OpenCredential' }
	/** Open the switch port a person set a connected device on. */
	| { type: 'OpenPort' };

/**
 * Every warning code's destination, or `null` for a code with none. A `Record` over the generated
 * code union, so a code the backend adds doesn't type-check until someone gives it a destination
 * or `null`. `warning-actions-coverage.test.ts` fails when a code filed as *Fix in Scanopy* has
 * `null`, since that section promises the reader a fix to open.
 */
const DESTINATIONS: Record<DiscoveryWarningCode, ActionDestination | null> = {
	// A credential withheld for the daemon's version is fixed the same way: upgrade that daemon.
	OutdatedDaemonFormat: { type: 'UpgradeDaemon' },
	CredentialNeedsNewerDaemon: { type: 'UpgradeDaemon' },

	ProvisionalSubnetInferred: { type: 'ResolveRange' },
	UnconfirmedHostInferred: { type: 'ResolveUnconfirmed' },
	LldpNeighbourAmbiguous: { type: 'MergeDuplicates' },
	IntegrationWithoutCredential: { type: 'CreateCredential' },

	// A daemon beside guests only one on their hypervisor or bridge can reach, onto the host of a
	// daemon whose VM keeps it off the LAN, or onto a subnet whose handshakes only a daemon with an
	// interface there can tell apart.
	GuestBehindHypervisor: { type: 'CreateDaemon', label: () => discovery_fixDaemonOnHypervisor() },
	GuestIsolated: { type: 'CreateDaemon', label: () => discovery_fixDaemonOnBridge() },
	DaemonInDesktopVm: { type: 'CreateDaemon', label: () => discovery_fixDaemonOnHost() },
	ConnectionsWithoutProtocolResponse: {
		type: 'CreateDaemon',
		label: () => discovery_fixDaemonOnSubnet()
	},

	// Max Discovery Duration, ARP Scan Cutoff and ARP Scan Rate are on Performance.
	ScanTimeLimit: {
		type: 'ScanSetting',
		tab: 'performance',
		label: () => discovery_fixRaiseTimeLimit()
	},
	ScanTimeLimitWithEstimate: {
		type: 'ScanSetting',
		tab: 'performance',
		label: () => discovery_fixRaiseTimeLimit()
	},
	ArpSweepTruncated: {
		type: 'ScanSetting',
		tab: 'performance',
		label: () => discovery_fixLowerArpCutoff()
	},
	IcmpSweepTruncated: {
		type: 'ScanSetting',
		tab: 'performance',
		label: () => discovery_fixLowerArpCutoff()
	},
	// The guests' subnet is added to the scan's targets; the slow subnet is narrowed or removed, and
	// the container network removed, on Targets.
	GuestOutsideScan: {
		type: 'ScanSetting',
		tab: 'targets',
		label: () => discovery_fixAddSubnetToScan()
	},
	SubnetProbedWithoutInterface: {
		type: 'ScanSetting',
		tab: 'targets',
		label: () => discovery_fixNarrowScan()
	},
	ContainerSubnetScanned: {
		type: 'ScanSetting',
		tab: 'targets',
		label: () => discovery_fixRemoveSubnetFromScan()
	},

	NeighbourResolutionIncomplete: { type: 'ReportBug' },
	FdbResolutionIncomplete: { type: 'ReportBug' },
	VlanRecordingFailed: { type: 'ReportBug' },
	DcpSweepTimedOut: { type: 'ReportBug' },
	IcmpSweepTimedOut: { type: 'ReportBug' },

	DeepScanConcurrencyReduced: { type: 'FdLimitGuide' },
	PortScanDescriptorsExhausted: { type: 'FdLimitGuide' },

	// Accepting a self-signed certificate, the interface filter, and the raw-socket rights ARP and
	// ping need are the scanning daemon's own configuration.
	CredentialTlsFailed: { type: 'DaemonConfigGuide' },
	InterfaceFilterMatchedNothing: { type: 'DaemonConfigGuide' },
	ArpSweepUnavailable: { type: 'DaemonConfigGuide' },
	IcmpSweepUnavailable: { type: 'DaemonConfigGuide' },

	// A target lives on Assignments; the port, secret, daemon OS and SSH login on Credential.
	CredentialTargetNotScanned: {
		type: 'CredentialFix',
		tab: 'assignments',
		label: () => discovery_fixChangeCredentialTarget()
	},
	CredentialWithoutTarget: {
		type: 'CredentialFix',
		tab: 'assignments',
		label: () => discovery_fixAddCredentialTarget()
	},
	CredentialTargetNotResponding: {
		type: 'CredentialFix',
		tab: 'assignments',
		label: () => discovery_fixCheckCredentialTarget()
	},
	CredentialUnreachable: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixCheckAddressAndPort()
	},
	CredentialTimedOut: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixCheckAddressAndPort()
	},
	CredentialGateClosed: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixCheckCredentialPort()
	},
	CredentialNotThisService: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixCheckCredentialPort()
	},
	CredentialRejected: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixUpdateSecret()
	},
	CredentialMalformed: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixReenterCredential()
	},
	CredentialDaemonOsMismatch: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixSetDaemonOs()
	},
	CredentialLoginUnavailable: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => credentials_sshLoginRequired()
	},
	SnmpWalkNoAnswer: {
		type: 'CredentialFix',
		tab: 'credential',
		label: () => discovery_fixCheckSnmpCredential()
	},

	// A credential that signed in and then failed, or ran past its integration's fixed per-host
	// limit: the detail names the cause, and the credential is where to look.
	CredentialCollectionFailed: { type: 'OpenCredential' },
	CredentialCollectionTimedOut: { type: 'OpenCredential' },

	ConnectedDevicePortDown: { type: 'OpenPort' },
	ConnectedDeviceNotLearned: { type: 'OpenPort' },
	ConnectedDeviceDiscovered: { type: 'OpenPort' },

	// Facts about a device or a run, with nothing in Scanopy to change.
	SnmpWalkBridgeMibAbsent: null,
	SnmpWalkFailed: null,
	SnmpCollectedNothing: null,
	InterfaceSetCutShort: null,
	InterfaceDetailsCutShort: null,
	SnmpWalkEntryCap: null,
	SnmpWalkUnsupported: null,
	SnmpWalkDesynchronised: null,
	SnmpWalkPartialDiscarded: null,
	SnmpWalkPartialRecorded: null,
	ClaimedCountReadCutShort: null,
	ClaimedCountUnderRead: null,
	ClaimedCapabilityReadCutShort: null,
	ClaimedCapabilityEmpty: null,
	LldpLocalPortDropped: null,
	LldpLocalPortDroppedReadCutShort: null,
	LldpLocalPortMisplaced: null,
	VlanPortsUnresolved: null,
	MalformedNeighboursWalkCutShort: null,
	MalformedNeighboursGhostRows: null,
	MalformedNeighboursIncompleteRecords: null,
	MalformedNeighboursUnexpectedType: null,
	MalformedNeighboursUnreadableIndex: null,
	LldpNeighbourNotFound: null,
	LldpPortNoStrategy: null,
	LldpPortNotFound: null,
	LldpPortAmbiguous: null,
	EqualReachIntegrationsMerged: null,
	ReverseDnsTimedOut: null,
	WarningsTruncated: null,
	// A code this build doesn't know. A credential one still opens its credential (`actionFor`).
	Unknown: null
};

/** How to raise the daemon's file-descriptor limit, per operating system and install method. */
const FD_LIMIT_GUIDE = docsUrl('/docs/troubleshooting/daemon-setup/#too-many-open-files-error');

/** The daemon configuration reference, which names each setting and how to set it. */
const DAEMON_CONFIGURATION_GUIDE = 'https://scanopy.net/docs/reference/daemon-configuration/';

/** Whether a code is filed with a destination. For the coverage test. */
export function hasDestination(code: DiscoveryWarningCode): boolean {
	return DESTINATIONS[code] !== null;
}

/** Opens a credential's editor on `tab`, or the credentials list when no id was recorded. */
function openCredential(credentialId: string | undefined, tab: CredentialTab) {
	window.location.hash = 'credentials';
	if (!credentialId) {
		closeModal();
		return;
	}
	openModal('credential-editor', { id: credentialId, tab });
}

/**
 * The distinct sets of hosts an ambiguity row's neighbours could not choose between, each in the
 * order the server found them (oldest first). A set of fewer than two names nothing to merge, which
 * is every warning stored before the candidates were carried.
 */
export function duplicateGroupsOf(entry: Pick<WarningEntry, 'warnings'>): string[][] {
	const groups = new Map<string, string[]>();
	for (const w of entry.warnings) {
		if (w.code !== 'LldpNeighbourAmbiguous' || w.candidate_host_ids.length < 2) continue;
		const key = [...w.candidate_host_ids].sort().join(',');
		if (!groups.has(key)) groups.set(key, w.candidate_host_ids);
	}
	return [...groups.values()];
}

/**
 * The switch ports a connected-device row names, each with its switch, once each. A warning
 * recorded before ports were named by id contributes its switch with no port.
 */
export function connectedDevicePortsOf(
	entry: Pick<WarningEntry, 'warnings'>
): { hostId: string; interfaceId: string | null }[] {
	const seen = new Map<string, { hostId: string; interfaceId: string | null }>();
	for (const w of entry.warnings) {
		if (
			(w.code !== 'ConnectedDevicePortDown' &&
				w.code !== 'ConnectedDeviceNotLearned' &&
				w.code !== 'ConnectedDeviceDiscovered') ||
			!w.host_id
		) {
			continue;
		}
		const interfaceId = w.interface_id ?? null;
		const key = `${w.host_id}:${interfaceId ?? ''}`;
		if (!seen.has(key)) seen.set(key, { hostId: w.host_id, interfaceId });
	}
	return [...seen.values()];
}

/**
 * Where a row hands off to, when Scanopy owns the fix: its code's entry in `DESTINATIONS`, built
 * with the ids its warnings carry.
 *
 * A row without a destination renders no button rather than a dead one, and so does a destination
 * whose ids are gone (a deleted range, a rescan with no scan to open). A code with no destination
 * whose warnings carry an `integration` (one a newer daemon sends, `Unknown` here) still opens its
 * credential.
 */
export function actionFor(entry: WarningEntry, run: WarningRunContext): WarningAction | null {
	const destination = DESTINATIONS[entry.code];
	const [credentialId] = credentialIdsOf(entry);
	if (!destination) {
		return entry.warnings.some((w) => 'integration' in w)
			? openCredentialAction(credentialId, run)
			: null;
	}

	switch (destination.type) {
		case 'UpgradeDaemon':
			return {
				label: daemons_upgradeDaemon(),
				icon: createIconComponent('circle-arrow-up'),
				run: () => {
					// The daemon to upgrade is the one that ran this scan, so the id comes off the run
					// rather than the warning, which would let the two disagree.
					window.location.hash = 'daemons';
					openModal('upgrade-daemon', { id: run.daemonId });
				}
			};

		case 'ResolveRange': {
			// A range deleted since the scan has nothing left to resolve.
			const subnetIds = entry.warnings.flatMap((w) =>
				'subnet_id' in w && w.subnet_id ? [w.subnet_id] : []
			);
			if (subnetIds.length === 0) return null;
			return {
				label: subnets_resolveRange(),
				icon: createIconComponent('circle-dashed-check'),
				run: () => {
					window.location.hash = 'subnets';
					// One range resolves in place; several is a trip to the list, because the
					// four-way choice is made per subnet and there is no "all of them" answer.
					// Opening the resolve modal replaces this one; the list needs this one closed.
					if (subnetIds.length === 1) openModal('provisional-range', { id: subnetIds[0] });
					else closeModal();
				}
			};
		}

		case 'ResolveUnconfirmed': {
			// The same hand-off as an assumed range: one host resolves in place, several is the
			// list, where each one is settled on its own.
			const hostIds = entry.warnings.flatMap((w) =>
				w.code === 'UnconfirmedHostInferred' && w.host_id ? [w.host_id] : []
			);
			if (hostIds.length === 0) return null;
			return {
				label: hosts_resolveUnconfirmed(),
				icon: createIconComponent('circle-dashed-check'),
				run: () => {
					window.location.hash = 'hosts';
					if (hostIds.length === 1) openModal('unconfirmed-host', { id: hostIds[0] });
					else closeModal();
				}
			};
		}

		case 'MergeDuplicates': {
			// Each neighbour names the hosts its identifier matched. Neighbours naming the same set
			// are one group of records to merge. One group merges in place; several is the list,
			// filtered to those records, since the merge takes one pair at a time.
			const groups = duplicateGroupsOf(entry);
			if (groups.length === 0) return null;
			return {
				label: hosts_mergeDuplicates(),
				icon: createIconComponent('replace'),
				run: () => {
					if (groups.length === 1) {
						window.location.hash = 'hosts';
						// The first candidate is the oldest record, so it is the one kept.
						const [destination, other] = groups[0];
						openModal('host-merge', { id: other, subEntityId: destination });
						return;
					}
					const ids = new URLSearchParams();
					for (const id of new Set(groups.flat())) ids.append('ids', id);
					openTab('hosts', ids);
					closeModal();
				}
			};
		}

		case 'CreateCredential': {
			// The row's title names its integration, so every occurrence under it is that one.
			const found = entry.warnings.flatMap((w) =>
				w.code === 'IntegrationWithoutCredential' ? [w] : []
			);
			if (!found.length) return null;
			const integration: CredentialIntegration = found[0].integration;
			const hostIds = found.flatMap((w) => (w.host_id ? [w.host_id] : []));
			const siteIds = [run.siteId];
			return {
				label: createIntegrationCredentialLabel(integration),
				icon: credentialIntegrations.getIconComponent(integration),
				run: () => openCredentialCreate(integration, { hostIds, siteIds })
			};
		}

		case 'CreateDaemon':
			return {
				label: destination.label(),
				icon: entities.getIconComponent('Daemon'),
				run: () => {
					window.location.hash = 'daemons';
					openModal('create-daemon');
				}
			};

		case 'ScanSetting': {
			// A rescan's discovery is gone by now, so it has no settings to open.
			const scanId = run.scanId;
			if (!scanId) return null;
			return {
				label: destination.label(),
				icon: createIconComponent('sliders-horizontal'),
				run: () => {
					window.location.hash = 'discovery-scans';
					openModal('discovery-editor', { id: scanId, tab: destination.tab });
				}
			};
		}

		case 'ReportBug':
			return {
				label: support_reportBug(),
				icon: createIconComponent('bug'),
				run: () => window.open(BUG_REPORT_URL, '_blank', 'noopener,noreferrer')
			};

		case 'FdLimitGuide':
			return {
				label: discovery_fixRaiseFdLimitGuide(),
				icon: createIconComponent('book-open'),
				run: () => window.open(FD_LIMIT_GUIDE, '_blank', 'noopener,noreferrer')
			};

		case 'DaemonConfigGuide':
			return {
				label: discovery_fixDaemonConfigGuide(),
				icon: createIconComponent('book-open'),
				run: () => window.open(DAEMON_CONFIGURATION_GUIDE, '_blank', 'noopener,noreferrer')
			};

		case 'CredentialFix':
			// Any known id opens that credential's editor. Every credential on this row needs the
			// same thing done to it, so landing on the first is a head start, and the row's chips
			// reach the others directly. Only a row with no id at all (written before ids were
			// carried, or posted by a daemon that predates them) goes to the list.
			return {
				label: destination.label(),
				icon: createIconComponent('key-round'),
				run: () => openCredential(credentialId, destination.tab)
			};

		case 'OpenCredential':
			return openCredentialAction(credentialId, run);

		case 'OpenPort':
			return openPortAction(entry);
	}
}

/** Opens the row's credential, or the credentials list when no id was recorded. */
function openCredentialAction(
	credentialId: string | undefined,
	run: WarningRunContext
): WarningAction {
	return {
		label: discovery_fixOpenCredential(),
		icon: createIconComponent('key-round'),
		run: () => {
			if (!credentialId) {
				openCredential(undefined, 'details');
				return;
			}
			// The credential itself where it has loaded, so the editor opens on the id alone
			// rather than waiting for the credentials tab's own query to settle.
			navigateToEntity('Credential', credentialId, run.credentialOf(credentialId));
		}
	};
}

/**
 * Opens the port a connected-device row names, where the person updates or removes the device
 * they set: the port itself when the row names one, the switch's interfaces when it names several
 * ports on one switch, and the Hosts list filtered to the switches when it names several.
 */
function openPortAction(entry: WarningEntry): WarningAction | null {
	const ports = connectedDevicePortsOf(entry);
	const switches = [...new Set(ports.map((p) => p.hostId))];
	if (switches.length === 0) return null;
	const icon = entities.getIconComponent('Interface');
	const [only] = ports;
	if (ports.length === 1 && only.interfaceId) {
		const interfaceId = only.interfaceId;
		return {
			label: discovery_fixOpenPort(),
			icon,
			run: () =>
				navigateToEntity(
					'Interface',
					interfaceId,
					{ id: interfaceId, host_id: only.hostId },
					{ parentData: { id: only.hostId } }
				)
		};
	}
	if (switches.length === 1) {
		return {
			label: discovery_fixOpenPorts(),
			icon,
			run: () => {
				window.location.hash = 'hosts';
				openModal('host-editor', { id: switches[0], tab: 'interfaces' });
			}
		};
	}
	return {
		label: discovery_fixOpenPorts(),
		icon,
		run: () => {
			const ids = new URLSearchParams();
			for (const id of switches) ids.append('ids', id);
			openTab('hosts', ids);
			closeModal();
		}
	};
}

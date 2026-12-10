import type { components } from '#lib/api/schema';
import warningCodes from '#lib/data/warning-codes.json';
import {
	closeModal,
	navigateToEntity,
	openModal,
	openModalOnTab,
	showTab
} from '#lib/shared/stores/modal-registry.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import {
	credentialIntegrations,
	discoveryTerminalReasons,
	issueActions,
	type IssueOverridesMetadata
} from '#lib/shared/stores/metadata.ts';
import { metaNameWith } from '#lib/i18n/metadata.ts';
import { openCredentialCreate } from '#lib/features/credentials/utils/prefill.ts';
import type { IconComponent } from '#lib/shared/utils/types.ts';
import { credentialIdsOf, type DiscoveryWarningCode, type WarningEntry } from './warnings';
import type { CredentialLookup } from './snmpCheck';
import type { DiscoveryUpdatePayload } from '../types/api';

type CredentialIntegration = components['schemas']['CredentialIntegration'];
type IssueFix = components['schemas']['IssueFix'];
type IssueActionType = components['schemas']['IssueAction']['type'];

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
	/**
	 * Opens the bug report dialog for this run, which shows the command for the daemon's log. A view
	 * that mounts no dialog leaves it unset and offers no report button.
	 */
	reportBug?: () => void;
}

/** Credential editor tab ids (`CredentialEditModal.svelte`). */
type CredentialTab = 'details' | 'credential' | 'assignments';

/**
 * What clears a warning code's Issue, from the server (`warning-codes.json` metadata
 * `issue_fix`), which the Issues row and the Issue email name too. `undefined` for a code with no
 * fix in Scanopy.
 */
function fixOf(code: DiscoveryWarningCode): IssueFix | undefined {
	const metadata = warningCodes.find((c) => c.id === code)?.metadata as
		IssueOverridesMetadata | undefined;
	return metadata?.issue_fix;
}

/** Whether a code is filed with a fix. For the coverage test. */
export function hasDestination(code: DiscoveryWarningCode): boolean {
	return fixOf(code) !== undefined;
}

/** An action's button label, with the integration filled where its name carries one. */
function actionLabel(type: IssueActionType, params: Record<string, string> = {}): string {
	return metaNameWith('issue_actions', type, params, issueActions.getItem(type)?.name ?? type);
}

function openExternal(url: string) {
	window.open(url, '_blank', 'noopener,noreferrer');
}

/** Opens a credential's editor on `tab`, or the credentials list when no id was recorded. */
function openCredential(credentialId: string | undefined, tab: CredentialTab) {
	if (!credentialId) {
		window.location.hash = 'credentials';
		closeModal();
		return;
	}
	openModalOnTab('credentials', 'credential-editor', { id: credentialId, tab });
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

/** The credential tab each credential fix changes: a target on Assignments, the rest on Credential. */
const CREDENTIAL_TABS: Partial<Record<IssueActionType, CredentialTab>> = {
	ChangeCredentialTarget: 'assignments',
	AssignCredentialTargets: 'assignments',
	CheckCredentialTarget: 'assignments',
	CheckCredentialAddress: 'credential',
	CheckCredentialPort: 'credential',
	UpdateCredentialSecret: 'credential',
	ReenterCredential: 'credential',
	SetCredentialDaemonOs: 'credential',
	ChooseSshLogin: 'credential',
	CheckSnmpCredential: 'credential'
};

/** The scan editor tab each scan-setting fix changes. */
const SCAN_TABS: Partial<Record<IssueActionType, string>> = {
	RaiseMaxDuration: 'performance',
	LowerArpCutoff: 'performance',
	AddSubnetToScan: 'targets',
	NarrowScan: 'targets',
	RemoveSubnetFromScan: 'targets'
};

/**
 * Where a row hands off to, when Scanopy owns the fix: its code's fix from the server, built with
 * the ids its warnings carry. The label is the fix's action, as the Issues row names it.
 *
 * A row without a fix renders no button rather than a dead one, and so does a fix whose ids are
 * gone (a deleted range, a rescan with no scan to open). A code with no fix whose warnings carry
 * an `integration` (one a newer daemon sends, `Unknown` here) still opens its credential. A fix
 * that opens the run is no button here: the report is that run.
 */
export function actionFor(entry: WarningEntry, run: WarningRunContext): WarningAction | null {
	const fix = fixOf(entry.code);
	const [credentialId] = credentialIdsOf(entry);
	if (!fix) {
		return entry.warnings.some((w) => 'integration' in w)
			? openCredentialAction(credentialId, run)
			: null;
	}
	const type = fix.action.type;
	const icon = issueActions.getIconComponent(type);
	const label = actionLabel(type);

	const credentialTab = CREDENTIAL_TABS[type];
	if (credentialTab) {
		// Any known id opens that credential's editor. Every credential on this row needs the same
		// thing done to it, so landing on the first is a head start, and the row's chips reach the
		// others directly. Only a row with no id at all goes to the list.
		return { label, icon, run: () => openCredential(credentialId, credentialTab) };
	}
	const scanTab = SCAN_TABS[type];
	if (scanTab) {
		// A rescan's discovery is gone by now, so it has no settings to open.
		const scanId = run.scanId;
		if (!scanId) return null;
		return {
			label,
			icon,
			run: () => openModalOnTab('discovery-scans', 'discovery-editor', { id: scanId, tab: scanTab })
		};
	}

	switch (type) {
		case 'UpgradeDaemon':
			// The daemon to upgrade is the one that ran this scan, so the id comes off the run rather
			// than the warning, which would let the two disagree.
			return {
				label,
				icon,
				run: () => openModalOnTab('daemons', 'upgrade-daemon', { id: run.daemonId })
			};

		case 'ResolveAssumedRange': {
			// A range deleted since the scan has nothing left to resolve.
			const subnetIds = entry.warnings.flatMap((w) =>
				'subnet_id' in w && w.subnet_id ? [w.subnet_id] : []
			);
			if (subnetIds.length === 0) return null;
			return {
				label,
				icon,
				run: () => {
					showTab('subnets');
					// One range resolves in place; several is a trip to the list, because the four-way
					// choice is made per subnet. Opening the resolve modal replaces this one; the list
					// needs this one closed.
					if (subnetIds.length === 1) openModal('provisional-range', { id: subnetIds[0] });
					else closeModal();
				}
			};
		}

		case 'ResolveUnconfirmedHost': {
			const hostIds = entry.warnings.flatMap((w) =>
				w.code === 'UnconfirmedHostInferred' && w.host_id ? [w.host_id] : []
			);
			if (hostIds.length === 0) return null;
			return {
				label,
				icon,
				run: () => {
					showTab('hosts');
					if (hostIds.length === 1) openModal('unconfirmed-host', { id: hostIds[0] });
					else closeModal();
				}
			};
		}

		case 'MergeDuplicateHosts': {
			// Neighbours naming the same set are one group of records to merge. One group merges in
			// place; several is the list, filtered to those records, since the merge takes one pair
			// at a time.
			const groups = duplicateGroupsOf(entry);
			if (groups.length === 0) return null;
			return {
				label,
				icon,
				run: () => {
					if (groups.length === 1) {
						// The first candidate is the oldest record, so it is the one kept.
						const [destination, other] = groups[0];
						openModalOnTab('hosts', 'host-merge', { id: other, subEntityId: destination });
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
			return {
				label: actionLabel(type, { integration: credentialIntegrations.getName(integration) }),
				icon: credentialIntegrations.getIconComponent(integration),
				run: () => openCredentialCreate(integration, { hostIds, siteIds: [run.siteId] })
			};
		}

		case 'InstallDaemonOnHypervisor':
		case 'InstallDaemonOnBridge':
		case 'InstallDaemonOnHost':
		case 'InstallDaemonOnSubnet':
			return {
				label,
				icon,
				run: () => {
					window.location.hash = 'daemons';
					openModal('create-daemon');
				}
			};

		case 'ReportBug':
			return reportBugAction(run);

		case 'RaiseFdLimit':
		case 'OpenDaemonConfigGuide': {
			const docs = fix.docs_url;
			return docs ? { label, icon, run: () => openExternal(docs) } : null;
		}

		case 'OpenCredential':
			return openCredentialAction(credentialId, run);

		case 'OpenConnectedPort':
			return openPortAction(entry, label, icon);

		default:
			return null;
	}
}

/** Opens the bug report dialog over the run. None when the view mounts no dialog. */
function reportBugAction(run: WarningRunContext): WarningAction | null {
	const reportBug = run.reportBug;
	if (!reportBug) return null;
	return {
		label: actionLabel('ReportBug'),
		icon: issueActions.getIconComponent('ReportBug'),
		run: reportBug
	};
}

/**
 * The action under a failed run's outcome: Report a bug, for a reason whose fix is a report
 * (`discovery-terminal-reasons.json` metadata `issue_fix`). The reason's other fixes act on the
 * scan or the daemon, which the Issue offers.
 */
export function outcomeActionFor(
	reason: DiscoveryUpdatePayload['reason'],
	run: WarningRunContext
): WarningAction | null {
	if (!reason) return null;
	const fix = discoveryTerminalReasons.getMetadata(reason).issue_fix;
	return fix?.action.type === 'ReportBug' ? reportBugAction(run) : null;
}

/** Opens the row's credential, or the credentials list when no id was recorded. */
function openCredentialAction(
	credentialId: string | undefined,
	run: WarningRunContext
): WarningAction {
	return {
		label: actionLabel('OpenCredential'),
		icon: issueActions.getIconComponent('OpenCredential'),
		run: () => {
			if (!credentialId) {
				openCredential(undefined, 'details');
				return;
			}
			// The credential itself where it has loaded, so the editor opens on the id alone rather
			// than waiting for the credentials tab's own query to settle.
			navigateToEntity('Credential', credentialId, run.credentialOf(credentialId));
		}
	};
}

/**
 * Opens the port a connected-device row names, where the person updates or removes the device
 * they set: the port itself when the row names one, the switch's interfaces when it names several
 * ports on one switch, and the Hosts list filtered to the switches when it names several.
 */
function openPortAction(
	entry: WarningEntry,
	label: string,
	icon: IconComponent
): WarningAction | null {
	const ports = connectedDevicePortsOf(entry);
	const switches = [...new Set(ports.map((p) => p.hostId))];
	if (switches.length === 0) return null;
	const [only] = ports;
	if (ports.length === 1 && only.interfaceId) {
		const interfaceId = only.interfaceId;
		return {
			label,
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
			label,
			icon,
			run: () => openModalOnTab('hosts', 'host-editor', { id: switches[0], tab: 'interfaces' })
		};
	}
	return {
		label,
		icon,
		run: () => {
			const ids = new URLSearchParams();
			for (const id of switches) ids.append('ids', id);
			openTab('hosts', ids);
			closeModal();
		}
	};
}

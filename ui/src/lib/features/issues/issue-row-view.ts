import type { EntityDiscriminants } from '#lib/api/entities.ts';
import { hostDisplayName } from '#lib/features/hosts/host-display-name.ts';
import type { Daemon } from '#lib/features/daemons/types/base.ts';
import {
	buildWarningReport,
	credentialIdsOf,
	hostIdsOf,
	integrationWithoutCredentialSentence,
	integrationWithoutCredentialTitle,
	remedyOf
} from '#lib/features/discovery/utils/warnings.ts';
import { actionFor } from '#lib/features/discovery/utils/warningActions.ts';
import type { CredentialLookup } from '#lib/features/discovery/utils/snmpCheck.ts';
import {
	openCredentialCreate,
	openCredentialReassign
} from '#lib/features/credentials/utils/prefill.ts';
import { navigateToEntity, openModal, openModalOnTab } from '#lib/shared/stores/modal-registry.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import {
	credentialIntegrations,
	daemonHealths,
	discoveryTerminalReasons,
	issueActions,
	issueTypes
} from '#lib/shared/stores/metadata.ts';
import { LICENSE_PORTAL_URL } from '#lib/shared/utils/site-links.ts';
import { formatLongDate } from '#lib/shared/utils/formatting.ts';
import { metaNameWith } from '#lib/i18n/metadata.ts';
import { VERSION } from '#lib/version.ts';
import {
	common_openScanThatFoundIt,
	common_releaseNotes,
	common_troubleshoot,
	issues_emailError,
	issues_extendTrial,
	issues_licenseInstanceCounts,
	issues_airGappedKeyEnds,
	issues_licenseRanOut,
	issues_licenseRunsOut,
	issues_serverLastCheckIn,
	issues_serverLastCheckInIp,
	issues_serverLastCheckInVersion,
	issues_serverLastCheckInVersionIp,
	issues_nextRunFull,
	issues_publicUrlPointsAt,
	issues_readGuide,
	issues_securitySoftwareGuide,
	issues_seeTheError,
	issues_splitScansGuide,
	issues_trialEndsOn,
	issues_unansweredOnDaemonHost,
	issues_unansweredOnDaemonHostWithHosts,
	issues_unconfirmedHostsDescription,
	issues_unconfirmedSubnetsDescription,
	issues_upgradeAvailableVersions,
	issues_renewsOn,
	issues_supportEndsOn
} from '#lib/paraglide/messages.js';
import { issueFixOf, issueTitleOf, type Issue, type IssueAction } from './issue-list';

/** A button on a row: its label, and what it does. */
export interface IssueRowButton {
	label: string;
	run: () => void;
	/** The link opens a run in Scanopy rather than a docs page. */
	opensRun?: boolean;
}

/** The loaded entities a row names or opens. */
export interface IssueLookups {
	daemon: (id: string) => Daemon | undefined;
	host: (
		id: string
	) => (Record<string, unknown> & Parameters<typeof hostDisplayName>[0]) | undefined;
	site: (id: string) => Record<string, unknown> | undefined;
	credential: CredentialLookup;
	scan: (id: string) => object | undefined;
}

/**
 * One chip beside a row's title: an entity the Issue is about, which the title doesn't name. A
 * chip names exactly one entity, so an Issue about several has one chip each. Its own tooltip
 * and click open that entity.
 */
export interface IssueSubject {
	type: EntityDiscriminants;
	id: string;
	label: string;
	data: object | undefined;
}

/** What an Issues list row says and does. */
export interface IssueRowView {
	title: string;
	/** What is wrong. */
	sentence: string;
	subjects: IssueSubject[];
	fix: IssueRowButton;
	/** A second action beside the fix that also clears the Issue: extending the trial. */
	alternative?: IssueRowButton;
	/** A second link beside the fix: the docs section for a fix the button can't make, or a failed run's error. */
	guide?: IssueRowButton;
}

/** What a row reads and calls besides its Issue. */
export interface IssueRowContext {
	lookups: IssueLookups;
	/** Opens the connection help for one daemon. */
	onTroubleshoot: (daemonId: string) => void;
	/** Opens the check-in help for the org's self-hosted server. */
	onTroubleshootServer: () => void;
	/** Starts a run of each of these scans. */
	onRetryScans: (scanIds: string[]) => void;
	/** Opens the payment method dialog. */
	onAddPaymentMethod: () => void;
	/** Takes the org's one self-serve 7-day trial extension. Absent when the org or user can't. */
	onExtendTrial?: () => void;
	/** This server is Scanopy Cloud, where the license fixes happen in Settings. */
	cloud: boolean;
}

/** Opens `tab`, and `modal` over it. A modal for one entity clears the tab's list narrowing first. */
function go(tab: string, modal?: string, opts?: Parameters<typeof openModal>[1]) {
	if (modal && opts?.id) {
		openModalOnTab(tab, modal, opts);
		return;
	}
	window.location.hash = tab;
	if (modal) openModal(modal, opts);
}

function openExternal(url: string) {
	window.open(url, '_blank', 'noopener,noreferrer');
}

/** Opens a run's detail on the History tab, or the tab when there is no run. */
function openRun(runId: string | undefined): () => void {
	return () =>
		go('discovery-history', runId ? 'discovery-history-detail' : undefined, { id: runId });
}

/** A chip for each of `ids` that resolves. The row truncates them for display. */
function allOf(
	type: EntityDiscriminants,
	ids: string[],
	resolve: (id: string) => { label: string; data: object | undefined } | undefined
): IssueSubject[] {
	return ids.flatMap((id) => {
		const resolved = resolve(id);
		return resolved ? [{ type, id, ...resolved }] : [];
	});
}

/**
 * Opens a list filtered to the Inferred source on one site, which is exactly that site's
 * unconfirmed rows.
 */
function reviewInferred(tab: string, siteId: string | undefined) {
	return () =>
		openTab(
			tab,
			new URLSearchParams(
				siteId ? { sources: 'Inferred', site_ids: siteId } : { sources: 'Inferred' }
			)
		);
}

/** Opens the scans list filtered to one daemon's scans. */
function daemonScans(daemonId: string | undefined) {
	return () =>
		openTab(
			'discovery-scans',
			new URLSearchParams(daemonId ? { daemon_ids: daemonId } : undefined)
		);
}

/** The text a daemon sent, which often ends without a full stop, as a sentence. */
function asSentence(text: string): string {
	return /[.!?]$/.test(text) ? text : `${text}.`;
}

/** What the row says about the Issue: its title, what is wrong, and the entities it names. */
interface IssueContent {
	title: string;
	sentence: string;
	subjects: IssueSubject[];
}

function contentOf(item: Issue, lookups: IssueLookups): IssueContent {
	const hostSubjects = (ids: string[]) =>
		allOf('Host', ids, (id) => {
			const host = lookups.host(id);
			return host ? { label: hostDisplayName(host), data: host } : undefined;
		});
	const credentialSubjects = (ids: string[]) =>
		allOf('Credential', ids, (id) => {
			const credential = lookups.credential(id);
			return credential ? { label: credential.name, data: credential } : undefined;
		});
	const daemonSubject = (id: string, name: string): IssueSubject => ({
		type: 'Daemon',
		id,
		label: name,
		data: lookups.daemon(id)
	});

	const title = issueTitleOf(item.type, item.type === 'DaemonHealth' ? item.health : null);
	const sentence = issueTypes.getDescription(item.type);
	const plain = (extra?: string): IssueContent => ({
		title,
		sentence: extra ? `${sentence} ${extra}` : sentence,
		subjects: []
	});
	switch (item.type) {
		case 'DaemonHealth':
			return {
				title,
				sentence: item.sunset
					? `${daemonHealths.getDescription(item.health)} ${issues_supportEndsOn({ date: formatLongDate(item.sunset) })}`
					: daemonHealths.getDescription(item.health),
				subjects: [daemonSubject(item.daemon_id, item.name)]
			};
		case 'UncoveredIntegration':
			return {
				title: integrationWithoutCredentialTitle(item.integration),
				sentence: integrationWithoutCredentialSentence(item.integration, item.host_ids.length),
				subjects: hostSubjects(item.host_ids)
			};
		case 'TargetlessCredential':
			// The title stays generic; the chip names the credential, once.
			return {
				title,
				sentence,
				subjects: [
					{
						type: 'Credential',
						id: item.credential_id,
						label: item.name,
						data: lookups.credential(item.credential_id)
					}
				]
			};
		case 'CredentialUnansweredOnDaemonHost': {
			const { credential_id: id, name, integration, daemon_host_ids, host_ids } = item;
			const daemonHosts = hostSubjects(daemon_host_ids);
			const params = {
				name,
				integration: credentialIntegrations.getName(integration),
				daemonHost: daemonHosts.map((h) => h.label).join(', '),
				count: host_ids.length
			};
			return {
				title,
				sentence: host_ids.length
					? issues_unansweredOnDaemonHostWithHosts(params)
					: issues_unansweredOnDaemonHost(params),
				subjects: [
					{ type: 'Credential', id, label: name, data: lookups.credential(id) },
					...daemonHosts
				]
			};
		}
		case 'SiteWithoutDaemon':
			return {
				title,
				sentence,
				subjects: [
					{ type: 'Site', id: item.site_id, label: item.name, data: lookups.site(item.site_id) }
				]
			};
		case 'RunWarnings': {
			const report = warningReportOf(item, lookups);
			// The credentials and hosts the warning is about. A scan-level warning names
			// neither, and then the chip is the daemon whose scan it was.
			const named = report
				? [...credentialSubjects(credentialIdsOf(report)), ...hostSubjects(hostIdsOf(report))]
				: [];
			return {
				title: report?.title ?? title,
				sentence: report?.details[0]?.sentence ?? report?.devices[0]?.sentence ?? sentence,
				subjects: named.length > 0 ? named : [daemonSubject(item.daemon_id, item.daemon_name)]
			};
		}
		case 'FailedScans': {
			// Newest run first.
			const newest = item.scans[0];
			return {
				title,
				// What ended the run, the newest run's error, that it drew no links, and whether a full
				// scan runs full again.
				sentence: [
					discoveryTerminalReasons.getDescription(item.reason),
					...(newest?.error ? [asSentence(newest.error)] : []),
					sentence,
					...(item.scans.some((s) => s.next_run_full) ? [issues_nextRunFull()] : [])
				].join(' '),
				subjects: [
					...item.scans.map((s) => ({
						type: 'Discovery' as const,
						id: s.scan_id,
						label: s.name,
						data: lookups.scan(s.scan_id)
					})),
					daemonSubject(item.daemon_id, item.daemon_name)
				]
			};
		}
		case 'UnconfirmedHosts':
			return {
				title,
				sentence: issues_unconfirmedHostsDescription({ count: item.count }),
				subjects: []
			};
		case 'UnconfirmedSubnets':
			return {
				title,
				sentence: issues_unconfirmedSubnetsDescription({ count: item.count }),
				subjects: []
			};
		case 'TrialEndingWithoutPayment':
			return plain(issues_trialEndsOn({ date: formatLongDate(item.trial_end) }));
		case 'MissingPaymentMethod':
			return plain(issues_renewsOn({ date: formatLongDate(item.renews_at) }));
		case 'BillingPastDue':
		case 'DefaultDatabasePassword':
		case 'InsecureSessionCookies':
		case 'ClientIpSourceNotSet':
			return plain();
		case 'LicenseExpiring': {
			const dates = {
				date: formatLongDate(item.expires_at, 'UTC'),
				lockout: formatLongDate(item.lockout_at, 'UTC')
			};
			return plain(
				new Date(item.expires_at) <= new Date()
					? issues_licenseRanOut(dates)
					: issues_licenseRunsOut(dates)
			);
		}
		case 'LicenseInstanceLimit':
			return plain(issues_licenseInstanceCounts({ active: item.active, limit: item.limit }));
		case 'LicenseServerSilent': {
			const date = formatLongDate(item.last_check_in_at);
			const lockout = formatLongDate(item.lockout_at, 'UTC');
			const version = item.server_version;
			const ip = item.last_seen_ip;
			if (version && ip)
				return plain(issues_serverLastCheckInVersionIp({ date, version, ip, lockout }));
			if (version) return plain(issues_serverLastCheckInVersion({ date, version, lockout }));
			if (ip) return plain(issues_serverLastCheckInIp({ date, ip, lockout }));
			return plain(issues_serverLastCheckIn({ date, lockout }));
		}
		case 'AirGappedKeyExpiring':
			return plain(issues_airGappedKeyEnds({ date: formatLongDate(item.valid_through, 'UTC') }));
		// The versions say all the description does, so they replace it.
		case 'LicensedServerOutdated':
			return {
				title,
				sentence: issues_upgradeAvailableVersions({
					latest: item.version,
					current: item.server_version
				}),
				subjects: []
			};
		case 'UpgradeAvailable':
			return {
				title,
				sentence: issues_upgradeAvailableVersions({ latest: item.version, current: VERSION }),
				subjects: []
			};
		case 'EmailDeliveryFailing':
			return plain(item.error ? issues_emailError({ error: asSentence(item.error) }) : undefined);
		case 'PublicUrlNotSet':
			return plain(issues_publicUrlPointsAt({ url: item.public_url }));
		default: {
			const _exhaustive: never = item;
			return _exhaustive;
		}
	}
}

/** The first entry of a RunWarnings Issue's warning report, which its row shows. */
function warningReportOf(item: Extract<Issue, { type: 'RunWarnings' }>, lookups: IssueLookups) {
	return buildWarningReport(
		item.warnings,
		(type, id) => (type === 'Credential' ? lookups.credential(id)?.name : undefined),
		{ name: item.daemon_name, os: lookups.daemon(item.daemon_id)?.os },
		lookups.credential
	)[0]?.entries[0];
}

/** The daemon an Issue is about, if it names one. */
function daemonIdOf(item: Issue): string | undefined {
	return 'daemon_id' in item ? item.daemon_id : undefined;
}

/** The site an Issue is about, if it names exactly one. */
function siteIdOf(item: Issue): string | undefined {
	return 'site_id' in item ? item.site_id : undefined;
}

/** The credential an Issue is about, if it names one. */
function credentialIdOf(item: Issue): string | undefined {
	return 'credential_id' in item ? item.credential_id : undefined;
}

/** The newest failed run's scan and run, for an Issue about failed scans. */
function newestFailedScan(item: Issue) {
	return item.type === 'FailedScans' ? item.scans[0] : undefined;
}

/**
 * What the fix button does for `action` on the row for `item`. The action is the type's,
 * the daemon status's or the terminal reason's ([`issueFixOf`]); the item carries the ids it
 * opens. Exhaustive over `IssueAction`, so a new backend action fails the type check until it is
 * handled here.
 */
export function issueActionRun(action: IssueAction, item: Issue, ctx: IssueRowContext): () => void {
	const daemonId = daemonIdOf(item);
	switch (action.type) {
		case 'OpenDaemon':
			return daemonId
				? () => navigateToEntity('Daemon', daemonId, ctx.lookups.daemon(daemonId))
				: () => go('daemons');
		case 'TroubleshootConnection':
			return daemonId ? () => ctx.onTroubleshoot(daemonId) : () => go('daemons');
		case 'TroubleshootLicenseCheckIn':
			return ctx.onTroubleshootServer;
		case 'UpgradeDaemon':
		case 'UpgradeDaemonBeforeSunset':
			return () => go('daemons', daemonId ? 'upgrade-daemon' : undefined, { id: daemonId });
		case 'WakeDaemon':
			return daemonScans(daemonId);
		case 'InstallDaemonOnSite': {
			const siteId = siteIdOf(item);
			return () =>
				go('daemons', 'create-daemon', siteId ? { prefill: { sites: siteId } } : undefined);
		}
		case 'CreateCredential':
			return item.type === 'UncoveredIntegration'
				? () =>
						openCredentialCreate(item.integration, {
							hostIds: item.host_ids,
							siteIds: item.site_ids
						})
				: () => go('credentials', 'credential-editor');
		case 'AssignCredentialTargets': {
			const id = credentialIdOf(item);
			return () => go('credentials', 'credential-editor', id ? { id, tab: 'assignments' } : {});
		}
		case 'ReassignCredential':
			return item.type === 'CredentialUnansweredOnDaemonHost'
				? () =>
						openCredentialReassign(
							item.credential_id,
							item.integration,
							{ hostIds: item.host_ids, siteIds: item.site_ids },
							item.daemon_host_ids
						)
				: () => go('credentials');
		case 'FixWarning': {
			const runId = item.type === 'RunWarnings' ? item.discovery_id : undefined;
			return openRun(runId);
		}
		case 'RetryScan':
			return item.type === 'FailedScans'
				? () => ctx.onRetryScans(item.scans.map((s) => s.scan_id))
				: () => go('discovery-scans');
		case 'RescheduleScan':
			return () =>
				go('discovery-scans', 'discovery-editor', {
					id: newestFailedScan(item)?.scan_id,
					tab: 'schedule'
				});
		case 'RaiseMaxDuration':
			return () =>
				go('discovery-scans', 'discovery-editor', {
					id: newestFailedScan(item)?.scan_id,
					tab: 'performance'
				});
		case 'ReviewUnconfirmedHosts':
			return reviewInferred('hosts', siteIdOf(item));
		case 'ReviewUnconfirmedSubnets':
			return reviewInferred('subnets', siteIdOf(item));
		case 'AddPaymentMethod':
			return ctx.onAddPaymentMethod;
		case 'OpenBilling':
			return () => openModal('settings', { tab: 'billing' });
		case 'RenewLicense':
		case 'ManageLicenseServers':
		case 'DownloadLicenseKey':
			// The keys and their servers are managed under Settings > License on Scanopy Cloud, and
			// from a self-hosted server on the Cloud portal.
			return ctx.cloud
				? () => openModal('settings', { tab: 'license' })
				: () => openExternal(LICENSE_PORTAL_URL);
		// The upgrade guide is the fix; the row has no button that upgrades the server.
		case 'UpgradeServer':
		// The row lists the variables; the button opens the section that explains them.
		case 'SetServerEnv': {
			const docs = issueFixOf(item).docs_url;
			return docs ? () => openExternal(docs) : () => {};
		}
		default: {
			const _exhaustive: never = action;
			return _exhaustive;
		}
	}
}

/**
 * The fix button's label: the action's name, with the Issue's integration filled into the slot a
 * name carries (`Create {integration} credential`).
 */
export function issueActionLabel(action: IssueAction, item: Issue): string {
	const params =
		'integration' in item ? { integration: credentialIntegrations.getName(item.integration) } : {};
	return metaNameWith('issue_actions', action.type, params, issueActions.getName(action.type));
}

/** The docs link's label: what the section teaches, where the row names it. */
function guideLabel(action: IssueAction, item: Issue): string {
	// A daemon that never connected can't report why; security software blocking it is the cause
	// the docs single out.
	if (item.type === 'DaemonHealth' && item.health === 'awaiting_connection')
		return issues_securitySoftwareGuide();
	// The section teaches splitting a scan that runs too long across daemons.
	if (action.type === 'RaiseMaxDuration') return issues_splitScansGuide();
	return issues_readGuide();
}

/** What the row for `item` says and does. */
export function issueRowView(item: Issue, ctx: IssueRowContext): IssueRowView {
	const { title, sentence, subjects } = contentOf(item, ctx.lookups);
	const { action, docs_url: docsUrl } = issueFixOf(item);
	let fix: IssueRowButton = {
		label: issueActionLabel(action, item),
		run: issueActionRun(action, item, ctx)
	};

	// A run warning's fix is its code's, from the per-code table the run report uses. Without a
	// fix in Scanopy, the run's report is the destination: for a device-side problem it holds the
	// commands to check the device with.
	if (action.type === 'FixWarning' && item.type === 'RunWarnings') {
		const report = warningReportOf(item, ctx.lookups);
		const warningAction = report
			? actionFor(report, {
					daemonId: item.daemon_id,
					siteId: item.site_id,
					scanId: item.scan_id ?? null,
					credentialOf: ctx.lookups.credential
				})
			: null;
		fix = warningAction
			? { label: warningAction.label, run: warningAction.run }
			: {
					label:
						remedyOf(item.code) === 'CheckTheDevice'
							? common_troubleshoot()
							: common_openScanThatFoundIt(),
					run: fix.run
				};
	}

	// The button opens the docs itself for these, so a second link would repeat it. An upgrade
	// links its release's notes instead.
	const fixOpensDocs = action.type === 'UpgradeServer' || action.type === 'SetServerEnv';
	// A scan run again clears only once it finishes, so the failed run's error sits beside the
	// button for a cause that is still there.
	const guide: IssueRowButton | undefined =
		item.type === 'UpgradeAvailable' || item.type === 'LicensedServerOutdated'
			? { label: common_releaseNotes(), run: () => openExternal(item.release_notes_url) }
			: item.type === 'FailedScans' && action.type === 'RetryScan'
				? { label: issues_seeTheError(), run: openRun(item.scans[0]?.run_id), opensRun: true }
				: docsUrl && !fixOpensDocs
					? { label: guideLabel(action, item), run: () => openExternal(docsUrl) }
					: undefined;

	return {
		title,
		sentence,
		subjects,
		fix,
		alternative:
			item.type === 'TrialEndingWithoutPayment' && ctx.onExtendTrial
				? { label: issues_extendTrial(), run: ctx.onExtendTrial }
				: undefined,
		guide
	};
}

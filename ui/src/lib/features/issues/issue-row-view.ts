import type { EntityDiscriminants } from '#lib/api/entities.ts';
import type { Daemon } from '#lib/features/daemons/types/base.ts';
import type { CredentialLookup } from '#lib/features/discovery/utils/snmpCheck.ts';
import { followAppPath } from '#lib/shared/stores/url-state.ts';
import { issueActions } from '#lib/shared/stores/metadata.ts';
import { metaNameWith } from '#lib/i18n/metadata.ts';
import {
	common_releaseNotes,
	issues_extendTrial,
	issues_readGuide,
	issues_securitySoftwareGuide,
	issues_seeTheError,
	issues_splitScansGuide
} from '#lib/paraglide/messages.js';
import {
	issueFixOf,
	issueNameOf,
	issueParamValues,
	issueSentenceOf,
	type Issue,
	type IssueAction,
	type IssueEntry,
	type IssueFixTarget
} from './issue-list';

/** A button on a row: its label, and what it does. */
export interface IssueRowButton {
	label: string;
	run: () => void;
	/** The link opens a run in Scanopy rather than a docs page. */
	opensRun?: boolean;
}

/** The loaded entities a row names or opens. */
export interface IssueLookups {
	daemon: (id: string) => Daemon |	host: (id: string) => Record<string, unknown> | undefined;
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
	/** Takes the org's one self-serve 7-day trial extension. Absent when the org or user can't. */
	onExtendTrial?: () => void;
}

function openExternal(url: string) {
	window.open(url, '_blank', 'noopener,noreferrer');
}

/**
 * Follows where an Issue's fix happens, the place its email links to as well: a path in the app,
 * from the Issues tab, or a page outside it.
 */
export function followFixTarget(target: IssueFixTarget): void {
	if (target.type === 'App') followAppPath(target.url, { source: 'issues' });
	else openExternal(target.url);
}

/** The loaded entity a chip's tooltip shows. */
function dataOf(type: EntityDiscriminants, id: string, lookups: IssueLookups): object | undefined {
	switch (type) {
		case 'Daemon':
			return lookups.daemon(id);
		case 'Host':
			return lookups.host(id);
		case 'Site':
			return lookups.site(id);
		case 'Credential':
			return lookups.credential(id);
		case 'Discovery':
			return lookups.scan(id);
		default:
			return undefined;
	}
}

/** The entities the row names beside its title, each a chip: the ones the Issue emails name. */
function subjectsOf(entry: IssueEntry, lookups: IssueLookups): IssueSubject[] {
	return entry.subjects.map((s) => ({
		type: s.entity,
		id: s.id,
		label: s.label,
		data: dataOf(s.entity, s.id, lookups)
	}));
}


/**
 * The fix button's label: the action's name, with the Issue's integration filled into the slot a
 * name carries (`Create {integration} credential`). The email fills it the same way
 * (`Issue::fix_label`).
 */
export function issueActionLabel(action: IssueAction, entry: IssueEntry): string {
	const fallback = issueActions.getItem(action.type)?.name ?? action.type;
	return metaNameWith('issue_actions', action.type, issueParamValues(entry.title_params), fallback);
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

/** What the row for `entry` says and does. */
export function issueRowView(entry: IssueEntry, ctx: IssueRowContext): IssueRowView {
	const item = entry.item;
	const { action, docs_url: docsUrl } = issueFixOf(item);
	const target = entry.fix_target;

	// A fix that opens the docs itself needs no second link to them. An upgrade links its
	// release's notes instead. A scan run again clears only once it finishes, so the failed run's
	// error sits beside the button for a cause that is still there.
	const fixOpensDocs = target.type === 'External' && target.url === docsUrl;
	const newestRun = item.type === 'FailedScans' ? item.scans[0]?.run_id : undefined;
	const guide: IssueRowButton | undefined =
		item.type === 'UpgradeAvailable'
			? { label: common_releaseNotes(), run: () => openExternal(item.release_notes_url) }
			: item.type === 'FailedScans' && action.type === 'RetryScan' && newestRun
				? {
						label: issues_seeTheError(),
						run: () =>
							followAppPath(`?modal=discovery-history-detail&id=${newestRun}#discovery-history`),
						opensRun: true
					}
				: docsUrl && !fixOpensDocs
					? { label: guideLabel(action, item), run: () => openExternal(docsUrl) }
					: undefined;

	return {
		title: issueNameOf(entry),
		sentence: issueSentenceOf(entry),
		subjects: subjectsOf(entry, ctx.lookups),
		fix: { label: issueActionLabel(action, entry), run: () => followFixTarget(target) },
		alternative:
			item.type === 'TrialEndingWithoutPayment' && ctx.onExtendTrial
				? { label: issues_extendTrial(), run: ctx.onExtendTrial }
				: undefined,
		guide
	};
}

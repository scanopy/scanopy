import type { components } from '#lib/api/schema';
import warningCodes from '#lib/data/warning-codes.json';
import { metaIssueNameWith, metaIssueSentence, metaNameWith } from '#lib/i18n/metadata.ts';
import {
	daemonHealths,
	discoveryTerminalReasons,
	issueDetails,
	issueTypes,
	serverHealths,
	type IssueOverridesMetadata
} from '#lib/shared/stores/metadata.ts';
import { formatLongDate } from '#lib/shared/utils/formatting.ts';

export type Issue = components['schemas']['Issue'];
export type IssueType = components['schemas']['IssueDiscriminants'];
export type IssueKey = components['schemas']['IssueKey'];
export type IssuePriority = components['schemas']['IssuePriority'];
export type IssueAction = components['schemas']['IssueAction'];
export type IssueFix = components['schemas']['IssueFix'];
export type IssueFixTarget = components['schemas']['IssueFixTarget'];
export type IssueParam = components['schemas']['IssueParam'];
export type IssueSentencePart = components['schemas']['IssueSentencePart'];
/** One Issues list row as the server serves it: the Issue, its key and its sites. */
export type IssueEntry = components['schemas']['IssueEntry'];
export type IssueSummary = components['schemas']['IssueSummary'];
export type OpenIssueSummary = components['schemas']['OpenIssueSummary'];
type DaemonHealth = components['schemas']['DaemonHealth'];

/** The value that drives an Issue: the fixture it is listed in, its id there, and its metadata. */
interface IssueDriver {
	fixtureKey: string;
	id: string;
	metadata: IssueOverridesMetadata;
}

function warningCodeDriver(id: string): IssueDriver {
	const metadata = warningCodes.find((c) => c.id === id)?.metadata ?? {};
	return { fixtureKey: 'warning_codes', id, metadata: metadata as IssueOverridesMetadata };
}

/**
 * The value an Issue carries that overrides how its type reads: a daemon's or server's health, a
 * failed scan's terminal reason, a run warning's code, and the IntegrationWithoutCredential code an
 * uncovered integration is named by. The server picks the same (`Issue::driver`).
 */
function issueDriverOf(item: Issue): IssueDriver | undefined {
	switch (item.type) {
		case 'DaemonHealth':
			return {
				fixtureKey: 'daemon_healths',
				id: item.health,
				metadata: daemonHealths.getMetadata(item.health)
			};
		case 'ServerHealth':
			return {
				fixtureKey: 'server_healths',
				id: item.health,
				metadata: serverHealths.getMetadata(item.health)
			};
		case 'FailedScans':
			return {
				fixtureKey: 'discovery_terminal_reasons',
				id: item.reason,
				metadata: discoveryTerminalReasons.getMetadata(item.reason)
			};
		case 'RunWarnings':
			return warningCodeDriver(item.code);
		case 'UncoveredIntegration':
			return warningCodeDriver('IntegrationWithoutCredential');
		default:
			return undefined;
	}
}

/** The category an Issue groups under: its driver's, else its type's. */
export function issueCategoryOf(item: Issue): string {
	return issueDriverOf(item)?.metadata.issue_category ?? issueTypes.getCategory(item.type);
}

/** How urgent an Issue is: its driver's priority, else its type's. */
export function issuePriorityOf(item: Issue): IssuePriority {
	return issueDriverOf(item)?.metadata.issue_priority ?? issueTypes.getMetadata(item.type).priority;
}

/** What clears an Issue: its driver's fix, else its type's. */
export function issueFixOf(item: Issue): IssueFix {
	return issueDriverOf(item)?.metadata.issue_fix ?? issueTypes.getMetadata(item.type).fix;
}

/** A slot's value as the row reads it. Dates read in UTC, as the email's do. */
function paramValue(param: IssueParam): string | number {
	switch (param.type) {
		case 'Text':
			return param.value;
		case 'Count':
			return param.value;
		case 'Date':
			return formatLongDate(param.value, 'UTC');
	}
}

/** `params` as the inputs a translated message takes. */
export function issueParamValues(
	params: Record<string, IssueParam> | undefined
): Record<string, string | number> {
	return Object.fromEntries(
		Object.entries(params ?? {}).map(([slot, param]) => [slot, paramValue(param)])
	);
}

/** What an Issue is called: its driver's name, else its type's, with its slots filled. */
export function issueNameOf(entry: IssueEntry): string {
	const item = entry.item;
	const params = issueParamValues(entry.title_params);
	const driver = issueDriverOf(item);
	if (driver?.metadata.issue_name) {
		return metaIssueNameWith(driver.fixtureKey, driver.id, params, driver.metadata.issue_name);
	}
	const fallback = issueTypes.getItem(item.type)?.name ?? item.type;
	return metaNameWith('issue_types', item.type, params, fallback);
}

/** What an Issue says: the parts the server lists for it, each through its translated metadata. */
export function issueSentenceOf(entry: IssueEntry): string {
	const item = entry.item;
	const typeDescription = () => issueTypes.getDescription(item.type);
	return entry.sentence_parts
		.map((part) => {
			switch (part.type) {
				case 'Main': {
					const driver = issueDriverOf(item);
					return driver?.metadata.issue_sentence
						? metaIssueSentence(driver.fixtureKey, driver.id, driver.metadata.issue_sentence)
						: typeDescription();
				}
				case 'TypeDescription':
					return typeDescription();
				case 'Detail':
					return metaNameWith(
						'issue_details',
						part.detail,
						issueParamValues(part.params),
						issueDetails.getItem(part.detail)?.name ?? ''
					);
				case 'Reported':
					return part.text;
			}
		})
		.join(' ');
}

/**
 * What an Issue in a summary is called, where only its type and daemon status are at hand: the
 * status's name, else the type's.
 */
export function issueTitleOf(issueType: IssueType, health?: DaemonHealth | null): string {
	const name = health ? daemonHealths.getMetadata(health).issue_name : undefined;
	if (issueType === 'DaemonHealth' && health && name) {
		return metaIssueNameWith('daemon_healths', health, {}, name);
	}
	return issueTypes.getName(issueType);
}

/** An Issue's key as a string, to key the list and remember which Issues were seen. */
export function issueKeyId(key: IssueKey): string {
	return JSON.stringify(key);
}

/** The open Critical Issues in a summary, in the server's order. */
export function criticalIssues(summary: IssueSummary | undefined): OpenIssueSummary[] {
	return (summary?.open ?? []).filter((issue) => issue.priority === 'Critical');
}

/** How close a deadline must be for the Deadline banner to name it. */
export const DEADLINE_BANNER_DAYS = 7;

/**
 * The open Deadline Issues whose date is at most {@link DEADLINE_BANNER_DAYS} days after `now`,
 * soonest first. A date already passed counts: the Issue is still open.
 */
export function deadlineIssues(
	summary: IssueSummary | undefined,
	now: Date = new Date()
): OpenIssueSummary[] {
	const horizon = now.getTime() + DEADLINE_BANNER_DAYS * 24 * 60 * 60 * 1000;
	const at = (issue: OpenIssueSummary) => new Date(issue.deadline ?? 0).getTime();
	return (summary?.open ?? [])
		.filter(
			(issue) => issue.priority === 'Deadline' && issue.deadline != null && at(issue) <= horizon
		)
		.sort((a, b) => at(a) - at(b));
}

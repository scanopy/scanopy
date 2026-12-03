import type { components } from '#lib/api/schema';
import warningCodes from '#lib/data/warning-codes.json';
import { metaIssueName } from '#lib/i18n/metadata.ts';
import {
	daemonHealths,
	discoveryTerminalReasons,
	issueTypes
} from '#lib/shared/stores/metadata.ts';

export type Issue = components['schemas']['Issue'];
export type IssueType = components['schemas']['IssueDiscriminants'];
export type IssueKey = components['schemas']['IssueKey'];
export type IssuePriority = components['schemas']['IssuePriority'];
export type IssueAction = components['schemas']['IssueAction'];
export type IssueFix = components['schemas']['IssueFix'];
/** One Issues list row as the server serves it: the Issue, its key and its sites. */
export type IssueEntry = components['schemas']['IssueEntry'];
export type IssueSummary = components['schemas']['IssueSummary'];
export type OpenIssueSummary = components['schemas']['OpenIssueSummary'];
type DaemonHealth = components['schemas']['DaemonHealth'];

/**
 * The category an Issue groups under, from type metadata: a run warning's code's
 * `issue_category`, else its type's `category`. The server groups the Issues list by the same.
 */
export function issueCategoryOf(item: Issue): string {
	if (item.type === 'RunWarnings') {
		const code = warningCodes.find((c) => c.id === item.code);
		return code?.metadata.issue_category ?? issueTypes.getCategory(item.type);
	}
	return issueTypes.getCategory(item.type);
}

/**
 * How urgent an Issue is, from type metadata: a daemon's status's `issue_priority`, else its
 * type's `priority`. The server orders the Issues list and colors the Bell by the same.
 */
export function issuePriorityOf(item: Issue): IssuePriority {
	const typePriority = issueTypes.getMetadata(item.type).priority;
	if (item.type === 'DaemonHealth') {
		return daemonHealths.getMetadata(item.health).issue_priority ?? typePriority;
	}
	return typePriority;
}

/**
 * What clears an Issue, from type metadata: a daemon's status's `issue_fix`, a failed scan's
 * reason's `issue_fix`, else its type's `fix`. The Issue email names the same.
 */
export function issueFixOf(item: Issue): IssueFix {
	const typeFix = issueTypes.getMetadata(item.type).fix;
	switch (item.type) {
		case 'DaemonHealth':
			return daemonHealths.getMetadata(item.health).issue_fix ?? typeFix;
		case 'FailedScans':
			return discoveryTerminalReasons.getMetadata(item.reason).issue_fix ?? typeFix;
		default:
			return typeFix;
	}
}

/**
 * What an Issue is called, from type metadata: a daemon's status's `issue_name`, else its type's
 * name. The Issue email and CSV name it the same way.
 */
export function issueTitleOf(issueType: IssueType, health?: DaemonHealth | null): string {
	if (issueType === 'DaemonHealth' && health) {
		const fallback = daemonHealths.getMetadata(health).issue_name;
		if (fallback) return metaIssueName('daemon_healths', health, fallback);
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

import type { IssuePriority, OpenIssueSummary } from './issue-list';
import { issueKeyId } from './issue-list';

/** Where each priority's banner remembers the Issues open when it was dismissed. */
const DISMISSED_KEYS: Partial<Record<IssuePriority, string>> = {
	Critical: 'issues_critical_banner_dismissed',
	Deadline: 'issues_deadline_banner_dismissed'
};

/** How many Critical Issue types the Critical banner names before counting the rest. */
export const CRITICAL_BANNER_NAMED = 2;

/**
 * What a banner's dismissal remembers of each Issue it shows: its key, and for a Deadline Issue
 * its date too, so a new date (an extended trial, a renewed key) brings the banner back.
 */
export function bannerKeys(issues: OpenIssueSummary[]): string[] {
	return issues.map((issue) =>
		issue.deadline ? `${issueKeyId(issue.key)}@${issue.deadline}` : issueKeyId(issue.key)
	);
}

/**
 * Whether a banner shows: while it has an Issue to show, unless it was dismissed while every one
 * of them was already shown. One that appears after the dismissal brings it back.
 */
export function bannerShows(openKeys: string[], dismissedKeys: string[] | null): boolean {
	if (openKeys.length === 0) return false;
	if (!dismissedKeys) return true;
	return openKeys.some((key) => !dismissedKeys.includes(key));
}

/** The Issues `priority`'s banner showed when it was dismissed, or `null` when it never was. */
export function readDismissedKeys(priority: IssuePriority): string[] | null {
	const storageKey = DISMISSED_KEYS[priority];
	if (!storageKey) return null;
	try {
		const stored = localStorage.getItem(storageKey);
		if (stored === null) return null;
		const parsed: unknown = JSON.parse(stored);
		return Array.isArray(parsed) ? parsed.filter((key) => typeof key === 'string') : null;
	} catch {
		// Storage blocked or garbled: the banner shows.
		return null;
	}
}

/** Remembers `keys` as the Issues `priority`'s banner dismissal covered. */
export function writeDismissedKeys(priority: IssuePriority, keys: string[]): void {
	const storageKey = DISMISSED_KEYS[priority];
	if (!storageKey) return;
	try {
		localStorage.setItem(storageKey, JSON.stringify(keys));
	} catch {
		// Storage blocked: the banner comes back on the next load.
	}
}

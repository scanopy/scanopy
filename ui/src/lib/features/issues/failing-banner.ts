import type { OpenIssueSummary } from './issue-list';
import { issueKeyId } from './issue-list';

/** Where the Failing banner remembers the Failing Issues open when it was dismissed. */
export const FAILING_BANNER_DISMISSED_KEY = 'issues_failing_banner_dismissed';

/** How many Failing Issue types the banner names before counting the rest. */
export const FAILING_BANNER_NAMED = 2;

/** The keys of the open Failing Issues, as strings. */
export function failingKeys(failing: OpenIssueSummary[]): string[] {
	return failing.map((issue) => issueKeyId(issue.key));
}

/**
 * Whether the Failing banner shows: while a Failing Issue is open, unless it was dismissed while
 * every one of them was already open. A Failing Issue that opens after the dismissal brings it
 * back.
 */
export function failingBannerShows(openKeys: string[], dismissedKeys: string[] | null): boolean {
	if (openKeys.length === 0) return false;
	if (!dismissedKeys) return true;
	return openKeys.some((key) => !dismissedKeys.includes(key));
}

/** The Failing Issues open when the banner was dismissed, or `null` when it never was. */
export function readDismissedFailingKeys(): string[] | null {
	try {
		const stored = localStorage.getItem(FAILING_BANNER_DISMISSED_KEY);
		if (stored === null) return null;
		const parsed: unknown = JSON.parse(stored);
		return Array.isArray(parsed) ? parsed.filter((key) => typeof key === 'string') : null;
	} catch {
		// Storage blocked or garbled: the banner shows.
		return null;
	}
}

/** Remembers `keys` as the Failing Issues the dismissal covered. */
export function writeDismissedFailingKeys(keys: string[]): void {
	try {
		localStorage.setItem(FAILING_BANNER_DISMISSED_KEY, JSON.stringify(keys));
	} catch {
		// Storage blocked: the banner comes back on the next load.
	}
}

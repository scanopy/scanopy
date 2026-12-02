import type { OpenIssueSummary } from './issue-list';
import { issueKeyId } from './issue-list';

/** Where the Broken banner remembers the Broken Issues open when it was dismissed. */
export const BROKEN_BANNER_DISMISSED_KEY = 'issues_broken_banner_dismissed';

/** How many Broken Issue types the banner names before counting the rest. */
export const BROKEN_BANNER_NAMED = 2;

/** The keys of the open Broken Issues, as strings. */
export function brokenKeys(broken: OpenIssueSummary[]): string[] {
	return broken.map((issue) => issueKeyId(issue.key));
}

/**
 * Whether the Broken banner shows: while a Broken Issue is open, unless it was dismissed while
 * every one of them was already open. A Broken Issue that opens after the dismissal brings it
 * back.
 */
export function brokenBannerShows(openKeys: string[], dismissedKeys: string[] | null): boolean {
	if (openKeys.length === 0) return false;
	if (!dismissedKeys) return true;
	return openKeys.some((key) => !dismissedKeys.includes(key));
}

/** The Broken Issues open when the banner was dismissed, or `null` when it never was. */
export function readDismissedBrokenKeys(): string[] | null {
	try {
		const stored = localStorage.getItem(BROKEN_BANNER_DISMISSED_KEY);
		if (stored === null) return null;
		const parsed: unknown = JSON.parse(stored);
		return Array.isArray(parsed) ? parsed.filter((key) => typeof key === 'string') : null;
	} catch {
		// Storage blocked or garbled: the banner shows.
		return null;
	}
}

/** Remembers `keys` as the Broken Issues the dismissal covered. */
export function writeDismissedBrokenKeys(keys: string[]): void {
	try {
		localStorage.setItem(BROKEN_BANNER_DISMISSED_KEY, JSON.stringify(keys));
	} catch {
		// Storage blocked: the banner comes back on the next load.
	}
}

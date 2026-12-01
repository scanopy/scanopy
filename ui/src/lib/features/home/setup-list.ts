import type { components } from '#lib/api/schema';

export type SetupItem = components['schemas']['SetupItem'];
export type SetupItemType = components['schemas']['SetupItemDiscriminants'];
export type SetupItemState = components['schemas']['SetupItemState'];
/** One Setup list row as the server serves it: the step and its state. */
export type SetupListEntry = components['schemas']['SetupListEntry'];

/** The Setup steps still to do, in the order the server listed them, so the first steps lead. */
export function openEntries(entries: SetupListEntry[]): SetupListEntry[] {
	return entries.filter((entry) => entry.state === 'Open');
}

/** The Setup steps waiting on an earlier step, shown disabled after the open ones. */
export function lockedEntries(entries: SetupListEntry[]): SetupListEntry[] {
	return entries.filter((entry) => entry.state === 'Locked');
}

/** The Setup steps done. */
export function doneEntries(entries: SetupListEntry[]): SetupListEntry[] {
	return entries.filter((entry) => entry.state === 'Done');
}

/** Setup progress: the Done steps out of every step, Locked ones included. */
export function setupProgress(entries: SetupListEntry[]): { done: number; total: number } {
	return { done: doneEntries(entries).length, total: entries.length };
}

/**
 * The Setup steps an org has left, which the Setup tab shows while there are any. A lapsed org
 * has none: it keeps its plan's feature flags but can act on none of them.
 */
export function setupStepsLeft(entries: SetupListEntry[], lapsed: boolean): number {
	if (lapsed) return 0;
	const { done, total } = setupProgress(entries);
	return total - done;
}

/** A step's type, to key the list. Every step is org-wide, so its type is its identity. */
export function entryId(entry: SetupListEntry): string {
	return entry.item.type;
}

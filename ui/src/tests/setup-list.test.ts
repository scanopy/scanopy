import { describe, it, expect } from 'vitest';
import {
	doneEntries,
	firstStepsOpen,
	openEntries,
	setupProgress,
	setupStepsLeft,
	type SetupItemState,
	type SetupItemType,
	type SetupListEntry
} from '#lib/features/home/setup-list.ts';

function setupEntry(type: Exclude<SetupItemType, 'RunFirstScan'>, state: SetupItemState) {
	return { state, alerts_when_stuck: false, item: { type } } as SetupListEntry;
}

/** Setup steps in each state, in the order the server lists them. */
const entries: SetupListEntry[] = [
	setupEntry('InstallDaemon', 'Done'),
	setupEntry('OpenTopology', 'Open'),
	setupEntry('ExploreViews', 'Locked'),
	setupEntry('Share', 'Locked'),
	setupEntry('Tags', 'Done')
];

describe('Setup list', () => {
	it('counts Locked steps in the progress total and Done steps in the numerator', () => {
		expect(setupProgress(entries)).toEqual({ done: 2, total: 5 });
	});

	it('lists only Open steps as open, never a Locked one', () => {
		expect(openEntries(entries).map((e) => e.item.type)).toEqual(['OpenTopology']);
		expect(doneEntries(entries).map((e) => e.item.type)).toEqual(['InstallDaemon', 'Tags']);
	});

	it('counts only Open steps as left, and leaves a lapsed org none', () => {
		expect(setupStepsLeft(entries, false)).toBe(1);
		expect(setupStepsLeft(entries, true)).toBe(0);
	});

	it('reports a first step Open, and none for a lapsed org', () => {
		expect(firstStepsOpen(entries, false)).toBe(true);
		expect(firstStepsOpen(entries, true)).toBe(false);
	});

	it('reports no first step when only later steps are Open', () => {
		const later = [
			setupEntry('InstallDaemon', 'Done'),
			setupEntry('OpenTopology', 'Done'),
			setupEntry('Tags', 'Open')
		];
		expect(firstStepsOpen(later, false)).toBe(false);
	});

	it('ignores a first step that is Locked', () => {
		const locked = [setupEntry('OpenTopology', 'Locked'), setupEntry('Tags', 'Open')];
		expect(firstStepsOpen(locked, false)).toBe(false);
	});
});

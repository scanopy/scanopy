import { describe, expect, it } from 'vitest';

/**
 * What an inspector lets you edit is decided once: by the selection (`TopologyEditState.selection`,
 * set where the node or edge is selected) and the row gate in `entityRowContext`. Sections and
 * edge inspectors read that edit state; none builds or overrides its own. An entity's owner comes
 * from the field registry (`ownerOf`), not from a hand-written `host_id` lookup.
 */
const sources = import.meta.glob(
	'../lib/features/topology/components/panel/inspectors/**/*.{svelte,ts}',
	{ query: '?raw', import: 'default', eager: true }
) as Record<string, string>;

/** Where the selection is known, so where the edit state is built. */
const BUILDS_EDIT_STATE = [
	'InspectorEdge.svelte',
	'nodes/InspectorElementNode.svelte',
	'nodes/InspectorContainerNode.svelte',
	'InspectorMultiSelect.svelte'
];

const entries = Object.entries(sources).map(
	([path, source]) => [path.replace(/^.*\/inspectors\//, ''), source] as const
);

describe('inspector edit state', () => {
	it('finds the inspector sources', () => {
		expect(entries.length).toBeGreaterThan(20);
	});

	it.each(entries)('%s takes its edit state from the selection', (path, source) => {
		if (!BUILDS_EDIT_STATE.includes(path)) {
			expect(source, 'builds its own edit state').not.toMatch(/getTopologyEditState\(/);
		}
		// The scope module's fallback, for a row outside any inspector, is the one place it is spelled out.
		if (path !== 'shared/inspector-scope.ts') {
			expect(source, 'overrides the edit state').not.toMatch(/isEditable:\s*false/);
		}
	});

	it.each(entries)('%s finds an owner through the registry', (_path, source) => {
		expect(source, 'looks up a host by host_id').not.toMatch(
			/hosts\.find\(\(\w+\) => \w+\.id ===? \w+\.host_id\)/
		);
	});
});

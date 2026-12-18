import { describe, expect, it } from 'vitest';
import { groupSearchMatches, searchStepOrder } from '#lib/features/topology/interactions.ts';

// subnet-a ⊃ host-group ⊃ { h1, h2 }; subnet-a ⊃ h3; subnet-b ⊃ h4; loose sits in no container.
const parentMap = new Map([
	['host-group', 'subnet-a'],
	['h1', 'host-group'],
	['h2', 'host-group'],
	['h3', 'subnet-a'],
	['h4', 'subnet-b']
]);
const containers = new Set(['subnet-a', 'subnet-b', 'host-group']);

describe('groupSearchMatches', () => {
	it('groups matches under their outermost container, in first-match order', () => {
		const groups = groupSearchMatches(['h4', 'h1', 'h3', 'h2'], parentMap, containers);
		expect(groups).toEqual([
			{ containerId: 'subnet-b', containerMatched: false, ids: ['h4'] },
			{ containerId: 'subnet-a', containerMatched: false, ids: ['h1', 'h3', 'h2'] }
		]);
	});

	it('makes a matched top-level container its own group, not a member of itself', () => {
		const groups = groupSearchMatches(['h3', 'subnet-a'], parentMap, containers);
		expect(groups).toEqual([{ containerId: 'subnet-a', containerMatched: true, ids: ['h3'] }]);
	});

	it('keeps a matched nested container as a row under the outermost one', () => {
		const groups = groupSearchMatches(['host-group'], parentMap, containers);
		expect(groups).toEqual([
			{ containerId: 'subnet-a', containerMatched: false, ids: ['host-group'] }
		]);
	});

	it('puts matches drawn in no container in an ungrouped group', () => {
		const groups = groupSearchMatches(['loose', 'h4'], parentMap, containers);
		expect(groups[0]).toEqual({ containerId: null, containerMatched: false, ids: ['loose'] });
	});

	it('stops on a parent cycle', () => {
		const cyclic = new Map([
			['a', 'b'],
			['b', 'a']
		]);
		expect(groupSearchMatches(['a'], cyclic, new Set(['a', 'b']))).toHaveLength(1);
	});
});

describe('searchStepOrder', () => {
	it('steps through a matched container before its members, group by group', () => {
		const groups = groupSearchMatches(['h4', 'h1', 'subnet-a', 'loose'], parentMap, containers);
		expect(searchStepOrder(groups)).toEqual(['h4', 'subnet-a', 'h1', 'loose']);
	});
});

import { describe, it, expect } from 'vitest';
import {
	hoveredTagColor,
	TYPE_HOVER_COLOR,
	UNTAGGED_SENTINEL,
	type HoveredTag
} from '#lib/features/topology/interactions.ts';

const access: HoveredTag = { entityType: 'Host', tagId: 'tag-access', color: 'Sky' };

describe('hoveredTagColor', () => {
	it('marks a node holding the hovered tag, and nothing else', () => {
		expect(hoveredTagColor(access, 'Host', ['tag-access'])).not.toBeNull();
		expect(hoveredTagColor(access, 'Host', ['tag-core'])).toBeNull();
		expect(hoveredTagColor(access, 'Subnet', ['tag-access'])).toBeNull();
		expect(hoveredTagColor(null, 'Host', ['tag-access'])).toBeNull();
	});

	it('marks a host whose row the hovered tier tag names, though it holds no tag', () => {
		expect(hoveredTagColor(access, 'Host', [], 'tag-access')).toBe(
			hoveredTagColor(access, 'Host', ['tag-access'])
		);
		expect(hoveredTagColor(access, 'Host', [], 'tag-core')).toBeNull();
	});

	it('counts only tags a node holds for Untagged', () => {
		const untagged: HoveredTag = { entityType: 'Host', tagId: UNTAGGED_SENTINEL, color: 'Gray' };
		expect(hoveredTagColor(untagged, 'Host', [], 'tag-access')).not.toBeNull();
		expect(hoveredTagColor(untagged, 'Host', ['tag-core'])).toBeNull();
	});

	it('marks every node of the type in gray for a type-wide hover', () => {
		const typeWide: HoveredTag = { entityType: 'Host', tagId: null, color: null };
		expect(hoveredTagColor(typeWide, 'Host', [])).toBe(TYPE_HOVER_COLOR);
		expect(hoveredTagColor(typeWide, 'Service', [])).toBeNull();
	});
});

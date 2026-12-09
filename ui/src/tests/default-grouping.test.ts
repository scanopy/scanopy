import { describe, it, expect } from 'vitest';
import { shownGroupField } from '#lib/shared/components/data/controls/grouping.ts';

describe('shownGroupField', () => {
	it('draws no headings for a default grouping that yields one group', () => {
		expect(shownGroupField('site_id', false, 1)).toBeNull();
		expect(shownGroupField('site_id', false, 0)).toBeNull();
	});

	it('draws a default grouping once it yields more than one group', () => {
		expect(shownGroupField('site_id', false, 2)).toBe('site_id');
	});

	it('draws a grouping the user picked even when it yields one group', () => {
		expect(shownGroupField('site_id', true, 1)).toBe('site_id');
	});

	it('draws nothing when nothing is grouped', () => {
		expect(shownGroupField(null, true, 3)).toBeNull();
	});
});

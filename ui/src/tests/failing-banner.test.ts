import { describe, it, expect } from 'vitest';
import { failingBannerShows } from '#lib/features/issues/failing-banner.ts';

describe('Failing banner', () => {
	it('shows while a Failing Issue is open and it was never dismissed', () => {
		expect(failingBannerShows(['a'], null)).toBe(true);
	});

	it('hides with no Failing Issue open', () => {
		expect(failingBannerShows([], null)).toBe(false);
		expect(failingBannerShows([], ['a'])).toBe(false);
	});

	it('stays hidden after a dismissal while only the Issues it covered are open', () => {
		expect(failingBannerShows(['a', 'b'], ['a', 'b'])).toBe(false);
		expect(failingBannerShows(['b'], ['a', 'b'])).toBe(false);
	});

	it('returns when a Failing Issue opens that the dismissal did not cover', () => {
		expect(failingBannerShows(['a', 'c'], ['a', 'b'])).toBe(true);
	});
});

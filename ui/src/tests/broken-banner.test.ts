import { describe, it, expect } from 'vitest';
import { brokenBannerShows } from '#lib/features/issues/broken-banner.ts';

describe('Broken banner', () => {
	it('shows while a Broken Issue is open and it was never dismissed', () => {
		expect(brokenBannerShows(['a'], null)).toBe(true);
	});

	it('hides with no Broken Issue open', () => {
		expect(brokenBannerShows([], null)).toBe(false);
		expect(brokenBannerShows([], ['a'])).toBe(false);
	});

	it('stays hidden after a dismissal while only the Issues it covered are open', () => {
		expect(brokenBannerShows(['a', 'b'], ['a', 'b'])).toBe(false);
		expect(brokenBannerShows(['b'], ['a', 'b'])).toBe(false);
	});

	it('returns when a Broken Issue opens that the dismissal did not cover', () => {
		expect(brokenBannerShows(['a', 'c'], ['a', 'b'])).toBe(true);
	});
});

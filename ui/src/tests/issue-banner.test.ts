import { describe, it, expect } from 'vitest';
import { bannerKeys, bannerShows } from '#lib/features/issues/issue-banner.ts';
import { deadlineIssues, type OpenIssueSummary } from '#lib/features/issues/issue-list.ts';

const NOW = new Date('2026-12-02T12:00:00Z');

function open(
	priority: OpenIssueSummary['priority'],
	issue_type: OpenIssueSummary['issue_type'],
	deadline: string | null = null
): OpenIssueSummary {
	return {
		key: { type: 'Org', issue_type },
		issue_type,
		priority,
		fix_entity_ids: [],
		deadline,
		health: null
	};
}

function summary(open: OpenIssueSummary[]) {
	return { count: open.length, counts_by_priority: [], top_priority: null, site_ids: [], open };
}

describe('Issue banners', () => {
	it('show while an Issue is open and the banner was never dismissed', () => {
		expect(bannerShows(['a'], null)).toBe(true);
	});

	it('hide with no Issue to show', () => {
		expect(bannerShows([], null)).toBe(false);
		expect(bannerShows([], ['a'])).toBe(false);
	});

	it('stay hidden after a dismissal while only the Issues it covered are shown', () => {
		expect(bannerShows(['a', 'b'], ['a', 'b'])).toBe(false);
		expect(bannerShows(['b'], ['a', 'b'])).toBe(false);
	});

	it('return when an Issue appears that the dismissal did not cover', () => {
		expect(bannerShows(['a', 'c'], ['a', 'b'])).toBe(true);
	});

	it("return when a Deadline Issue's date moves", () => {
		const before = bannerKeys([
			open('Deadline', 'TrialEndingWithoutPayment', '2026-12-05T00:00:00Z')
		]);
		const after = bannerKeys([
			open('Deadline', 'TrialEndingWithoutPayment', '2026-12-12T00:00:00Z')
		]);
		expect(bannerShows(before, before)).toBe(false);
		expect(bannerShows(after, before)).toBe(true);
	});
});

describe('deadlineIssues', () => {
	it('lists Deadline Issues due within a week, soonest first', () => {
		const later = open('Deadline', 'LicenseExpiring', '2026-12-08T00:00:00Z');
		const sooner = open('Deadline', 'TrialEndingWithoutPayment', '2026-12-04T00:00:00Z');
		const farOff = open('Deadline', 'AirGappedKeyExpiring', '2026-12-20T00:00:00Z');
		const critical = open('Critical', 'BillingPastDue');
		expect(deadlineIssues(summary([later, farOff, critical, sooner]), NOW)).toEqual([
			sooner,
			later
		]);
	});

	it('keeps a deadline already passed while its Issue is open', () => {
		const grace = open('Deadline', 'LicenseExpiring', '2026-11-30T00:00:00Z');
		expect(deadlineIssues(summary([grace]), NOW)).toEqual([grace]);
	});
});

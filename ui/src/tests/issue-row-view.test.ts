import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('#lib/shared/stores/url-state.ts', async (importOriginal) => ({
	...(await importOriginal<typeof import('#lib/shared/stores/url-state.ts')>()),
	followAppPath: vi.fn()
}));

import issueSamples from '#lib/data/issue-samples.json';
import { followAppPath } from '#lib/shared/stores/url-state.ts';
import { issueRowView, type IssueRowContext } from '#lib/features/issues/issue-row-view.ts';
import type { IssueEntry } from '#lib/features/issues/issue-list.ts';

const entries = (issueSamples as unknown as { entry: IssueEntry }[]).map((s) => s.entry);

/** The first sample entry `match` picks. */
function sample(match: (entry: IssueEntry) => boolean): IssueEntry {
	const entry = entries.find(match);
	if (!entry) throw new Error('no such sample');
	return entry;
}

const failed = (reason: string) =>
	sample((e) => e.item.type === 'FailedScans' && e.item.reason === reason);
const ofType = (type: string) => sample((e) => e.item.type === type);

const ctx: IssueRowContext = {
	lookups: {
		daemon: () => undefined,
		host: () => undefined,
		site: () => undefined,
		credential: () => undefined,
		scan: () => undefined
	}
};

const open = vi.fn();

beforeEach(() => {
	vi.mocked(followAppPath).mockClear();
	open.mockClear();
	vi.stubGlobal('window', { location: { hash: '' }, open });
});

describe('The link beside the fix', () => {
	it("opens the failed run's error beside a scan to run again", () => {
		const entry = failed('DaemonReportedFailure');
		const view = issueRowView(entry, ctx);
		expect(view.guide?.opensRun).toBe(true);
		view.guide?.run();
		const run = entry.item.type === 'FailedScans' ? entry.item.scans[0].run_id : '';
		expect(vi.mocked(followAppPath).mock.lastCall?.[0]).toContain(
			`modal=discovery-history-detail&id=${run}`
		);
	});

	it('opens the layout guide beside a timed-out scan', () => {
		issueRowView(failed('WatchdogTimeout'), ctx).guide?.run();
		expect(open.mock.lastCall?.[0]).toContain('#how-many-subnets-do-you-want-to-scan-on-this-site');
	});

	it('is absent where the fix opens the help or the docs itself', () => {
		expect(issueRowView(failed('SessionSilent'), ctx).guide).toBeUndefined();
		expect(issueRowView(ofType('LicenseInstanceLimit'), ctx).guide).toBeUndefined();
		expect(issueRowView(ofType('PublicUrlNotSet'), ctx).guide).toBeUndefined();
	});
});

describe('The trial extension', () => {
	it('sits beside the payment prompt only when the org can take it', () => {
		const trial = ofType('TrialEndingWithoutPayment');
		expect(issueRowView(trial, ctx).alternative).toBeUndefined();
		const onExtendTrial = vi.fn();
		issueRowView(trial, { ...ctx, onExtendTrial }).alternative?.run();
		expect(onExtendTrial).toHaveBeenCalled();
		expect(
			issueRowView(ofType('MissingPaymentMethod'), { ...ctx, onExtendTrial }).alternative
		).toBeUndefined();
	});
});

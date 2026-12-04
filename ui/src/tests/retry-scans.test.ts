import { describe, expect, it } from 'vitest';
import type { components } from '#lib/api/schema';
import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';
import { linkedScans, scansToRetry } from '#lib/features/issues/retry-scans.ts';

type IssueSummary = components['schemas']['IssueSummary'];
type OpenIssueSummary = IssueSummary['open'][number];

function summary(open: Partial<OpenIssueSummary>[]): IssueSummary {
	return {
		count: open.length,
		counts_by_priority: [],
		open: open.map((issue) => ({ fix_entity_ids: [], ...issue }) as OpenIssueSummary),
		site_ids: []
	};
}

const failing = (...scans: string[]) =>
	summary([{ issue_type: 'FailedScans', fix_entity_ids: scans }]);

const session = (discovery_id: string) => ({ discovery_id }) as DiscoveryUpdatePayload;

describe('scansToRetry', () => {
	it('starts the linked scans an open FailedScans Issue still names', () => {
		expect(scansToRetry(['s1', 's2'], failing('s1', 's2'), [])).toEqual(['s1', 's2']);
	});

	it('starts nothing for a link opened after the scans ran again and cleared the Issue', () => {
		expect(scansToRetry(['s1'], summary([]), [])).toEqual([]);
	});

	it('leaves out a scan another type of Issue names, and one running now', () => {
		const open = summary([
			{ issue_type: 'FailedScans', fix_entity_ids: ['s1', 's2'] },
			{ issue_type: 'RunWarnings', fix_entity_ids: ['s3'] }
		]);
		expect(scansToRetry(['s1', 's2', 's3'], open, [session('s2')])).toEqual(['s1']);
	});
});

describe('linkedScans', () => {
	it("reads a fix path's scans", () => {
		expect(linkedScans(new URLSearchParams('retry_scans=s1,s2'))).toEqual(['s1', 's2']);
		expect(linkedScans(new URLSearchParams(''))).toEqual([]);
	});
});

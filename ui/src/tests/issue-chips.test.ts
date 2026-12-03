import { describe, it, expect, vi } from 'vitest';
import * as fs from 'node:fs';
import * as path from 'node:path';

vi.mock('#lib/shared/stores/url-state.ts', () => ({ openTab: vi.fn() }));
vi.mock('#lib/features/issues/queries', () => ({ useIssueSummaryQuery: vi.fn() }));

import { openTab } from '#lib/shared/stores/url-state.ts';
import { issueChipsFor } from '#lib/features/issues/issue-chips.ts';
import type { OpenIssueSummary } from '#lib/features/issues/issue-list.ts';
import { FEATURES } from './entity-tabs';

const SCAN = '00000000-0000-4000-8000-000000000003';

const open = (
	issue_type: OpenIssueSummary['issue_type'],
	priority: OpenIssueSummary['priority'],
	fix_entity_ids: string[]
): OpenIssueSummary => ({
	key: { type: 'Entity', issue_type, entity_id: fix_entity_ids[0] ?? SCAN },
	issue_type,
	priority,
	fix_entity_ids
});

describe('Issue chips', () => {
	it('shows one chip for several Issues, the most urgent one, naming how many more', () => {
		const chips = issueChipsFor(
			[open('RunWarnings', 'Degraded', [SCAN]), open('FailedScans', 'Critical', [SCAN])],
			SCAN
		);
		expect(chips).toHaveLength(1);
		expect(chips[0].color).toBe('Red');
		expect(chips[0].title).toContain('+1');
	});

	it('shows no chip on an entity no Issue is fixed on', () => {
		expect(issueChipsFor([open('FailedScans', 'Critical', [SCAN])], 'other')).toEqual([]);
	});

	it('opens the Issues tab unfiltered', () => {
		const [chip] = issueChipsFor([open('FailedScans', 'Critical', [SCAN])], SCAN);
		chip.onclick?.({ stopPropagation: () => {} } as MouseEvent);
		const [tab, params] = vi.mocked(openTab).mock.lastCall ?? [];
		expect(tab).toBe('issues');
		expect([...(params ?? [])]).toEqual([]);
	});
});

/**
 * A row's badge slot holds either what the record is (Stale, Unconfirmed) or where an Issue is
 * fixed, never both, so the two can't be read as one kind of thing.
 */
describe('state badges and Issue chips stay on separate lists', () => {
	const svelteFiles = (dir: string): string[] =>
		fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
			const full = path.join(dir, entry.name);
			if (entry.isDirectory()) return svelteFiles(full);
			return entry.name.endsWith('.svelte') ? [full] : [];
		});

	it('no list passes both', () => {
		const both = svelteFiles(FEATURES).filter((file) => {
			const source = fs.readFileSync(file, 'utf8');
			return source.includes('useIssueRowBadges') && source.includes('rowStatusBadges');
		});
		expect(both).toEqual([]);
	});
});

import * as fs from 'node:fs';
import * as path from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('#lib/shared/stores/url-state.ts', async (importOriginal) => ({
	...(await importOriginal<typeof import('#lib/shared/stores/url-state.ts')>()),
	followAppPath: vi.fn()
}));

import issueSamples from '#lib/data/issue-samples.json';
import { TAB_LABELS } from '#lib/shared/entity-ui-config.ts';
import { followAppPath, URL_SCOPES } from '#lib/shared/stores/url-state.ts';
import {
	issueCategoryOf,
	issuePriorityOf,
	type IssueEntry,
	type IssuePriority
} from '#lib/features/issues/issue-list.ts';
import { issueRowView, type IssueRowContext } from '#lib/features/issues/issue-row-view.ts';
import { UI } from './entity-tabs';

/**
 * One Issue of every shape each type lists, from the server (`issue-samples.json`), with the
 * English its email card shows. Each row, rendered in English, says and does the same, so the
 * email and the Issues tab can't drift apart.
 */
const samples = issueSamples as unknown as {
	entry: IssueEntry;
	name: string;
	sentence: string;
	category: string;
	priority: IssuePriority;
	action: string;
}[];

const ctx: IssueRowContext = {
	lookups: {
		daemon: () => undefined,
		host: () => undefined,
		site: () => undefined,
		credential: () => undefined,
		scan: () => undefined
	}
};

const label = (sample: (typeof samples)[number]) =>
	`${sample.entry.item.type} ${JSON.stringify(sample.entry.key)}`;

const open = vi.fn();

beforeEach(() => {
	vi.mocked(followAppPath).mockClear();
	open.mockClear();
	vi.stubGlobal('window', { location: { hash: '' }, open });
});

describe('Issue rows match their email', () => {
	it('covers every Issue type', () => {
		const types = JSON.parse(
			fs.readFileSync(path.join(UI, 'src/lib/data/issue-types.json'), 'utf-8')
		) as { id: string }[];
		expect(new Set(samples.map((s) => s.entry.item.type))).toEqual(new Set(types.map((t) => t.id)));
	});

	it.each(samples.map((s) => [label(s), s] as const))(
		'%s: name, sentence, chips, category, priority and fix label',
		(_, sample) => {
			const view = issueRowView(sample.entry, ctx);
			// The entities the email card names as chips (`IssueEntry.subjects`), in its order.
			expect(view.subjects.map(({ type, id, label }) => ({ entity: type, id, label }))).toEqual(
				sample.entry.subjects
			);
			expect(view.title).toBe(sample.name);
			expect(view.sentence).toBe(sample.sentence);
			expect(view.fix.label).toBe(sample.action);
			expect(issueCategoryOf(sample.entry.item)).toBe(sample.category);
			expect(issuePriorityOf(sample.entry.item)).toBe(sample.priority);
		}
	);

	it.each(samples.map((s) => [label(s), s] as const))(
		'%s: the fix button follows where the email links',
		(_, sample) => {
			issueRowView(sample.entry, ctx).fix.run();
			const target = sample.entry.fix_target;
			if (target.type === 'App') {
				expect(vi.mocked(followAppPath).mock.lastCall?.[0]).toBe(target.url);
			} else {
				expect(open.mock.lastCall?.[0]).toBe(target.url);
			}
		}
	);
});

/** The modal names some component opens on: the ones it compares `modalState.name` against. */
function openableModals(): Set<string> {
	const names = new Set<string>();
	const walk = (dir: string) => {
		for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
			const full = path.join(dir, entry.name);
			if (entry.isDirectory()) walk(full);
			else if (/\.(svelte|ts)$/.test(entry.name)) {
				const source = fs.readFileSync(full, 'utf-8');
				for (const match of source.matchAll(
					/modalState\.name === '([^']+)'|resolveModalDeepLink\(\s*\$?modalState,\s*'([^']+)'/g
				)) {
					names.add(match[1] ?? match[2]);
				}
			}
		}
	};
	walk(path.join(UI, 'src/lib'));
	walk(path.join(UI, 'src/routes'));
	return names;
}

describe('Issue fix paths', () => {
	const paths = samples.flatMap((s) =>
		s.entry.fix_target.type === 'App'
			? [
					{
						path: s.entry.fix_target.url,
						url: new URL(s.entry.fix_target.url, 'http://app.invalid/')
					}
				]
			: []
	);

	it('names a tab the app has, when it names one', () => {
		for (const { path, url } of paths) {
			const tab = url.hash.replace(/^#/, '');
			if (tab) expect(TAB_LABELS, path).toHaveProperty(tab);
		}
	});

	it('opens a modal some component opens on, with only params a modal reads', () => {
		const modals = openableModals();
		const modalKeys = new Set(URL_SCOPES.modal.keys);
		for (const { path, url } of paths) {
			const modal = url.searchParams.get('modal');
			if (!modal) continue;
			expect(modals.has(modal), `${path} opens ${modal}`).toBe(true);
			for (const key of url.searchParams.keys()) {
				expect(modalKeys.has(key), `${path} carries ${key}`).toBe(true);
			}
		}
	});

	it('carries only modal and Issues params on the Issues tab, each one the app reads', () => {
		const known = new Set([...URL_SCOPES.modal.keys, ...URL_SCOPES.issues.keys]);
		for (const { path, url } of paths.filter((p) => p.url.hash === '#issues')) {
			for (const key of url.searchParams.keys()) {
				expect(known.has(key), `${path} carries ${key}`).toBe(true);
			}
		}
	});
});

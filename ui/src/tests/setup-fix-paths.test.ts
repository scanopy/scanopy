import * as fs from 'node:fs';
import * as path from 'node:path';
import { describe, it, expect } from 'vitest';
import setupFixPaths from '#lib/data/setup-fix-paths.json';
import { topologyParamsFrom } from '#lib/features/topology/queries.ts';
import { TAB_LABELS } from '#lib/shared/entity-ui-config.ts';
import { scopeKeysIn, URL_SCOPES } from '#lib/shared/stores/url-state.ts';
import { UI } from './entity-tabs';

/**
 * Every fix path a Setup row can carry, from the server (`setup-fix-paths.json`), against the app
 * that follows it: the Setup row in the app and the Setup digest's link both land where it names.
 */

const paths = setupFixPaths.map(({ type, fix_path }) => ({
	type,
	fixPath: fix_path,
	url: new URL(fix_path, 'http://app.invalid/')
}));

const ISSUES_TAB = path.join(UI, 'src/lib/features/issues');

/**
 * The modal names some component opens on: the ones it compares `modalState.name` against. The
 * Issues tab's own don't count: it isn't mounted while no Issue is open, and a step can come first.
 */
function openableModals(): Set<string> {
	const names = new Set<string>();
	const walk = (dir: string) => {
		for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
			const full = path.join(dir, entry.name);
			if (full === ISSUES_TAB) continue;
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

describe('Setup fix paths', () => {
	it('covers every Setup step type', () => {
		const setupItems = JSON.parse(
			fs.readFileSync(path.join(UI, 'src/lib/data/setup-items.json'), 'utf-8')
		) as { id: string }[];
		expect(new Set(paths.map((p) => p.type))).toEqual(new Set(setupItems.map((i) => i.id)));
	});

	it('names a tab the app has, when it names one', () => {
		for (const { fixPath, url } of paths) {
			const tab = url.hash.replace(/^#/, '');
			if (tab) expect(TAB_LABELS, fixPath).toHaveProperty(tab);
		}
	});

	it('opens a modal some component opens on', () => {
		const modals = openableModals();
		for (const { fixPath, url } of paths) {
			const modal = url.searchParams.get('modal');
			if (modal) expect(modals.has(modal), `${fixPath} opens ${modal}`).toBe(true);
		}
	});

	it('carries only modal and topology params on the topology tab, each one the app reads', () => {
		const known = new Set([...URL_SCOPES.modal.keys, ...URL_SCOPES.topology.keys]);
		for (const { fixPath, url } of paths.filter((p) => p.url.hash === '#topology')) {
			for (const key of url.searchParams.keys()) expect(known.has(key), fixPath).toBe(true);
			const topology = new URLSearchParams();
			for (const key of scopeKeysIn('topology', url.searchParams)) {
				topology.set(key, url.searchParams.get(key)!);
			}
			const link = topologyParamsFrom(topology);
			if (topology.has('view')) expect(link.view, fixPath).not.toBeNull();
			if (topology.has('view_switcher_hint')) expect(link.viewSwitcherHint, fixPath).toBe(true);
			if (topology.has('dependency_tutorial')) expect(link.dependencyTutorial, fixPath).toBe(true);
		}
	});
});

import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
import {
	attachUrlState,
	buildUrl,
	followAppPath,
	openTab,
	registerUrlOwner,
	scopeKeysIn,
	setActiveTab,
	syncUrl,
	type UrlOwner
} from '#lib/shared/stores/url-state.ts';

function owner(
	scope: UrlOwner['scope'],
	params: string,
	opts: { active?: boolean; keys?: string[] } = {}
): UrlOwner {
	return {
		scope,
		isActive: () => opts.active ?? true,
		params: () => new URLSearchParams(params),
		keys: opts.keys ? () => opts.keys! : undefined
	};
}

const topology = owner('topology', 'topologyId=t1&view=L3Logical');
const modal = owner('modal', 'modal=host-editor&id=h1');
const hostsList = owner('list', 'site_ids=a&site_ids=b&order_by=name', {
	keys: ['site_ids', 'order_by']
});

function built(href: string, owners: UrlOwner[], tab: string | null = null, stale: string[] = []) {
	return buildUrl(new URL(href), owners, tab, stale);
}

describe('buildUrl', () => {
	it('drops topology params off another tab and keeps them on the topology tab', () => {
		const leaked = 'http://x/?topologyId=t1&view=L3Logical#hosts';
		expect(built(leaked, [topology]).search).toBe('');
		expect(built('http://x/#hosts', [topology], 'topology').searchParams.get('topologyId')).toBe(
			't1'
		);
	});

	it('keeps modal params on every tab', () => {
		const url = built('http://x/#hosts', [modal, topology], 'services');
		expect(url.searchParams.get('modal')).toBe('host-editor');
		expect(url.searchParams.has('topologyId')).toBe(false);
	});

	it("writes only the on-screen list's params, arrays repeated", () => {
		const hidden = owner('list', 'search=old', { active: false, keys: ['search'] });
		const url = built('http://x/?search=old#hosts', [hostsList, hidden]);
		expect(url.searchParams.getAll('site_ids')).toEqual(['a', 'b']);
		expect(url.searchParams.has('search')).toBe(false);
	});

	it('hides the list while the palette is open, and restores it when it closes', () => {
		const palette = owner('search', 'q=nas&tag_ids=t1');
		const open = built('http://x/#hosts', [hostsList, palette]);
		expect(open.searchParams.get('q')).toBe('nas');
		expect(open.searchParams.has('site_ids')).toBe(false);

		const closed = owner('search', 'q=nas', { active: false });
		const after = built(open.href, [hostsList, closed]);
		expect(after.searchParams.has('q')).toBe(false);
		expect(after.searchParams.getAll('site_ids')).toEqual(['a', 'b']);
	});

	it('passes through keys no scope owns, and strips handed-out ones nobody writes', () => {
		const url = built('http://x/?billing_flow=done&removed_field=x#hosts', [hostsList], null, [
			'removed_field'
		]);
		expect(url.searchParams.get('billing_flow')).toBe('done');
		expect(url.searchParams.has('removed_field')).toBe(false);
	});

	it("drops a FailedScans fix path's retry_scans on the next sync, so a reload starts nothing", () => {
		const issues = owner('issues', '');
		const url = built('http://x/?retry_scans=s1,s2#issues', [issues, modal]);
		expect(url.searchParams.has('retry_scans')).toBe(false);
		expect(url.hash).toBe('#issues');
	});

	it('sets the hash only when given a tab', () => {
		expect(built('http://x/#hosts', []).hash).toBe('#hosts');
		expect(built('http://x/#hosts', [], 'services').hash).toBe('#services');
	});
});

describe('scopeKeysIn', () => {
	it('gives a list every key no other scope claims, shell keys excluded', () => {
		const loaded = new URLSearchParams('modal=x&site_ids=a&error=oops&topologyId=t');
		expect(scopeKeysIn('list', loaded)).toEqual(['site_ids']);
		expect(scopeKeysIn('modal', loaded)).toEqual(['modal']);
	});

	it("gives tag_ids to the palette only when the link carries the palette's marker", () => {
		const palette = new URLSearchParams('q=nas&tag_ids=t1');
		expect(scopeKeysIn('search', palette)).toEqual(['q', 'tag_ids']);
		expect(scopeKeysIn('list', palette)).toEqual([]);

		const list = new URLSearchParams('tag_ids=t1');
		expect(scopeKeysIn('search', list)).toEqual([]);
		expect(scopeKeysIn('list', list)).toEqual(['tag_ids']);
	});
});

describe('openTab', () => {
	let href = 'http://localhost/#home';
	let detach: () => void;
	beforeEach(() => {
		vi.stubGlobal('window', {
			get location() {
				const url = new URL(href);
				return {
					href,
					search: url.search,
					get hash() {
						return url.hash;
					},
					set hash(value: string) {
						url.hash = value;
						href = url.toString();
					}
				};
			},
			history: {
				state: null,
				pushState: (_: unknown, __: string, next: string) => {
					href = next;
				},
				replaceState: (_: unknown, __: string, next: string) => {
					href = next;
				}
			},
			addEventListener: () => {},
			removeEventListener: () => {}
		});
		detach = attachUrlState();
	});
	afterEach(() => {
		detach();
		vi.unstubAllGlobals();
		href = 'http://localhost/#home';
	});

	// Every list tab stays mounted, so the hosts list is registered before the nudge is clicked, and
	// is on screen only once the tab switches.
	it('hands the view to the mounted list on the tab and writes it into the URL', async () => {
		let onScreen = false;
		let view = new URLSearchParams();
		const unregister = registerUrlOwner({
			scope: 'list',
			isActive: () => onScreen,
			params: () => view,
			keys: () => ['sources'],
			restore: (params) => {
				view = new URLSearchParams(params);
			}
		});

		openTab('hosts', new URLSearchParams({ sources: 'Inferred' }));
		onScreen = true;
		setActiveTab('hosts');
		await Promise.resolve();

		const url = new URL(href);
		expect(url.hash).toBe('#hosts');
		expect(url.searchParams.get('sources')).toBe('Inferred');
		unregister();
	});

	/** A list owner whose view is whatever it was last handed. */
	function trackedList(isOnScreen: () => boolean) {
		const list = { view: new URLSearchParams() };
		const unregister = registerUrlOwner({
			scope: 'list',
			isActive: isOnScreen,
			params: () => list.view,
			keys: () => ['ids'],
			restore: (params) => {
				list.view = new URLSearchParams(params);
			}
		});
		return { list, unregister };
	}

	// A warning action in the run report opens the hosts list and closes the modal. The close syncs
	// the URL before the main page switches tabs, while the history list is still on screen.
	it('hands the view to the new tab, not the list on screen when a sync runs first', async () => {
		let tab = 'discovery-history';
		const history = trackedList(() => tab === 'discovery-history');
		const hosts = trackedList(() => tab === 'hosts');

		openTab('hosts', new URLSearchParams('ids=a&ids=b'));
		syncUrl();
		await Promise.resolve();
		tab = 'hosts';
		setActiveTab('hosts');
		await Promise.resolve();

		expect(history.list.view.getAll('ids')).toEqual([]);
		expect(hosts.list.view.getAll('ids')).toEqual(['a', 'b']);
		history.unregister();
		hosts.unregister();
	});

	it('hands the view to the list on screen when the link opens the tab already showing', async () => {
		href = 'http://localhost/#hosts';
		const hosts = trackedList(() => true);

		openTab('hosts', new URLSearchParams('ids=a'));
		await Promise.resolve();

		expect(hosts.list.view.getAll('ids')).toEqual(['a']);
		hosts.unregister();
	});

	describe('followAppPath', () => {
		/** An owner of `scope` that records the params it is handed to follow. */
		function following(scope: UrlOwner['scope']) {
			const followed: URLSearchParams[] = [];
			const unregister = registerUrlOwner({
				scope,
				isActive: () => true,
				params: () => new URLSearchParams(),
				follow: (params) => followed.push(params)
			});
			return { followed, unregister };
		}

		it("opens the path's tab and hands each scope its own params", async () => {
			let tab = 'home';
			const scans = trackedList(() => tab === 'discovery-scans');
			const modal = following('modal');
			const topology = following('topology');

			followAppPath('?daemon_ids=d1&modal=create-daemon#discovery-scans');
			tab = 'discovery-scans';
			setActiveTab('discovery-scans');
			await Promise.resolve();

			expect(new URL(href).hash).toBe('#discovery-scans');
			expect([...scans.list.view]).toEqual([['daemon_ids', 'd1']]);
			expect(modal.followed.map((p) => p.toString())).toEqual(['modal=create-daemon']);
			expect(topology.followed).toEqual([]);
			scans.unregister();
			modal.unregister();
			topology.unregister();
		});

		it("leaves the tab's list as it was when the path carries no list params", async () => {
			const hosts = trackedList(() => true);
			hosts.list.view = new URLSearchParams('ids=kept');
			const topology = following('topology');

			followAppPath('?view=Application&dependency_tutorial=true#topology');
			await Promise.resolve();

			expect(new URL(href).hash).toBe('#topology');
			expect(hosts.list.view.getAll('ids')).toEqual(['kept']);
			expect(topology.followed.map((p) => p.toString())).toEqual([
				'view=Application&dependency_tutorial=true'
			]);
			hosts.unregister();
			topology.unregister();
		});

		it('stays on the tab on screen for a path with no fragment', () => {
			const modal = following('modal');

			followAppPath('?modal=server-setup', { source: 'setup_tab' });

			expect(new URL(href).hash).toBe('#home');
			expect(modal.followed.map((p) => p.get('source'))).toEqual(['setup_tab']);
			modal.unregister();
		});
	});
});

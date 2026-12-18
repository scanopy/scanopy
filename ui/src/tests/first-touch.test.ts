import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/** A cookie jar behind `document.cookie`: writes set or expire one cookie, reads list them all. */
function cookieJar() {
	const jar = new Map<string, string>();
	return {
		jar,
		document: {
			get cookie() {
				return [...jar].map(([k, v]) => `${k}=${v}`).join('; ');
			},
			set cookie(line: string) {
				const [pair, ...attributes] = line.split('; ');
				const [name, value] = [pair.slice(0, pair.indexOf('=')), pair.slice(pair.indexOf('=') + 1)];
				const expires = attributes.find((a) => a.startsWith('expires='));
				if (expires && new Date(expires.slice(8)).getTime() < Date.now()) jar.delete(name);
				else jar.set(name, value);
			}
		}
	};
}

function memoryStorage(): Storage {
	const items = new Map<string, string>();
	return {
		getItem: (k) => items.get(k) ?? null,
		setItem: (k, v) => void items.set(k, v),
		removeItem: (k) => void items.delete(k),
		clear: () => items.clear(),
		key: (i) => [...items.keys()][i] ?? null,
		get length() {
			return items.size;
		}
	};
}

let jar: Map<string, string>;
let local: Storage;
let session: Storage;

async function openApp(url: string, referrer = '') {
	const parsed = new URL(url);
	vi.stubGlobal('window', {
		location: {
			href: url,
			pathname: parsed.pathname,
			search: parsed.search,
			hostname: parsed.hostname
		}
	});
	const cookies = cookieJar();
	if (jar) for (const [k, v] of jar) cookies.jar.set(k, v);
	jar = cookies.jar;
	vi.stubGlobal('document', {
		referrer,
		get cookie() {
			return cookies.document.cookie;
		},
		set cookie(line: string) {
			cookies.document.cookie = line;
		}
	});
	vi.stubGlobal('localStorage', local);
	vi.stubGlobal('sessionStorage', session);
	vi.resetModules();
	return import('#lib/shared/utils/first-touch.ts');
}

const LINK =
	'https://app.scanopy.net/onboarding?cta_source=scanopy_site&ft_source=test&ft_campaign=attribution_check&ft_referrer=www.google.com&ft_landing=%2Fpricing&ft_at=2026-12-15T10%3A00%3A00.000Z';

describe('first touch', () => {
	beforeEach(() => {
		jar = new Map();
		local = memoryStorage();
		session = memoryStorage();
	});
	afterEach(() => vi.unstubAllGlobals());

	it('sends the ft_* parameters and writes nothing to the device without consent', async () => {
		const ft = await openApp(LINK);
		ft.captureFirstTouch();
		ft.captureLinkedFirstTouch(false);

		expect(ft.resolveFirstTouch(true)).toMatchObject({
			source: 'test',
			campaign: 'attribution_check',
			referrer: 'www.google.com',
			landing_path: '/pricing',
			first_seen_at: '2026-12-15T10:00:00.000Z',
			medium: null
		});
		expect(jar.has(ft.FIRST_TOUCH_COOKIE)).toBe(false);
		for (const storage of [local, session]) {
			for (let i = 0; i < storage.length; i++) {
				expect(storage.getItem(storage.key(i)!)).not.toContain('attribution_check');
			}
		}
	});

	it('keeps the earlier cookie over a later link, and clears it when consent is withdrawn', async () => {
		let ft = await openApp(LINK);
		ft.captureLinkedFirstTouch(true);
		expect(jar.has(ft.FIRST_TOUCH_COOKIE)).toBe(true);

		ft = await openApp('https://app.scanopy.net/onboarding?ft_source=other');
		ft.captureLinkedFirstTouch(true);
		expect(ft.resolveFirstTouch(true)?.source).toBe('test');

		ft.clearFirstTouch();
		expect(jar.has(ft.FIRST_TOUCH_COOKIE)).toBe(false);
		expect(ft.resolveFirstTouch(true)?.source).toBe('other');
	});

	it("falls back to the app's own landing, keeping only an outside referrer's host", async () => {
		const ft = await openApp(
			'https://app.scanopy.net/onboarding?utm_source=newsletter&utm_campaign=dec',
			'https://news.ycombinator.com/item?id=1'
		);
		ft.captureFirstTouch();
		ft.captureLinkedFirstTouch(false);

		expect(ft.resolveFirstTouch(true)).toMatchObject({
			source: 'newsletter',
			campaign: 'dec',
			referrer: 'news.ycombinator.com',
			landing_path: '/onboarding'
		});
	});

	it('sends no first touch for a visit straight to the app or from scanopy.net without tags', async () => {
		for (const referrer of ['', 'https://scanopy.net/pricing']) {
			const ft = await openApp('https://app.scanopy.net/onboarding', referrer);
			ft.captureFirstTouch();
			ft.captureLinkedFirstTouch(false);
			expect(ft.resolveFirstTouch(true)).toBeNull();
		}
	});

	it('sends no first touch without analytics consent, whatever the link carried', async () => {
		const ft = await openApp(LINK);
		ft.captureFirstTouch();
		ft.captureLinkedFirstTouch(false);
		expect(ft.resolveFirstTouch(false)).toBeNull();
	});
});

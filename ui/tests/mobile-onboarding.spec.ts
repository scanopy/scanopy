import { test, expect, type Page, type BrowserContext, type Locator } from '@playwright/test';
import { mkdirSync } from 'node:fs';
import en from '../../messages/en.json' with { type: 'json' };
import useCases from '../src/lib/data/use-cases.json' with { type: 'json' };
import setupItems from '../src/lib/data/setup-items.json' with { type: 'json' };
import signupIntents from '../src/lib/data/signup-intents.json' with { type: 'json' };

/**
 * Onboarding at phone sizes: every signup step, auth modal and first-run Setup modal fits the
 * screen. Each surface fails on horizontal overflow, an element that pokes out of the modal
 * panel, a modal header whose title or logo overlaps another part of it, the signup step pill
 * overlapping the panel or wrapping its step count, a footer button outside the screen, a tap
 * target under 44 px, and a focused field or footer button hidden behind an on-screen keyboard
 * (simulated by shortening the viewport).
 *
 * Needs the UI dev server and a live backend. Signup runs signed out against a mocked
 * `/api/config` (org cap off, cloud or self-hosted), so it creates no org. It stops before the
 * final Create Account. The first-run tests need a session from a logged-in browser and mock
 * `/api/v1/setup` so every Setup row that opens a modal is open. Advancing the daemon wizard to
 * Install provisions a daemon, which the test deletes afterwards.
 *
 *   SESSION_ID=<session> SCREENSHOT_DIR=/tmp/shots PW_BASE_URL=http://localhost:5173 \
 *     npx playwright test tests/mobile-onboarding.spec.ts --project=chromium
 */

const VIEWPORTS = [
	{ name: '360x780', width: 360, height: 780 },
	{ name: '390x844', width: 390, height: 844 },
	{ name: '430x932', width: 430, height: 932 },
	{ name: '360x640', width: 360, height: 640 },
	{ name: '740x360', width: 740, height: 360 },
	// Desktop runs every check too, and its screenshots are the before/after comparison.
	{ name: '1440x900', width: 1440, height: 900 }
];

/** The smallest tap target, in CSS pixels, on a touch screen. */
const MIN_TAP = 44;
/** Height an on-screen keyboard takes from a phone's viewport. */
const KEYBOARD = 300;
/** How far iOS pans the page up toward a focused field low on the screen. */
const PAN = 120;

const SHOT_DIR = process.env.SCREENSHOT_DIR;
const SESSION_ID = process.env.SESSION_ID;

const STEP_PATTERN = new RegExp(
	'^' + en.onboarding_stepProgress.replace('{current}', '\\d+').replace('{total}', '\\d+') + '$'
);

function useCaseName(id: string): string {
	return useCases.find((u) => u.id === id)!.name;
}

function intentName(id: string): string {
	return signupIntents.find((i) => i.id === id)!.name;
}

function setupItemName(id: string): string {
	return setupItems.find((s) => s.id === id)!.name;
}

/** The label of the button on a Setup row, from the step's metadata. */
function setupItemAction(id: string): string {
	return setupItems.find((s) => s.id === id)!.metadata.action_label;
}

type ConfigOverride = Record<string, unknown>;

/**
 * Serves `url` with `override` laid over the backend answer's `data`. The browser's conditional
 * headers are dropped so the backend answers in full rather than with an empty 304.
 */
async function overrideData(page: Page, url: string, override: Record<string, unknown>) {
	await page.route(url, async (route) => {
		const headers = { ...route.request().headers() };
		delete headers['if-none-match'];
		delete headers['if-modified-since'];
		let response;
		let text: string;
		try {
			response = await route.fetch({ headers });
			text = await response.text();
		} catch {
			// The page navigated away or closed mid-request.
			return;
		}
		let body: { data?: Record<string, unknown> } | null = null;
		try {
			body = JSON.parse(text);
		} catch {
			// Not JSON: pass it through untouched.
		}
		if (!body?.data) return route.fulfill({ response, body: text });
		body.data = { ...body.data, ...override };
		await route.fulfill({ response, json: body });
	});
}

function mockConfig(page: Page, override: ConfigOverride) {
	return overrideData(page, '**/api/config', override);
}

function mockCurrentUser(page: Page, override: Record<string, unknown>) {
	return overrideData(page, '**/api/auth/me', override);
}

const CLOUD = {
	deployment_type: 'cloud',
	license_signing_available: true,
	org_limit_reached: false
};
const COMMUNITY = { deployment_type: 'community', org_limit_reached: false };

interface Measured {
	problems: string[];
}

/**
 * Measures the topmost open modal (and the signup step pill, when shown) in the page and
 * returns every layout problem found. Runs in the browser.
 */
function measure(args: { stepPattern: string; minTap: number; touch: boolean }): Measured {
	const problems: string[] = [];
	const vw = window.innerWidth;
	const vh = window.innerHeight;
	const describe = (el: Element) => {
		const text = (el.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 40);
		const label = el.getAttribute('aria-label');
		return `<${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}> "${label ?? text}"`;
	};
	const visible = (el: Element) => {
		const r = el.getBoundingClientRect();
		if (r.width <= 1 || r.height <= 1) return false;
		const style = getComputedStyle(el);
		return (
			style.visibility !== 'hidden' &&
			style.display !== 'none' &&
			!el.closest('[aria-hidden="true"]')
		);
	};
	const intersects = (a: DOMRect, b: DOMRect) =>
		a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1;

	if (document.documentElement.scrollWidth > vw + 1) {
		problems.push(`page scrolls sideways: ${document.documentElement.scrollWidth}px in ${vw}px`);
	}

	const panels = [...document.querySelectorAll('.modal-container')].filter(visible);
	const panel = panels[panels.length - 1];
	if (!panel) {
		problems.push('no open modal');
		return { problems };
	}
	const p = panel.getBoundingClientRect();
	if (p.left < -1 || p.right > vw + 1)
		problems.push(`panel spans ${p.left}..${p.right} of ${vw}px`);
	if (p.top < -1 || p.bottom > vh + 1)
		problems.push(`panel spans ${p.top}..${p.bottom} of ${vh}px tall`);

	// Content that pokes out of the panel sideways, unless a scroller inside the panel holds it.
	for (const el of panel.querySelectorAll('*')) {
		if (!visible(el)) continue;
		const r = el.getBoundingClientRect();
		if (r.right <= p.right + 1 && r.left >= p.left - 1) continue;
		let scroller: Element | null = el.parentElement;
		while (scroller && scroller !== panel) {
			const ox = getComputedStyle(scroller).overflowX;
			if (ox === 'auto' || ox === 'scroll') break;
			scroller = scroller.parentElement;
		}
		if (scroller && scroller !== panel) continue;
		problems.push(
			`${describe(el)} spills out of the panel (${Math.round(r.left)}..${Math.round(r.right)})`
		);
	}

	// The header: title inside it, nothing in it overlapping the title, the title unclipped.
	const header = panel.querySelector('.modal-header');
	const title = panel.querySelector('#modal-title');
	if (header && title && visible(title)) {
		const h = header.getBoundingClientRect();
		const t = title.getBoundingClientRect();
		if (
			t.top < h.top - 1 ||
			t.bottom > h.bottom + 1 ||
			t.left < h.left - 1 ||
			t.right > h.right + 1
		) {
			problems.push(
				`title draws outside the header (title ${Math.round(t.top)}..${Math.round(t.bottom)}, header ${Math.round(h.top)}..${Math.round(h.bottom)})`
			);
		}
		if (title.scrollWidth > title.clientWidth + 1) problems.push('title is truncated');
		for (const el of header.querySelectorAll('img, svg, button')) {
			if (!visible(el) || el.contains(title) || title.contains(el)) continue;
			if (intersects(el.getBoundingClientRect(), t))
				problems.push(`${describe(el)} overlaps the title`);
		}
	}

	// The step pill and the line under it: clear of the panel, the count on one line.
	const stepPattern = new RegExp(args.stepPattern);
	const stepText = [...document.querySelectorAll('span')].find((s) =>
		stepPattern.test((s.textContent ?? '').trim())
	);
	if (stepText && visible(stepText)) {
		const group =
			stepText.closest('[data-onboarding-progress]') ?? stepText.parentElement!.parentElement!;
		const g = group.getBoundingClientRect();
		if (intersects(g, p))
			problems.push(
				`step pill (${Math.round(g.top)}..${Math.round(g.bottom)}) overlaps the panel (top ${Math.round(p.top)})`
			);
		const lineHeight = parseFloat(getComputedStyle(stepText).lineHeight) || 20;
		if (stepText.getBoundingClientRect().height > lineHeight * 1.5)
			problems.push('step count wraps');
		for (const el of group.querySelectorAll('button')) {
			const r = el.getBoundingClientRect();
			if (args.touch && Math.min(r.width, r.height) < args.minTap) {
				problems.push(
					`tap target ${describe(el)} is ${Math.round(r.width)}x${Math.round(r.height)}`
				);
			}
		}
	}

	// Footer buttons sit on screen.
	for (const el of panel.querySelectorAll('.modal-footer button')) {
		if (!visible(el)) continue;
		const r = el.getBoundingClientRect();
		if (r.top < -1 || r.bottom > vh + 1)
			problems.push(
				`footer ${describe(el)} is off screen (${Math.round(r.top)}..${Math.round(r.bottom)})`
			);
	}

	// Tap targets: buttons, links and selects in the panel, on a touch screen. A link inside a
	// line of text takes the line's height; it is exempt, as WCAG 2.5.8 exempts inline targets.
	if (args.touch) {
		for (const el of panel.querySelectorAll(
			'button, a[href], select, input[type="checkbox"], input[type="radio"]'
		)) {
			if (!visible(el)) continue;
			if (el.matches('a') && getComputedStyle(el).display === 'inline') continue;
			if (el.matches('button') && getComputedStyle(el).display === 'inline') continue;
			// A checkbox inside a label takes the label's area.
			const target = el.matches('input') ? (el.closest('label') ?? el) : el;
			const r = target.getBoundingClientRect();
			if (Math.min(r.width, r.height) < args.minTap - 0.5) {
				problems.push(
					`tap target ${describe(el)} is ${Math.round(r.width)}x${Math.round(r.height)}`
				);
			}
		}
	}

	return { problems };
}

/** The viewport-sized name of the current test's viewport, for screenshot names. */
function sizeName(page: Page): string {
	const v = page.viewportSize()!;
	return `${v.width}x${v.height}`;
}

async function screenshot(page: Page, surface: string) {
	if (!SHOT_DIR) return;
	mkdirSync(SHOT_DIR, { recursive: true });
	await page.screenshot({ path: `${SHOT_DIR}/${surface}--${sizeName(page)}.png` });
}

/** Checks the topmost open modal fits, screenshots it, and records any problem against `surface`. */
async function audit(page: Page, surface: string) {
	await page.locator('.modal-container').last().waitFor({ state: 'visible' });
	// Let entry transitions settle.
	await page.waitForTimeout(300);
	// Phone widths and short landscape screens: the app's `compact` variant.
	const touch = page.viewportSize()!.width < 640 || page.viewportSize()!.height < 480;
	const { problems } = await page.evaluate(measure, {
		stepPattern: STEP_PATTERN.source,
		minTap: MIN_TAP,
		touch
	});
	await screenshot(page, surface);
	expect.soft(problems, `${surface} at ${sizeName(page)}`).toEqual([]);
}

/**
 * With `field` focused, opens an on-screen keyboard the way a phone does and checks the field and
 * the footer's buttons are above it. A phone keyboard shrinks only the visual viewport, leaving the
 * layout viewport (and every fixed element) its full height, so this shrinks `visualViewport`
 * rather than the window. The page must bring the field into view itself.
 */
async function auditKeyboard(page: Page, surface: string, field: Locator) {
	if (page.viewportSize()!.width >= 640) return;
	await field.focus();
	// iOS also pans the page up toward the focused field: `offsetTop` is that pan.
	await page.evaluate(
		([keyboard, pan]) => {
			const viewport = window.visualViewport!;
			const layoutHeight = document.documentElement.clientHeight;
			Object.defineProperty(viewport, 'height', {
				configurable: true,
				get: () => layoutHeight - keyboard
			});
			// iOS reports the visible height as `innerHeight` too.
			Object.defineProperty(window, 'innerHeight', {
				configurable: true,
				get: () => layoutHeight - keyboard
			});
			Object.defineProperty(viewport, 'offsetTop', { configurable: true, get: () => pan });
			viewport.dispatchEvent(new Event('resize'));
			// Stands in for the keyboard in the screenshot.
			const keys = document.createElement('div');
			keys.id = 'fake-keyboard';
			keys.style.cssText = `position:fixed;left:0;right:0;top:${pan + layoutHeight - keyboard}px;height:${keyboard}px;background:rgba(120,120,120,.85);z-index:9999;pointer-events:none`;
			document.body.append(keys);
		},
		[KEYBOARD, PAN] as const
	);
	await page.waitForTimeout(400);
	const problems = await field.evaluate((el) => {
		const out: string[] = [];
		// The visible area, in layout coordinates.
		const top = window.visualViewport!.offsetTop;
		const visible = top + window.visualViewport!.height;
		const r = el.getBoundingClientRect();
		if (r.top < top || r.bottom > visible) {
			out.push(
				`focused field is under the keyboard (${Math.round(r.top)}..${Math.round(r.bottom)}, keyboard from ${Math.round(visible)})`
			);
		}
		const panel = el.closest('.modal-container');
		for (const b of panel?.querySelectorAll('.modal-footer button') ?? []) {
			const br = b.getBoundingClientRect();
			if (br.height > 0 && (br.top < top || br.bottom > visible)) {
				out.push(
					`footer "${(b.textContent ?? '').trim()}" is under the keyboard (${Math.round(br.top)}..${Math.round(br.bottom)}, keyboard from ${Math.round(visible)})`
				);
			}
		}
		return out;
	});
	await screenshot(page, `${surface}-keyboard`);
	expect.soft(problems, `${surface} with keyboard at ${sizeName(page)}`).toEqual([]);
	await page.evaluate(() => {
		document.getElementById('fake-keyboard')?.remove();
		const viewport = window.visualViewport!;
		delete (viewport as unknown as { height?: number }).height;
		delete (viewport as unknown as { offsetTop?: number }).offsetTop;
		delete (window as unknown as { innerHeight?: number }).innerHeight;
		viewport.dispatchEvent(new Event('resize'));
	});
	await page.waitForTimeout(200);
}
/** Clicks the topmost modal's button labelled `label`. From `md` the name also holds its key chip. */
async function primary(page: Page, label: string) {
	const name = new RegExp('^' + label.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '(\\s|$)');
	await page.locator('.modal-container').last().getByRole('button', { name }).click();
}

async function startSignup(page: Page, config: ConfigOverride) {
	await mockConfig(page, config);
	await page.goto('/onboarding');
}

/** From the intents step, ticks one intent and continues to the setup step. */
async function throughIntents(page: Page) {
	// `check`, not a click: going back to this step keeps the earlier answer ticked.
	await page.getByRole('checkbox', { name: intentName('current_diagram') }).check();
	await primary(page, en.common_continue);
}

async function addSession(context: BrowserContext) {
	await context.addCookies([
		{ name: 'session_id', value: SESSION_ID ?? '', domain: 'localhost', path: '/' }
	]);
}

/** Every Setup row that opens a modal, open. */
async function mockSetupList(page: Page) {
	const items = [
		{ type: 'InstallDaemon' },
		{ type: 'AnswerProfile' },
		{ type: 'AnswerReferralSource' },
		{ type: 'InviteTeam' },
		{ type: 'MultiSite' },
		{ type: 'ApiKeys' },
		{ type: 'Share' }
	];
	await page.route('**/api/v1/setup', (route) =>
		route.fulfill({
			json: {
				success: true,
				data: items.map((item) => ({ state: 'Open', alerts_when_stuck: false, item }))
			}
		})
	);
}

/** Opens the Setup row named `itemId` whose action reads `action`. */
async function openSetupRow(page: Page, itemId: string) {
	// A hash-only change doesn't reload, and the previous row's modal would still be open.
	await page.goto('/#setup');
	await page.reload();
	await page
		.locator(`button[aria-label="${setupItemName(itemId)}: ${setupItemAction(itemId)}"]`)
		.click();
}

for (const vp of VIEWPORTS) {
	test.describe(`onboarding at ${vp.name}`, () => {
		test.use({ viewport: { width: vp.width, height: vp.height } });

		test('cloud signup, every step and branch', async ({ page }) => {
			await startSignup(page, CLOUD);
			await audit(page, 'signup-hosting');
			await page.getByText(en.onboarding_hostingCloudLabel, { exact: true }).click();

			await audit(page, 'signup-use-case');
			await page.getByText(useCaseName('other'), { exact: true }).click();
			const other = page.locator('#use-case-other');
			await other.waitFor();
			await audit(page, 'signup-use-case-other');
			await auditKeyboard(page, 'signup-use-case-other', other);
			await other.fill('Mapping a school district');
			await primary(page, en.common_continue);

			await audit(page, 'signup-intents');
			// "Something else" opens a text field inside its card.
			await page.getByRole('checkbox', { name: intentName('other') }).check();
			const intentOther = page.locator('#intent-other');
			await intentOther.waitFor();
			await audit(page, 'signup-intents-other');
			await auditKeyboard(page, 'signup-intents-other', intentOther);
			await intentOther.fill('Inventory for audits');
			await primary(page, en.common_continue);

			const orgName = page.locator('#organizationName');
			await orgName.waitFor();
			await orgName.focus();
			await orgName.blur();
			await audit(page, 'signup-org-sites-error');
			await auditKeyboard(page, 'signup-org-sites', page.locator('#site-0'));
			await orgName.fill('Mobile Check');
			await page.locator('#site-0').fill('Main office');
			await primary(page, en.common_continue);

			await audit(page, 'signup-register-method');
			await page.locator('#terms').check();
			await page.getByRole('button', { name: en.auth_continueWithEmail }).click();
			const email = page.locator('#email');
			await email.waitFor();
			await email.fill('not-an-email');
			await email.blur();
			await audit(page, 'signup-register-email-error');
			await auditKeyboard(page, 'signup-register-email', email);

			await page.route('**/api/auth/check-email', (route) =>
				route.fulfill({ json: { success: true, data: { available: false } } })
			);
			await email.fill('taken@example.com');
			await primary(page, en.common_continue);
			await page.getByText(en.auth_emailAlreadyInUse).waitFor();
			await audit(page, 'signup-register-email-in-use');

			await page.unroute('**/api/auth/check-email');
			await page.route('**/api/auth/check-email', (route) =>
				route.fulfill({ json: { success: true, data: { available: true } } })
			);
			await email.fill('mobile-onboarding@example.com');
			await primary(page, en.common_continue);
			const password = page.locator('input[type="password"]').first();
			await password.waitFor();
			await password.focus();
			await password.blur();
			await audit(page, 'signup-register-password-error');
			await auditKeyboard(page, 'signup-register-password', password);
		});

		test('cloud signup, each use case to its setup step', async ({ page }) => {
			await startSignup(page, CLOUD);
			await page.getByText(en.onboarding_hostingCloudLabel, { exact: true }).click();
			for (const id of ['internal_it', 'msp']) {
				await page.getByText(useCaseName(id), { exact: true }).click();
				await throughIntents(page);
				await page.locator('#organizationName').waitFor();
				await audit(page, `signup-org-sites-${id}`);
				// Back to the use-case step through the pill.
				await page.getByRole('button', { name: en.common_goBack }).click();
				await page.getByRole('button', { name: en.common_goBack }).click();
			}
			// A home network ends the Cloud sign-up at the Community pointer.
			await page.getByText(useCaseName('homelab'), { exact: true }).click();
			await page.getByText(en.onboarding_cloudBusinessOnlyTitle, { exact: true }).waitFor();
			await audit(page, 'signup-cloud-business-only');
		});

		test('self-hosted license signup on cloud', async ({ page }) => {
			await startSignup(page, CLOUD);
			await page.getByText(en.onboarding_hostingSelfHostedLabel, { exact: true }).click();
			await page.getByText(useCaseName('internal_it'), { exact: true }).click();
			await throughIntents(page);
			await page.locator('#organizationName').waitFor();
			await audit(page, 'signup-license-org');
		});

		test('self-hosted community signup', async ({ page }) => {
			await startSignup(page, COMMUNITY);
			await page.getByText(useCaseName('internal_it'), { exact: true }).click();
			await audit(page, 'signup-community-commercial-notice');
		});

		test('org limit gate', async ({ page }) => {
			await startSignup(page, { deployment_type: 'community', org_limit_reached: true });
			await audit(page, 'org-limit');
		});

		test('invite signup', async ({ page }) => {
			await mockConfig(page, CLOUD);
			await page.goto('/onboarding?invited_by=Ada%20Lovelace&org_name=Analytical%20Engines');
			await audit(page, 'signup-invite');
		});

		test('login, forgot and reset password', async ({ page }) => {
			// The reset-password link shows only on a server that sends email.
			await mockConfig(page, { has_email_service: true });
			await page.goto('/login');
			await audit(page, 'login');
			await page.getByRole('button', { name: en.auth_signInWithEmail }).click();
			const email = page.locator('#email');
			await email.waitFor();
			await audit(page, 'login-email');
			await auditKeyboard(page, 'login-email', email);
			await page.getByRole('button', { name: en.auth_resetPassword, exact: true }).click();
			await audit(page, 'forgot-password');
			await auditKeyboard(page, 'forgot-password', page.locator('.modal-container input').first());

			await page.goto('/login?token=mobile-check');
			await audit(page, 'reset-password');
			await auditKeyboard(page, 'reset-password', page.locator('.modal-container input').first());
		});

		test.describe('first run', () => {
			test.skip(!SESSION_ID, 'needs SESSION_ID from a logged-in browser');

			test.beforeEach(async ({ page, context }) => {
				await addSession(context);
				await mockSetupList(page);
			});

			test('Setup list and the modals its rows open', async ({ page }) => {
				await page.goto('/#setup');
				await page.locator(`button[aria-label^="${setupItemName('InstallDaemon')}:"]`).waitFor();
				const overflow = await page.evaluate(
					() => document.documentElement.scrollWidth - window.innerWidth
				);
				await screenshot(page, 'home-setup');
				expect.soft(overflow, `home setup scrolls sideways at ${vp.name}`).toBeLessThanOrEqual(1);

				await openSetupRow(page, 'AnswerProfile');
				await audit(page, 'setup-profile');

				await openSetupRow(page, 'AnswerReferralSource');
				await page.locator('#referral-source').selectOption('other');
				await audit(page, 'setup-referral-other');
				await auditKeyboard(page, 'setup-referral-other', page.locator('#referral-source-other'));

				await openSetupRow(page, 'InviteTeam');
				await audit(page, 'setup-invite');

				await openSetupRow(page, 'MultiSite');
				await audit(page, 'setup-site');
				await auditKeyboard(page, 'setup-site', page.locator('.modal-container input').first());

				await openSetupRow(page, 'ApiKeys');
				await audit(page, 'setup-api-key');

				await openSetupRow(page, 'Share');
				await audit(page, 'setup-share');
			});

			test('daemon wizard, every step', async ({ page }) => {
				let provisioned: string | null = null;
				page.on('response', async (response) => {
					if (response.url().endsWith('/api/v1/daemons/provision') && response.ok()) {
						provisioned = (await response.json()).data?.daemon?.id ?? null;
					}
				});
				try {
					await openSetupRow(page, 'InstallDaemon');
					await audit(page, 'daemon-configure');
					await auditKeyboard(
						page,
						'daemon-configure',
						page.locator('.modal-container input[type="text"]').first()
					);
					await primary(page, en.common_next);
					await page.waitForTimeout(500);
					await audit(page, 'daemon-integrations');
					// The step's one footer action goes on to Install, which provisions the daemon.
					await page.locator('.modal-container .modal-footer button').last().click();
					await page.waitForTimeout(1500);
					await audit(page, 'daemon-install');
				} finally {
					if (provisioned) await page.request.delete(`/api/v1/daemons/${provisioned}`);
				}
			});

			test('server setup on a self-hosted license plan', async ({ page }) => {
				await mockConfig(page, CLOUD);
				await overrideData(page, '**/api/v1/organizations/current', {
					plan: {
						type: 'SelfHostedStandard',
						base_cents: 0,
						rate: 'Month',
						trial_days: 0,
						seat_cents: null,
						site_cents: null,
						host_cents: null,
						included_seats: 1,
						included_sites: 1,
						included_hosts: null,
						included_orgs: 1
					},
					plan_status: 'trialing',
					license_checkin_at: null
				});
				await page.goto('/?modal=server-setup');
				await audit(page, 'server-setup');
				await auditKeyboard(page, 'server-setup', page.locator('.modal-container input').first());
			});

			test('terms and email verification gates', async ({ page }) => {
				await mockCurrentUser(page, { terms_acceptance_required: true });
				await page.goto('/');
				await audit(page, 'terms-acceptance');

				await page.unroute('**/api/auth/me');
				await mockCurrentUser(page, {
					terms_acceptance_required: false,
					email_verification_required: true
				});
				await page.goto('/');
				await audit(page, 'email-verification-gate');
				const change = page.locator('#newEmail');
				if (await change.count()) await auditKeyboard(page, 'email-verification-gate', change);
			});

			test('email verification notice in the invite modal', async ({ page }) => {
				await mockConfig(page, { has_email_service: true });
				await mockCurrentUser(page, { email_verified: false });
				await openSetupRow(page, 'InviteTeam');
				await audit(page, 'setup-invite-unverified');
			});
		});
	});
}

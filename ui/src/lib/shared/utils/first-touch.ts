import type { PostHog } from 'posthog-js';
import type { components } from '#lib/api/schema';
import { deleteCookie, getCookie, setCookie } from '#lib/shared/utils/cookies.ts';
import { sanitizeUrl } from '#lib/shared/utils/telemetry-redaction.ts';

/**
 * First-touch / session-entry attribution capture.
 *
 * PostHog initializes opted-out behind the GDPR banner, so the landing
 * pageview (the only event carrying UTM params) is normally dropped. This
 * module snapshots attribution data at app boot — before any auth redirect
 * can strip the query string — and feeds it to PostHog once capturing
 * becomes active. Nothing is sent anywhere until the user opts in.
 */

const FIRST_TOUCH_KEY = 'scanopy_first_touch';
const SESSION_ENTRY_KEY = 'scanopy_session_entry';
const LANDING_PAGEVIEW_DROPPED_KEY = 'scanopy_landing_pageview_dropped';

export const UTM_PARAMS = [
	'utm_source',
	'utm_medium',
	'utm_campaign',
	'utm_term',
	'utm_content'
] as const;
export const CLICK_ID_PARAMS = [
	'gclid',
	'fbclid',
	'msclkid',
	'ttclid',
	'li_fat_id',
	'twclid'
] as const;

export interface AttributionSnapshot {
	landing_url: string;
	landing_path: string;
	referrer: string;
	ts: string;
	utm_source?: string;
	utm_medium?: string;
	utm_campaign?: string;
	utm_term?: string;
	utm_content?: string;
	gclid?: string;
	fbclid?: string;
	msclkid?: string;
	ttclid?: string;
	li_fat_id?: string;
	twclid?: string;
}

function buildSnapshot(): AttributionSnapshot {
	const snapshot: AttributionSnapshot = {
		landing_url: sanitizeUrl(window.location.href),
		landing_path: window.location.pathname,
		referrer: document.referrer,
		ts: new Date().toISOString()
	};
	const params = new URLSearchParams(window.location.search);
	for (const key of [...UTM_PARAMS, ...CLICK_ID_PARAMS]) {
		const value = params.get(key);
		if (value) snapshot[key] = value;
	}
	return snapshot;
}

function readSnapshot(storage: Storage, key: string): AttributionSnapshot | null {
	const raw = storage.getItem(key);
	if (!raw) return null;
	try {
		return JSON.parse(raw) as AttributionSnapshot;
	} catch {
		return null;
	}
}

/**
 * Snapshot landing data at app boot. Set-once per browser (first touch) and
 * set-once per tab session (session entry). Call as early as possible —
 * before the auth-check redirects can rewrite the URL.
 */
export function captureFirstTouch() {
	if (typeof window === 'undefined') return;
	try {
		const snapshot = buildSnapshot();
		if (!localStorage.getItem(FIRST_TOUCH_KEY)) {
			localStorage.setItem(FIRST_TOUCH_KEY, JSON.stringify(snapshot));
		}
		if (!sessionStorage.getItem(SESSION_ENTRY_KEY)) {
			sessionStorage.setItem(SESSION_ENTRY_KEY, JSON.stringify(snapshot));
		}
	} catch {
		// Storage unavailable (private mode quota, disabled cookies) — attribution is best-effort
	}
}

export function getFirstTouch(): AttributionSnapshot | null {
	if (typeof localStorage === 'undefined') return null;
	return readSnapshot(localStorage, FIRST_TOUCH_KEY);
}

export function getSessionEntry(): AttributionSnapshot | null {
	if (typeof sessionStorage === 'undefined') return null;
	return readSnapshot(sessionStorage, SESSION_ENTRY_KEY);
}

/**
 * Record that this session's real landing $pageview was discarded because
 * PostHog initialized opted-out. Read back when the user opts in so the
 * pageview can be replayed with the true landing URL.
 */
export function markLandingPageviewDropped() {
	if (typeof sessionStorage === 'undefined') return;
	sessionStorage.setItem(LANDING_PAGEVIEW_DROPPED_KEY, '1');
}

/**
 * Extract campaign params (UTMs + click IDs) from a snapshot, without the
 * landing URL/referrer/timestamp fields.
 */
export function campaignParams(snapshot: AttributionSnapshot): Record<string, string> {
	const out: Record<string, string> = {};
	for (const key of [...UTM_PARAMS, ...CLICK_ID_PARAMS]) {
		const value = snapshot[key];
		if (value) out[key] = value;
	}
	return out;
}

/**
 * Feed stored attribution to PostHog. Call whenever capturing becomes active:
 * on opt-in from the consent banner, or at load for already-consented visitors.
 * - Registers session-entry campaign params as super properties.
 * - Replays the landing $pageview if it was dropped earlier this session.
 */
export function applyAttributionToPosthog(posthog: PostHog) {
	const entry = getSessionEntry();
	if (!entry) return;

	const params = campaignParams(entry);
	if (Object.keys(params).length > 0) {
		// Session-scoped: plain register() would persist stale campaign params
		// onto every future session's events.
		posthog.register_for_session(params);
	}

	if (
		typeof sessionStorage !== 'undefined' &&
		sessionStorage.getItem(LANDING_PAGEVIEW_DROPPED_KEY)
	) {
		sessionStorage.removeItem(LANDING_PAGEVIEW_DROPPED_KEY);
		posthog.capture('$pageview', {
			$current_url: entry.landing_url,
			$referrer: entry.referrer || '$direct'
		});
	}
}

/**
 * The visit that first brought someone to scanopy.net, sent with the signup (`/api/auth/setup`).
 *
 * scanopy.net captures it on a visitor's first page load and adds it to every link to the app as
 * `ft_*` parameters. With analytics consent it also keeps it in the `scanopy_first_touch` cookie
 * on `.scanopy.net`, which the app reads too. The app resolves it from, in order: that cookie, the
 * `ft_*` parameters on the URL it was opened with (held in memory only), and its own landing
 * snapshot above.
 */
export type FirstTouch = components['schemas']['FirstTouch'];

export const FIRST_TOUCH_COOKIE = 'scanopy_first_touch';
const FIRST_TOUCH_COOKIE_DAYS = 90;

/** The first touch as the website writes it, in the cookie and as `ft_<key>` parameters. */
interface SiteFirstTouch {
	source?: string;
	medium?: string;
	campaign?: string;
	content?: string;
	referrer?: string;
	landing?: string;
	at?: string;
}
const SITE_FIRST_TOUCH_KEYS = [
	'source',
	'medium',
	'campaign',
	'content',
	'referrer',
	'landing',
	'at'
] as const satisfies readonly (keyof SiteFirstTouch)[];

/** From the `ft_*` parameters the app was opened with. Never written to the device without consent. */
let linkedFirstTouch: SiteFirstTouch | null = null;

function nonEmpty(touch: SiteFirstTouch): SiteFirstTouch | null {
	return Object.values(touch).some(Boolean) ? touch : null;
}

function fromParams(params: URLSearchParams): SiteFirstTouch | null {
	const touch: SiteFirstTouch = {};
	for (const key of SITE_FIRST_TOUCH_KEYS) {
		const value = params.get(`ft_${key}`);
		if (value) touch[key] = value;
	}
	return nonEmpty(touch);
}

function fromCookie(): SiteFirstTouch | null {
	const raw = getCookie(FIRST_TOUCH_COOKIE);
	if (!raw) return null;
	try {
		const parsed = JSON.parse(raw) as Record<string, unknown>;
		const touch: SiteFirstTouch = {};
		for (const key of SITE_FIRST_TOUCH_KEYS) {
			const value = parsed[key];
			if (typeof value === 'string' && value) touch[key] = value;
		}
		return nonEmpty(touch);
	} catch {
		return null;
	}
}

/** The referring site's host, or nothing when it is one of our own. */
function externalReferrerHost(referrer: string): string | undefined {
	try {
		const host = new URL(referrer).hostname;
		const own = host === 'scanopy.net' || host.endsWith('.scanopy.net');
		return host && !own && host !== window.location.hostname ? host : undefined;
	} catch {
		return undefined;
	}
}

/** The app's own landing snapshot, for a visitor who reached the app without passing the site. */
/**
 * The app's own landing as a first touch, when it came from a campaign or another site. A visit
 * typed or bookmarked straight to the app has no first touch.
 */
function fromSnapshot(snapshot: AttributionSnapshot): SiteFirstTouch | null {
	const referrer = snapshot.referrer ? externalReferrerHost(snapshot.referrer) : undefined;
	const source = snapshot.utm_source;
	const campaign = snapshot.utm_campaign;
	if (!source && !campaign && !referrer) return null;
	return {
		source,
		medium: snapshot.utm_medium,
		campaign,
		content: snapshot.utm_content,
		referrer,
		landing: snapshot.landing_path,
		at: snapshot.ts
	};
}

function ownFirstTouch(): SiteFirstTouch | null {
	if (linkedFirstTouch) return linkedFirstTouch;
	const snapshot = getFirstTouch();
	return snapshot ? fromSnapshot(snapshot) : null;
}

/**
 * Hold the `ft_*` parameters of the URL the app was opened with, and keep them in the cookie when
 * analytics consent is already given. Call at boot, with `captureFirstTouch`.
 */
export function captureLinkedFirstTouch(analyticsConsent: boolean) {
	if (typeof window === 'undefined') return;
	linkedFirstTouch = fromParams(new URLSearchParams(window.location.search));
	if (analyticsConsent) persistFirstTouch();
}

/** Write the first touch to the cookie, unless one exists. Call only with analytics consent. */
export function persistFirstTouch() {
	if (fromCookie()) return;
	const touch = ownFirstTouch();
	if (!touch) return;
	setCookie(FIRST_TOUCH_COOKIE, JSON.stringify(touch), FIRST_TOUCH_COOKIE_DAYS);
}

/** Remove the first-touch cookie. Call when analytics consent is withdrawn. */
export function clearFirstTouch() {
	deleteCookie(FIRST_TOUCH_COOKIE);
}

/**
 * The first touch to send with the signup, or `null` when nothing is known or the visitor hasn't
 * given analytics consent. Without consent nothing is sent, until counsel confirms that the
 * no-consent path (link parameters and the app's own landing, sent once at signup) needs no
 * consent. Their answer brings that path back by dropping the `analyticsConsent` check.
 */
export function resolveFirstTouch(analyticsConsent: boolean): FirstTouch | null {
	if (!analyticsConsent) return null;
	const touch = fromCookie() ?? ownFirstTouch();
	if (!touch) return null;
	return {
		source: touch.source ?? null,
		medium: touch.medium ?? null,
		campaign: touch.campaign ?? null,
		content: touch.content ?? null,
		referrer: touch.referrer ?? null,
		landing_path: touch.landing ?? null,
		first_seen_at: touch.at ?? null
	};
}

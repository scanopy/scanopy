/**
 * Strips network and credential data from what the browser sends to PostHog.
 *
 * Events the app captures go through `trackEvent`, whose property types refuse free text. What
 * posthog-js collects on its own (page URLs, autocapture text, exceptions) has no types, so
 * {@link beforeSend} cleans it at the one point every event leaves the page: it keeps only the
 * posthog-js properties it lists, and cleans every value by its shape rather than its key.
 *
 * `linkifyjs` finds URLs and domain names. IP and MAC addresses are found by cutting the rest
 * into tokens and checking each one's form. Credential values are found by the key in front of
 * them (`password=…`, `Bearer …`).
 */
import * as linkify from 'linkifyjs';
import type { CaptureResult } from 'posthog-js';
import { CLICK_ID_PARAMS, UTM_PARAMS } from '#lib/shared/utils/first-touch.ts';

export const URL_PLACEHOLDER = '<url>';
export const IP_PLACEHOLDER = '<ip>';
export const MAC_PLACEHOLDER = '<mac>';
export const HOSTNAME_PLACEHOLDER = '<hostname>';
export const SECRET_PLACEHOLDER = '<redacted>';

/**
 * Query keys kept on a URL sent to PostHog: campaign attribution, and keys whose values the app
 * sets from its own constants. Every other key, and its value, is dropped. Built on first use:
 * `first-touch.ts` imports this module too.
 */
let allowedQueryKeys: Set<string> | undefined;
const allowedQueryKey = (key: string) =>
	(allowedQueryKeys ??= new Set<string>([
		...UTM_PARAMS,
		...CLICK_ID_PARAMS,
		// The scanopy.net button a visitor clicked through, set by the site from its own constants.
		'cta_source',
		'cta_medium',
		'cta_campaign',
		'cta_content',
		'modal',
		'tab',
		'view',
		'billing_flow',
		'hosting',
		'login_method',
		'error_code'
	])).has(key);

/** Suffixes of names only a private network resolves, which linkify's TLD list doesn't know. */
const PRIVATE_SUFFIXES = [
	'local',
	'lan',
	'home',
	'internal',
	'intranet',
	'corp',
	'localdomain',
	'home.arpa',
	'private'
];

/** `password=…`, `token: …`, `community: "…"`: the key stays, the value goes. */
const SECRET_ASSIGNMENT =
	/\b((?:[a-z_-]*_)?(?:password|passwd|pwd|passphrase|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|community|credentials?|authorization))(\s*[=:]\s*)("[^"]*"|'[^']*'|[^\s,;)]+)/gi;

/** `Bearer <token>` / `Basic <credentials>`. */
const AUTH_SCHEME = /\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}/gi;

/** A run of the characters addresses, MACs and private hostnames are written with. */
const TOKEN = /[A-Za-z0-9.:%/[\]_-]+/g;

/**
 * `url` as sent: scheme, host and path, plus only the allowlisted query keys. A host that is an IP
 * address or a private name becomes a placeholder: a self-hosted UI is often reached by address.
 */
export function sanitizeUrl(url: string): string {
	let parsed: URL;
	try {
		parsed = new URL(url);
	} catch {
		return redact(url);
	}
	const kept = new URLSearchParams();
	for (const [key, value] of parsed.searchParams) {
		if (allowedQueryKey(key)) kept.append(key, value);
	}
	const query = kept.toString();
	const hash = /^#[\w-]*$/.test(parsed.hash) ? parsed.hash : '';
	return `${parsed.protocol}//${redactHost(parsed.host)}${parsed.pathname}${query ? `?${query}` : ''}${hash}`;
}

/** `host` or `host:port`, with an IP address or private name replaced and a public domain kept. */
function redactHost(host: string): string {
	const name = host.replace(/:\d+$/, '').replace(/^\[|\]$/g, '');
	if (isIp(host) || isIp(name)) return IP_PLACEHOLDER;
	// A name with no dot (`nas`, `localhost`) only resolves on a private network.
	return !name.includes('.') || isPrivateHostname(name) ? HOSTNAME_PLACEHOLDER : host;
}

/**
 * `text` with every URL, domain name, IP address or CIDR, MAC address and credential value
 * replaced by a placeholder. Email addresses are left whole.
 */
export function redact(text: string): string {
	let out = redactLinks(text);
	out = out.replace(AUTH_SCHEME, (_match, scheme: string) => `${scheme} ${SECRET_PLACEHOLDER}`);
	out = out.replace(SECRET_ASSIGNMENT, (match, key: string, separator: string, value: string) =>
		value.startsWith('<') ? match : `${key}${separator}${SECRET_PLACEHOLDER}`
	);
	return out.replace(TOKEN, redactToken);
}

function redactLinks(text: string): string {
	let out = '';
	let cursor = 0;
	for (const link of linkify.find(text)) {
		if (link.type !== 'url') continue;
		out += text.slice(cursor, link.start);
		out += /^[a-z][a-z0-9+.-]*:\/\//i.test(link.value)
			? URL_PLACEHOLDER
			: isIp(link.value.split(/[/?#]/)[0])
				? IP_PLACEHOLDER
				: HOSTNAME_PLACEHOLDER;
		cursor = link.end;
	}
	return out + text.slice(cursor);
}

function redactToken(token: string): string {
	const core = token.replace(/[.:,\]/]+$/, '');
	const trailing = token.slice(core.length);
	const start = core.replace(/^[[/]+/, '');
	const leading = core.slice(0, core.length - start.length);
	const whole = classify(start);
	if (whole) return `${leading}${whole}${trailing}`;
	// `ip:10.0.0.1`, `via/10.0.0.0/8`: try the parts between separators.
	let changed = false;
	const rebuilt = start.replace(/[^:/]+/g, (part) => {
		const placeholder = classify(part);
		if (!placeholder) return part;
		changed = true;
		return placeholder;
	});
	return changed ? `${leading}${rebuilt}${trailing}` : token;
}

function classify(token: string): string | null {
	if (!token) return null;
	if (isIp(token)) return IP_PLACEHOLDER;
	if (isMac(token)) return MAC_PLACEHOLDER;
	if (isPrivateHostname(token)) return HOSTNAME_PLACEHOLDER;
	return null;
}

function isIpv4(text: string): boolean {
	const octets = text.split('.');
	return (
		octets.length === 4 &&
		octets.every(
			(o) => /^\d{1,3}$/.test(o) && Number(o) <= 255 && (o === '0' || !o.startsWith('0'))
		)
	);
}

function isIpv6(text: string): boolean {
	if (!text.includes(':') || !/^[0-9a-f:.]+$/i.test(text)) return false;
	try {
		new URL(`http://[${text}]/`);
		return true;
	} catch {
		return false;
	}
}

/** An address, a CIDR (`10.0.0.0/8`), a zoned IPv6 (`fe80::1%eth0`), or an address with a port. */
function isIp(token: string): boolean {
	let address = token.replace(/^\[/, '').replace(/\]$/, '');
	address = address.split('%')[0];
	const [host, prefix] = address.split('/');
	if (prefix !== undefined && !/^\d{1,3}$/.test(prefix)) return false;
	if (isIpv4(host) || isIpv6(host)) return true;
	const portMatch = /^(.*?)\]?:(\d{1,5})$/.exec(host);
	return portMatch !== null && (isIpv4(portMatch[1]) || isIpv6(portMatch[1]));
}

/** `aa:bb:cc:dd:ee:ff`, `aa-bb-cc-dd-ee-ff` or Cisco's `aabb.ccdd.eeff`. */
function isMac(token: string): boolean {
	return (
		/^[0-9a-f]{2}([:-])[0-9a-f]{2}(\1[0-9a-f]{2}){4}$/i.test(token) ||
		/^[0-9a-f]{4}\.[0-9a-f]{4}\.[0-9a-f]{4}$/i.test(token)
	);
}

function isPrivateHostname(token: string): boolean {
	const name = token.toLowerCase().replace(/\.$/, '');
	return PRIVATE_SUFFIXES.some(
		(suffix) => name.endsWith(`.${suffix}`) && /^[a-z0-9_-]+(\.[a-z0-9_-]+)+$/.test(name)
	);
}

/**
 * The posthog-js properties PostHog needs for sessions, people, pages, autocapture and
 * exceptions. Any other `$` property is dropped, so a field a new posthog-js version adds is
 * never sent until it is added here.
 */
const POSTHOG_PROPERTIES = new Set([
	// Session and person
	'$session_id',
	'$window_id',
	'$device_id',
	'$pageview_id',
	'$insert_id',
	'$time',
	'$process_person_profile',
	'$is_identified',
	'$user_id',
	'$anon_distinct_id',
	'$groups',
	'$group_type',
	'$group_key',
	'$group_set',
	'$set',
	'$set_once',
	'$lib',
	'$lib_version',
	// Device and environment
	'$browser',
	'$browser_version',
	'$browser_language',
	'$browser_language_prefix',
	'$os',
	'$os_version',
	'$device_type',
	'$timezone',
	'$timezone_offset',
	'$screen_height',
	'$screen_width',
	'$viewport_height',
	'$viewport_width',
	// Page
	'$current_url',
	'$pathname',
	'$referrer',
	'$referring_domain',
	'$session_entry_url',
	'$session_entry_pathname',
	'$session_entry_referrer',
	'$session_entry_referring_domain',
	// Autocapture
	'$event_type',
	'$ce_version',
	'$el_text',
	'$elements',
	'$elements_chain',
	'$external_click_url'
]);

/** Families of posthog-js properties kept whole: page-leave timing, person firsts, exceptions, surveys. */
const POSTHOG_PROPERTY_PREFIXES = ['$prev_pageview_', '$initial_', '$exception_', '$survey_'];

function isKept(key: string): boolean {
	return (
		!key.startsWith('$') ||
		POSTHOG_PROPERTIES.has(key) ||
		POSTHOG_PROPERTY_PREFIXES.some((prefix) => key.startsWith(prefix))
	);
}

/** A quoted value in posthog-js's `$elements_chain` string, such as `text="…"`. */
const CHAIN_VALUE = /="((?:[^"\\]|\\.)*)"/g;

/**
 * `value` with every string in it cleaned by its shape: a URL by {@link sanitizeUrl}, anything
 * else by {@link redact}. Objects and arrays are walked to any depth.
 */
function cleanValue(value: unknown): unknown {
	if (typeof value === 'string') {
		if (value === '$direct') return value;
		return /^https?:\/\//i.test(value) ? sanitizeUrl(value) : redact(value);
	}
	if (Array.isArray(value)) return value.map(cleanValue);
	if (value && typeof value === 'object') {
		return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, cleanValue(v)]));
	}
	return value;
}

/** A property's value as sent. Two property shapes need their own rule; the rest are walked. */
function cleanProperty(key: string, value: unknown): unknown {
	// A bare domain: keep a public one (`www.google.com`), replace an address or private name.
	if (key.endsWith('referring_domain') && typeof value === 'string') {
		return value === '$direct' ? value : redactHost(value);
	}
	// Selector syntax with quoted text: clean only the quoted values, so class names stay intact.
	if (key === '$elements_chain' && typeof value === 'string') {
		return value.replace(CHAIN_VALUE, (_match, text: string) => `="${redact(text)}"`);
	}
	return cleanValue(value);
}

/** `properties` with unlisted posthog-js keys removed and every value cleaned. */
function cleanProperties(
	properties: Record<string, unknown> | undefined,
	dropped: Set<string>
): Record<string, unknown> | undefined {
	if (!properties) return properties;
	const kept: Record<string, unknown> = {};
	for (const [key, value] of Object.entries(properties)) {
		if (!isKept(key)) {
			dropped.add(key);
			continue;
		}
		kept[key] =
			(key === '$set' || key === '$set_once') && value && typeof value === 'object'
				? cleanProperties(value as Record<string, unknown>, dropped)
				: cleanProperty(key, value);
	}
	return kept;
}

/** The event as it is sent, and the posthog-js properties dropped from it. */
function clean(event: CaptureResult): { sent: CaptureResult; dropped: string[] } {
	const dropped = new Set<string>();
	const sent: CaptureResult = {
		...event,
		properties: cleanProperties(event.properties, dropped) ?? {},
		$set: cleanProperties(event.$set as Record<string, unknown> | undefined, dropped),
		$set_once: cleanProperties(event.$set_once as Record<string, unknown> | undefined, dropped)
	};
	return { sent, dropped: [...dropped].sort() };
}

/**
 * The `before_send` hook. It fails closed, as the OpenTelemetry Collector's redaction processor
 * does: a posthog-js property not on {@link POSTHOG_PROPERTIES} is dropped, and every kept value,
 * the app's own included, has its URLs reduced by {@link sanitizeUrl} and its text run through
 * {@link redact}. `$set` and `$set_once` get the same treatment.
 */
export function beforeSend(event: CaptureResult | null): CaptureResult | null {
	return event && clean(event).sent;
}

/**
 * The `before_send` hook in PostHog test mode: logs each event as {@link beforeSend} leaves it,
 * with the posthog-js properties it dropped, then drops the event, so nothing is sent.
 */
export function logInsteadOfSend(event: CaptureResult | null): null {
	if (!event) return null;
	const { sent, dropped } = clean(event);
	// A string, so a saved console log holds the whole event rather than a collapsed object.
	console.info(
		'[PostHog test mode]',
		sent.event,
		JSON.stringify({
			properties: sent.properties,
			$set: sent.$set,
			$set_once: sent.$set_once,
			dropped
		})
	);
	return null;
}

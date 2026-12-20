import { describe, expect, it, vi } from 'vitest';
import type { CaptureResult } from 'posthog-js';
import {
	beforeSend,
	logInsteadOfSend,
	redact,
	sanitizeUrl
} from '#lib/shared/utils/telemetry-redaction.ts';

/** One value of each category that must not reach PostHog. */
const POISON = {
	ipv4: '192.168.10.24',
	cidr: '10.20.0.0/16',
	ipv6: 'fe80::1ff:fe23:4567:890a',
	mac: '00:1a:2b:3c:4d:5e',
	ciscoMac: '001a.2b3c.4d5e',
	hostname: 'core-sw1.corp',
	publicDomain: 'nas.example.com',
	password: 'hunter2',
	community: 'public-rw',
	bearer: 'eyJhbGciOiJIUzI1NiJ9.payload',
	urlUser: 'admin:s3cret',
	resetToken: 'tok_reset_9f8e7d'
};

function assertClean(text: string) {
	for (const [category, value] of Object.entries(POISON)) {
		expect(text, `${category} leaked`).not.toContain(value);
	}
}

/** Free text carrying every category, each in the form it appears in (credentials by their key). */
const POISON_TEXT = [
	`ping ${POISON.ipv4} failed`,
	`route ${POISON.cidr} via [${POISON.ipv6}]:22`,
	`neighbor ${POISON.mac} (${POISON.ciscoMac})`,
	`resolve ${POISON.hostname} and ${POISON.publicDomain}`,
	`password=${POISON.password}, community: '${POISON.community}'`,
	`Authorization: Bearer ${POISON.bearer}`,
	`GET https://${POISON.urlUser}@10.0.0.1/api?token=${POISON.resetToken}`
].join('\n');

describe('redact', () => {
	it('strips every category from free text', () => {
		assertClean(redact(POISON_TEXT));
	});

	it('keeps text that carries none of the categories', () => {
		const text =
			'TypeError: hosts is undefined at 2026-12-11T10:00:00Z (v0.20.5, id 3f2a9c1e-7b4d-4e8f-9a6b-1c2d3e4f5a6b, user@example.com)';
		expect(redact(text)).toBe(text);
	});
});

describe('sanitizeUrl', () => {
	it('keeps the origin, path and allowlisted query keys only', () => {
		const url = `https://app.scanopy.net/verify-email?token=${POISON.resetToken}&email=a%40b.com&cidr=${POISON.cidr}&utm_source=newsletter&tab=hosts`;
		const sanitized = sanitizeUrl(url);
		expect(sanitized).toBe('https://app.scanopy.net/verify-email?utm_source=newsletter&tab=hosts');
	});

	it('replaces a host that is an address or a private name', () => {
		const hosts = [`${POISON.ipv4}:5173`, `[${POISON.ipv6}]:60072`, POISON.hostname, 'nas:60072'];
		for (const host of hosts) {
			const sanitized = sanitizeUrl(`http://${host}/hosts`);
			assertClean(sanitized);
			expect(sanitized).not.toContain('nas');
		}
	});
});

function poisonedEvent(): CaptureResult {
	return {
		uuid: 'e',
		event: '$autocapture',
		properties: {
			$current_url: `https://app.scanopy.net/hosts?search=${POISON.hostname}`,
			$referrer: `https://${POISON.urlUser}@intranet.example/?q=${POISON.ipv4}`,
			$referring_domain: 'www.google.com',
			$session_entry_url: `http://${POISON.ipv4}:5173/#sites`,
			$el_text: `${POISON.hostname} ${POISON.ipv4} ${POISON.mac}`,
			$elements: [{ $el_text: POISON.publicDomain, attr__href: `/hosts?ip=${POISON.ipv4}` }],
			$elements_chain: `span.truncate.text-sm:attr__title="${POISON.hostname} ${POISON.cidr} ${POISON.mac}"nth-child="1";a:text="${POISON.publicDomain}"`,
			$exception_list: [
				{
					type: 'Error',
					value: `fetch http://${POISON.ipv4}/snmp?community=${POISON.community} failed`,
					stacktrace: { frames: [{ filename: `http://${POISON.hostname}:5173/src/app.ts` }] }
				}
			],
			// Fields no posthog-js version sends today, with poison at every depth.
			$future_field: POISON_TEXT,
			$future_object: { nested: [{ text: POISON_TEXT }] },
			future_app_field: {
				nested: [POISON_TEXT, { url: `http://${POISON.ipv4}/?q=${POISON.mac}` }]
			},
			node_count: 72
		},
		$set: { $future_person_field: POISON_TEXT, plan: 'pro' },
		$set_once: { initial_landing_url: `https://app.scanopy.net/login?token=${POISON.resetToken}` }
	} as unknown as CaptureResult;
}

describe('beforeSend', () => {
	it('sends no poison, whatever key or depth it sits under', () => {
		assertClean(JSON.stringify(beforeSend(poisonedEvent())));
	});

	it('drops posthog-js properties it does not list, and keeps the app own', () => {
		const sent = beforeSend(poisonedEvent());
		expect(Object.keys(sent?.properties ?? {})).not.toContain('$future_field');
		expect(Object.keys(sent?.properties ?? {})).not.toContain('$future_object');
		expect(Object.keys(sent?.$set ?? {})).toEqual(['plan']);
		expect(sent?.properties.node_count).toBe(72);
		expect(sent?.properties.future_app_field).toBeDefined();
	});

	it('keeps public hosts and selector syntax readable', () => {
		const sent = beforeSend(poisonedEvent());
		expect(sent?.properties.$current_url).toBe('https://app.scanopy.net/hosts');
		expect(sent?.properties.$referring_domain).toBe('www.google.com');
		expect(sent?.properties.$elements_chain).toMatch(/^span\.truncate\.text-sm:/);
	});
});

describe('logInsteadOfSend', () => {
	it('logs the cleaned event with the keys it dropped, and sends nothing', () => {
		const log = vi.spyOn(console, 'info').mockImplementation(() => {});
		expect(logInsteadOfSend(poisonedEvent())).toBeNull();
		expect(log).toHaveBeenCalledOnce();
		const line = JSON.stringify(log.mock.calls[0]);
		assertClean(line);
		expect(JSON.parse(log.mock.calls[0][2] as string).dropped).toEqual([
			'$future_field',
			'$future_object',
			'$future_person_field'
		]);
		log.mockRestore();
	});
});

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

describe('redact', () => {
	it('strips every category from free text', () => {
		const text = [
			`ping ${POISON.ipv4} failed`,
			`route ${POISON.cidr} via [${POISON.ipv6}]:22`,
			`neighbor ${POISON.mac} (${POISON.ciscoMac})`,
			`resolve ${POISON.hostname} and ${POISON.publicDomain}`,
			`password=${POISON.password}, community: '${POISON.community}'`,
			`Authorization: Bearer ${POISON.bearer}`,
			`GET https://${POISON.urlUser}@10.0.0.1/api`
		].join('\n');
		assertClean(redact(text));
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
			$el_text: `${POISON.hostname} ${POISON.ipv4} ${POISON.mac}`,
			$session_entry_url: `http://${POISON.ipv4}:5173/#sites`,
			$host: `${POISON.ipv4}:5173`,
			$lib_custom_api_host: `http://${POISON.hostname}:60072`,
			$elements: [
				{
					$el_text: POISON.publicDomain,
					attr__href: `/hosts?ip=${POISON.ipv4}`,
					'attr__data-label': POISON.mac
				}
			],
			$elements_chain: `span.truncate:attr__title="${POISON.hostname} ${POISON.cidr} ${POISON.mac}"nth-child="1";a:attr__href="/hosts?ip=${POISON.ipv4}"text="${POISON.publicDomain}"`,
			$exception_list: [
				{
					type: 'Error',
					value: `fetch http://${POISON.ipv4}/snmp?community=${POISON.community} failed`
				}
			]
		},
		$set_once: { initial_landing_url: `https://app.scanopy.net/login?token=${POISON.resetToken}` }
	} as unknown as CaptureResult;
}

describe('beforeSend', () => {
	it('cleans URLs, autocapture text and exceptions on an event', () => {
		const sent = beforeSend(poisonedEvent());
		assertClean(JSON.stringify(sent));
		expect(sent?.properties.$current_url).toBe('https://app.scanopy.net/hosts');
	});
});

describe('logInsteadOfSend', () => {
	it('logs the cleaned event and sends nothing', () => {
		const log = vi.spyOn(console, 'info').mockImplementation(() => {});
		expect(logInsteadOfSend(poisonedEvent())).toBeNull();
		expect(log).toHaveBeenCalledOnce();
		assertClean(JSON.stringify(log.mock.calls[0]));
		log.mockRestore();
	});
});

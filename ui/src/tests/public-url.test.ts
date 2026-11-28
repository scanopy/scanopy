import { describe, expect, it } from 'vitest';
import { publicUrlUnset } from '#lib/shared/utils/public-url.ts';

const unset = { public_url: 'http://localhost:60072', public_url_configured: false };

describe('publicUrlUnset', () => {
	it('flags a default address when the browser is somewhere else', () => {
		expect(publicUrlUnset(unset, 'http://10.0.0.5:60072')).toBe(true);
		expect(publicUrlUnset(unset, 'https://scanopy.example.com')).toBe(true);
	});

	it('leaves a server used at its default address alone', () => {
		expect(publicUrlUnset(unset, 'http://localhost:60072')).toBe(false);
	});

	it('trusts an address the operator set, wherever the browser is', () => {
		const set = { public_url: 'https://scanopy.example.com', public_url_configured: true };
		expect(publicUrlUnset(set, 'http://10.0.0.5:60072')).toBe(false);
	});

	it('says nothing before the config has loaded', () => {
		expect(publicUrlUnset(undefined, 'http://10.0.0.5:60072')).toBe(false);
	});
});

import { describe, expect, it } from 'vitest';
import { defaultServerName } from '#lib/features/settings/ServerSetupModal/server-setup-form.ts';

describe('defaultServerName', () => {
	it('names a second server apart from the first, and fills the first free number', () => {
		expect(defaultServerName('Acme server', [null, 'Lab'])).toBe('Acme server');
		expect(defaultServerName('Acme server', ['Acme server'])).toBe('Acme server 2');
		expect(defaultServerName('Acme server', ['Acme server', 'Acme server 2', null])).toBe(
			'Acme server 3'
		);
	});
});

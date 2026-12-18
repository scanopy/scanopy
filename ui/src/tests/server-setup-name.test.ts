import { describe, expect, it } from 'vitest';
import {
	awaitsInstall,
	defaultServerName
} from '#lib/features/settings/ServerSetupModal/server-setup-form.ts';

describe('defaultServerName', () => {
	it('names a second server apart from the first, and fills the first free number', () => {
		expect(defaultServerName('Acme server', [null, 'Lab'])).toBe('Acme server');
		expect(defaultServerName('Acme server', ['Acme server'])).toBe('Acme server 2');
		expect(defaultServerName('Acme server', ['Acme server', 'Acme server 2', null])).toBe(
			'Acme server 3'
		);
	});

	it('leaves the name of a server still awaiting its install free, since the setup saves over it', () => {
		const servers = [
			{ name: 'Acme server', health: 'unconfirmed' as const },
			{ name: 'Acme server 2', health: 'healthy' as const }
		];
		const taken = servers.filter((s) => !awaitsInstall(s.health)).map((s) => s.name);
		expect(defaultServerName('Acme server', taken)).toBe('Acme server');
	});
});

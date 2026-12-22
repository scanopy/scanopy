import { describe, expect, it } from 'vitest';
import {
	DEFAULT_VALUES,
	formValuesFrom
} from '#lib/features/settings/ServerSetupModal/server-setup-form.ts';

// Reopening a server's setup from its row used to read both choices from the server address, so
// leaving the address blank unchecked them.
describe('formValuesFrom', () => {
	it('shows invites and daemons behind NAT as chosen, whatever the server address', () => {
		for (const public_url of [null, 'https://scanopy.example.com']) {
			for (const invites of [true, false]) {
				const values = formValuesFrom({ public_url, invites, daemon_poll: !invites });
				expect(values).toMatchObject({ invites, daemon_poll: !invites });
			}
		}
	});

	it('shows the form defaults for a setup saved before the choices were recorded', () => {
		const { invites, daemon_poll } = DEFAULT_VALUES;
		expect(formValuesFrom({ public_url: null })).toMatchObject({ invites, daemon_poll });
	});
});

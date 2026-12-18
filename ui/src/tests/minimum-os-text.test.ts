import { describe, expect, it } from 'vitest';
import { daemonOsIds, minimumOsText, minimumOsVersions } from '#lib/features/daemons/utils.ts';

describe('minimumOsText', () => {
	it('names every floor the fixture states, for each OS and install target', () => {
		for (const os of daemonOsIds) {
			for (const target of ['daemon', 'server'] as const) {
				const floors = minimumOsVersions(os, target);
				const text = minimumOsText(os, target);
				if (floors.length === 0) {
					expect(text, `${os} ${target}`).toBeNull();
					continue;
				}
				expect(text, `${os} ${target}`).not.toBeNull();
				for (const floor of floors) {
					const names =
						os === 'windows' ? [floor.windows_client, floor.windows_server] : [floor.short];
					for (const name of names) expect(text, `${os} ${target}`).toContain(name);
				}
			}
		}
	});

	it('states a daemon floor for every OS a daemon installs on', () => {
		for (const os of daemonOsIds) expect(minimumOsText(os, 'daemon'), os).not.toBeNull();
	});
});

import { describe, expect, it } from 'vitest';
import { daemonOsIds, minimumOsLines, minimumOsVersions } from '#lib/features/daemons/utils.ts';

describe('minimumOsLines', () => {
	it('gives each floor the fixture states its own line, for each OS and install target', () => {
		for (const os of daemonOsIds) {
			for (const target of ['daemon', 'server'] as const) {
				const lines = minimumOsLines(os, target);
				for (const floor of minimumOsVersions(os, target)) {
					const names =
						os === 'windows' ? [floor.windows_client, floor.windows_server] : [floor.short];
					for (const name of names) {
						expect(
							lines.filter((line) => line.includes(name ?? '')),
							`${os} ${target} ${name}`
						).toHaveLength(1);
					}
				}
			}
		}
	});

	it('states a daemon floor for every OS a daemon installs on', () => {
		for (const os of daemonOsIds) expect(minimumOsLines(os, 'daemon'), os).not.toHaveLength(0);
	});
});

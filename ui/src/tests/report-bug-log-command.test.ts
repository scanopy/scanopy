import { describe, expect, it } from 'vitest';
import daemonVersionGates from '#lib/data/daemon-version-gates.json';
import { bugReportLogCommand } from '#lib/features/daemons/utils.ts';
import { inc } from 'semver';

const SESSION = '3f2b6c1e-8a4d-4c55-9a51-0d3e2f1a7b90';
const gate = daemonVersionGates.last_without_session_log_lines;
const newer = inc(gate, 'patch') as string;

describe('bugReportLogCommand', () => {
	it("prints the run's own lines from a daemon that tags them with the session", () => {
		for (const os of ['linux', 'macos', 'windows'] as const) {
			const log = bugReportLogCommand(
				{ os, name: 'edge-01' },
				{ session_id: SESSION, daemon_version: newer }
			);
			expect(log.runScoped, os).toBe(true);
			expect(log.command, os).toContain(SESSION);
		}
	});

	it("falls back to the end of the daemon's log when the run's lines can't be picked out", () => {
		const cases = [
			// Too old to tag its lines with the session.
			[
				{ os: 'linux' as const, name: 'edge-01' },
				{ session_id: SESSION, daemon_version: gate }
			],
			// No version recorded on the run.
			[
				{ os: 'linux' as const, name: 'edge-01' },
				{ session_id: SESSION, daemon_version: null }
			],
			// The daemon hasn't said which OS it runs on.
			[
				{ os: null, name: 'edge-01' },
				{ session_id: SESSION, daemon_version: newer }
			],
			// No run to report.
			[{ os: 'linux' as const, name: 'edge-01' }, null]
		] as const;
		for (const [daemon, run] of cases) {
			const log = bugReportLogCommand(daemon, run);
			expect(log.runScoped, JSON.stringify({ daemon, run })).toBe(false);
			expect(log.command).not.toContain(SESSION);
			expect(log.command).toContain('edge-01');
		}
	});
});

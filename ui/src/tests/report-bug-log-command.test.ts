import { describe, expect, it } from 'vitest';
import daemonVersionGates from '#lib/data/daemon-version-gates.json';
import { bugReportLogCommand, copyLogCommand } from '#lib/features/daemons/utils.ts';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inc } from 'semver';

const SESSION = '3f2b6c1e-8a4d-4c55-9a51-0d3e2f1a7b90';
const gate = daemonVersionGates.last_without_session_log_lines;
const newer = inc(gate, 'patch') as string;
const messages = { copied: 'copied', saved: (path: string) => `saved in ${path}` };

describe('bugReportLogCommand', () => {
	it("prints the run's own lines from a daemon that tags them with the session", () => {
		for (const os of ['linux', 'macos', 'windows'] as const) {
			const log = bugReportLogCommand(
				{ os, name: 'edge-01' },
				{ session_id: SESSION, daemon_version: newer },
				messages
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
			const log = bugReportLogCommand(daemon, run, messages);
			expect(log.runScoped, JSON.stringify({ daemon, run })).toBe(false);
			expect(log.command).not.toContain(SESSION);
			expect(log.command).toContain('edge-01');
		}
	});
});

describe('copyLogCommand', () => {
	// A message with an apostrophe, to show the quoting holds.
	const quoted = { copied: "It's copied", saved: (path: string) => `It's saved in ${path}` };

	/** Runs the Unix command with `home` as $HOME and `bin` first on PATH. */
	function run(home: string, bin: string): string {
		const command = copyLogCommand('linux', "printf 'line 1\\nline 2\\n'", quoted);
		return execFileSync('/bin/sh', ['-c', command], {
			env: { HOME: home, PATH: `${bin}:/usr/bin:/bin` },
			encoding: 'utf8'
		});
	}

	it('copies the log to the clipboard and says so', () => {
		const home = mkdtempSync(join(tmpdir(), 'bug-home-'));
		const bin = mkdtempSync(join(tmpdir(), 'bug-bin-'));
		// A stand-in clipboard that records what it was given.
		writeFileSync(join(bin, 'pbcopy'), `#!/bin/sh\ncat > "${home}/clipboard"\n`, { mode: 0o755 });

		expect(run(home, bin).trim()).toBe("It's copied");
		expect(readFileSync(join(home, 'clipboard'), 'utf8')).toBe('line 1\nline 2\n');
	});

	it('keeps the log in a file on a host with no clipboard', () => {
		const home = mkdtempSync(join(tmpdir(), 'bug-home-'));
		const bin = mkdtempSync(join(tmpdir(), 'bug-bin-'));
		// Clipboard tools that fail, as on a server with no desktop.
		for (const tool of ['pbcopy', 'wl-copy', 'xclip']) {
			writeFileSync(join(bin, tool), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
		}

		expect(run(home, bin).trim()).toBe("It's saved in ~/scanopy-bug-report.log");
		expect(readFileSync(join(home, 'scanopy-bug-report.log'), 'utf8')).toBe('line 1\nline 2\n');
	});
});

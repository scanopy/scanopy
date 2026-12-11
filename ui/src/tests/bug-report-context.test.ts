import { describe, expect, it } from 'vitest';
import {
	appErrorFrom,
	bugReportDetails,
	uiErrorDetails
} from '#lib/shared/components/layout/bug-report-context.ts';
import { VERSION } from '#lib/version.ts';

const messages = { copied: 'copied', saved: (path: string) => `saved ${path}` };
const none = { daemon: null, run: null };

describe('bug report context', () => {
	it("a UI error's details carry its message, its stack, the version and the page", () => {
		const error = new Error('https://svelte.dev/e/each_key_duplicate');
		error.stack = [
			'Error: https://svelte.dev/e/each_key_duplicate',
			'    at each_key_duplicate (errors.js:146:9)',
			'    at validate_each_keys (each.js:773:6)'
		].join('\n');
		const details = uiErrorDetails(appErrorFrom(error), '/#topology');
		const lines = details.split('\n');
		expect(lines[0]).toBe('https://svelte.dev/e/each_key_duplicate');
		// The stack's own first line repeats the message, so it is not repeated.
		expect(lines.filter((l) => l.includes('each_key_duplicate (errors.js'))).toHaveLength(1);
		expect(lines.some((l) => l.startsWith('Error:'))).toBe(false);
		expect(details).toContain(VERSION);
		expect(details).toContain('/#topology');
	});

	it('a thrown non-Error still reports what was thrown', () => {
		expect(uiErrorDetails(appErrorFrom('boom'), '/').split('\n')[0]).toBe('boom');
	});

	it('a UI error report mails the details it shows', () => {
		const report = bugReportDetails(
			{ type: 'UiError', error: appErrorFrom(new Error('broke')), page: '/#hosts' },
			none,
			messages
		);
		expect(report.mailBody).toContain(report.code);
	});

	it("a daemon report copies the daemon's log, scoped to the run when it has one", () => {
		const daemon = { name: 'edge', os: 'linux' as const, version: '0.20.4' };
		const whole = bugReportDetails(
			{ type: 'Daemon', daemonId: 'd' },
			{ daemon, run: null },
			messages
		);
		const scoped = bugReportDetails(
			{ type: 'Daemon', daemonId: 'd' },
			{ daemon, run: { session_id: 's1', daemon_version: '99.0.0' } },
			messages
		);
		expect(whole.hint).not.toBe(scoped.hint);
		expect(scoped.code).toContain('s1');
		expect(scoped.mailBody).toContain('s1');
	});

	it("a caller's own log command wins over the daemon's", () => {
		const report = bugReportDetails(
			{ type: 'Daemon', daemonId: 'd', log: { os: 'linux', print: 'docker logs scanopy-daemon' } },
			none,
			messages
		);
		expect(report.code).toContain('docker logs scanopy-daemon');
	});

	it("a server report copies the server's log and names its install", () => {
		const report = bugReportDetails(
			{ type: 'Server', os: 'linux', method: 'compose', print: 'docker compose logs server' },
			none,
			messages
		);
		expect(report.code).toContain('docker compose logs server');
		expect(report.mailBody).toContain('compose');
	});
});

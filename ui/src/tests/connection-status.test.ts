import { describe, expect, it } from 'vitest';
import type { components } from '#lib/api/schema';
import {
	HEARTBEAT_STALL_MS,
	INSTALL_STALL_MS,
	connectedIds,
	connectionChecklist,
	installStalled,
	newerReport,
	newlyConnected,
	troubleAt
} from '#lib/shared/components/setup/connection-status.ts';

type InstallReport = components['schemas']['InstallReport'];
type Daemon = components['schemas']['Daemon'];
type Server = components['schemas']['Server'];

const START = Date.parse('2026-12-12T10:00:00Z');

function report(at: number, failed = false, stage = 'service'): InstallReport {
	return {
		stage,
		outcome: failed ? { type: 'failed', failure: { type: 'crashed' } } : { type: 'reached' },
		at: new Date(at).toISOString()
	} as InstallReport;
}

describe('troubleAt', () => {
	it('waits the fixed time while no report has arrived', () => {
		expect(troubleAt(null, START, 45_000)).toBe(START + 45_000);
	});

	it('stops waiting at once when a stage failed', () => {
		expect(troubleAt(report(START + 5_000, true), START, 45_000)).toBe(START);
	});

	it('keeps waiting while reports arrive, until one goes stale', () => {
		const latest = START + 60_000;
		expect(troubleAt(report(latest), START, 45_000)).toBe(latest + INSTALL_STALL_MS);
	});
});

describe('installStalled', () => {
	it('marks a stage stalled only once the latest report is ten minutes old', () => {
		const latest = report(START);
		expect(installStalled(latest, START + INSTALL_STALL_MS - 1)).toBe(false);
		expect(installStalled(latest, START + INSTALL_STALL_MS)).toBe(true);
		expect(installStalled(report(START, true), START + INSTALL_STALL_MS)).toBe(false);
	});

	it('marks a running stage stalled after three missed heartbeats', () => {
		const running = { ...report(START), outcome: { type: 'running' } } as InstallReport;
		expect(installStalled(running, START + HEARTBEAT_STALL_MS - 1)).toBe(false);
		expect(installStalled(running, START + HEARTBEAT_STALL_MS)).toBe(true);
		expect(troubleAt(running, START, 45_000)).toBe(START + HEARTBEAT_STALL_MS);
	});
});

describe('connectionChecklist', () => {
	function failedConnect(failure: object): InstallReport {
		return {
			stage: 'connect',
			outcome: { type: 'failed', failure },
			at: new Date(START).toISOString()
		} as InstallReport;
	}

	it('shows the connection checklist only where connecting is what stopped', () => {
		expect(connectionChecklist(null)).toBe('all');
		expect(connectionChecklist(report(START, false, 'start'))).toBe('all');
		expect(connectionChecklist(report(START, true, 'download'))).toBe('none');
		expect(connectionChecklist(report(START, false, 'download'))).toBe('none');
	});

	it('narrows to reaching the server when a started daemon timed out without a cause', () => {
		expect(connectionChecklist(failedConnect({ type: 'connect_timeout' }))).toBe('reach');
	});

	it('drops the checklist when the failure names its network problem', () => {
		expect(
			connectionChecklist(failedConnect({ type: 'daemon_cant_reach', problem: 'timeout' }))
		).toBe('none');
	});
});

describe('newerReport', () => {
	it('hides the replaced run until the new run reports', () => {
		const old = report(START, true);
		const stale = old.at;
		expect(newerReport(old, stale)).toBeNull();
		const next = report(START + 1_000, false, 'preflight');
		expect(newerReport(next, stale)).toBe(next);
		expect(newerReport(old, null)).toBe(old);
	});
});

describe('newlyConnected', () => {
	const seen = '2026-12-12T10:00:00Z';
	// As the API sends them: a daemon that never connected has no `last_seen`, a server has a null.
	const daemon = (id: string, last_seen?: string) =>
		({ id, ...(last_seen && { last_seen }) }) as Daemon;
	const server = (id: string, first_seen_at: string | null) => ({ id, first_seen_at }) as Server;

	it('finds a daemon that was created before the wait and connects during it', () => {
		const known = connectedIds([daemon('running', seen), daemon('installing')]);
		expect(newlyConnected([daemon('running', seen)], known)).toBeNull();
		const arrived = newlyConnected([daemon('running', seen), daemon('installing', seen)], known);
		expect(arrived?.id).toBe('installing');
	});

	it('waits for the first contact of a daemon or server that is only saved', () => {
		const known = connectedIds([]);
		expect(newlyConnected([daemon('saved')], known)).toBeNull();
		expect(newlyConnected([server('saved', null)], known)).toBeNull();
		expect(newlyConnected([server('saved', seen)], known)?.id).toBe('saved');
	});

	it('finds nothing before the wait has started', () => {
		expect(newlyConnected([daemon('running', seen)], null)).toBeNull();
	});
});

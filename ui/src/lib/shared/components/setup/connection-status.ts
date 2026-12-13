import type { components } from '#lib/api/schema';

/**
 * Where an install flow is while it waits for the thing it installed to connect: the command
 * isn't run yet (`idle`), it was run and the flow polls for the first contact (`waiting`), it
 * arrived (`connected`), or the wait ran out and the flow shows troubleshooting (`trouble`).
 * Polling continues in `trouble`, so a late arrival still ends on `connected`.
 */
export type ConnectionStatus = 'idle' | 'waiting' | 'connected' | 'trouble';

/** How long `waiting` lasts before it becomes `trouble`. */
export const CONNECTION_WAIT_MS = 45_000;

/** How often a waiting flow polls for the arrival. */
export const CONNECTION_POLL_MS = 5_000;

/** How long an install can go without a new report before its running stage counts as stalled. */
export const INSTALL_STALL_MS = 10 * 60_000;

type InstallReport = components['schemas']['InstallReport'];

/**
 * When a flow waiting since `startedAt` moves to `trouble`: at once on a failed report, once the
 * latest report is {@link INSTALL_STALL_MS} old while reports arrive, or after `durationMs` when
 * none has.
 */
export function troubleAt(
	report: InstallReport | null | undefined,
	startedAt: number,
	durationMs: number
): number {
	if (!report) return startedAt + durationMs;
	if (report.outcome.type === 'failed') return startedAt;
	return Math.max(startedAt, Date.parse(report.at)) + INSTALL_STALL_MS;
}

/** Whether the stage after `report` has gone {@link INSTALL_STALL_MS} without a new report. */
export function installStalled(report: InstallReport | null | undefined, now: number): boolean {
	return (
		report != null &&
		report.outcome.type !== 'failed' &&
		now - Date.parse(report.at) >= INSTALL_STALL_MS
	);
}

/**
 * How much of the connection checklist this install needs:
 * - `all` when no report arrived (the install couldn't reach the server, or reports are off), or
 *   the install got as far as starting and the wait ran out.
 * - `reach` when the daemon started and timed out connecting without naming why. The install
 *   already established that it runs and printed its log, so only reaching the server is open.
 * - `none` when a failure carries its own fix: every earlier stage's, and a Connect failure that
 *   names its network problem.
 */
export type ConnectionChecklist = 'all' | 'reach' | 'none';

export function connectionChecklist(report: InstallReport | null | undefined): ConnectionChecklist {
	if (!report) return 'all';
	if (report.outcome.type === 'failed') {
		if (report.stage !== 'connect') return 'none';
		return report.outcome.failure.type === 'connect_timeout' ? 'reach' : 'none';
	}
	return report.stage === 'start' || report.stage === 'connect' ? 'all' : 'none';
}

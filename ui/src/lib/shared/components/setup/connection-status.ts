import type { components } from '#lib/api/schema';

/**
 * Where an install flow is while it waits for the thing it installed to connect: the command
 * isn't run yet (`idle`), it was run and the flow polls for the first contact (`waiting`), it
 * arrived (`connected`), or the wait ran out and the flow shows troubleshooting (`trouble`).
 * Polling continues in `trouble`, so a late arrival still ends on `connected`.
 */
export type ConnectionStatus = 'idle' | 'waiting' | 'connected' | 'trouble';

/**
 * How long `waiting` lasts before it becomes `trouble`. Install reports are paused until the Terms
 * of Service update that allows them, so the first connection is the only signal: the wait matches
 * the daemon install's own two-minute wait to connect, so the checklist opens when the CLI gives
 * up. With reports back, this returns to 45 seconds, since a reporting install ends the wait itself.
 */
export const CONNECTION_WAIT_MS = 2 * 60_000;

/** How often a waiting flow polls for the arrival. */
export const CONNECTION_POLL_MS = 5_000;

/**
 * How long a running stage can go without a heartbeat before it counts as stalled: three of the
 * installer's 30-second heartbeats.
 */
export const HEARTBEAT_STALL_MS = 90_000;

/**
 * How long an install can go without a new report before it counts as stalled, when its latest
 * report is a passed stage. An installer that sends heartbeats follows a passed stage with the
 * next one running at once, so only an installer from before heartbeats waits this long.
 */
export const INSTALL_STALL_MS = 10 * 60_000;

type InstallReport = components['schemas']['InstallReport'];

/** How long `report` may stand before the install counts as stalled. */
function stallMs(report: InstallReport): number {
	return report.outcome.type === 'running' ? HEARTBEAT_STALL_MS : INSTALL_STALL_MS;
}

/**
 * When a flow waiting since `startedAt` moves to `trouble`: at once on a failed report, once the
 * latest report has stood longer than its stall time while reports arrive, or after `durationMs` when
 * none has.
 */
export function troubleAt(
	report: InstallReport | null | undefined,
	startedAt: number,
	durationMs: number
): number {
	if (!report) return startedAt + durationMs;
	if (report.outcome.type === 'failed') return startedAt;
	return Math.max(startedAt, Date.parse(report.at)) + stallMs(report);
}

/** Whether the install has gone its stall time without a new report. */
export function installStalled(report: InstallReport | null | undefined, now: number): boolean {
	return (
		report != null &&
		report.outcome.type !== 'failed' &&
		now - Date.parse(report.at) >= stallMs(report)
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

/**
 * `report`, unless it is no newer than `staleAt`: the report on screen when the user went back to
 * the commands, which belongs to the run they are replacing. Both times come from the server, so
 * a browser clock that runs ahead or behind can't hide a new run's report.
 */
export function newerReport(
	report: InstallReport | null | undefined,
	staleAt: string | null
): InstallReport | null {
	if (!report) return null;
	if (staleAt != null && Date.parse(report.at) <= Date.parse(staleAt)) return null;
	return report;
}

/** What a setup waits for. */
type Connectable = components['schemas']['Daemon'] | components['schemas']['Server'];

/** Whether `item` ever contacted this server. The API leaves out the `last_seen` of a daemon that never did. */
function hasConnected(item: Connectable): boolean {
	if ('first_seen_at' in item) return item.first_seen_at != null;
	return 'last_seen' in item && item.last_seen != null;
}

/** The ids of the daemons or servers that have already connected, taken when a wait starts. */
export function connectedIds(items: Connectable[]): Set<string> {
	return new Set(items.filter(hasConnected).map((item) => item.id));
}

/**
 * The first of `items` to connect since `known` was taken. One that was created before the wait
 * and hadn't connected yet counts.
 */
export function newlyConnected<T extends Connectable>(
	items: T[],
	known: Set<string> | null
): T | null {
	if (known == null) return null;
	return items.find((item) => hasConnected(item) && !known.has(item.id)) ?? null;
}

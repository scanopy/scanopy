import type { components } from '#lib/api/schema';
import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';

type IssueSummary = components['schemas']['IssueSummary'];

/**
 * Of the scans a link asks to run again, the ones to start now: those an open FailedScans Issue
 * still names, so a link opened after a scan ran again starts nothing, and with no session
 * running, which the server would refuse.
 */
export function scansToRetry(
	linked: string[],
	summary: IssueSummary,
	sessions: DiscoveryUpdatePayload[]
): string[] {
	const failing = new Set(
		summary.open
			.filter((issue) => issue.issue_type === 'FailedScans')
			.flatMap((issue) => issue.fix_entity_ids)
	);
	const running = new Set(sessions.map((s) => s.discovery_id).filter(Boolean));
	return [...new Set(linked)].filter((id) => failing.has(id) && !running.has(id));
}

/** The scans a link's `retry_scans` names (`URL_SCOPES.issues`). */
export function linkedScans(params: URLSearchParams): string[] {
	return (params.get('retry_scans') ?? '').split(',').filter(Boolean);
}

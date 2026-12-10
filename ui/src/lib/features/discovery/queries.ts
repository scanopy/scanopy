/**
 * TanStack Query hooks for Discovery
 */

import { displaySettings, effectiveTimeZone } from '#lib/shared/stores/display-settings.svelte.ts';
import { formatTimeOfDay, weekdayOrder } from '#lib/shared/utils/date-format.ts';
import { createQuery, createMutation, useQueryClient } from '@tanstack/svelte-query';
import { queryClient, queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { fetchByIds, requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import type { Discovery } from './types/base';
import type { components, operations } from '#lib/api/schema';
import { useListPageQuery, type ListPageParams } from '#lib/api/list-page.ts';
import type { DiscoveryUpdatePayload } from './types/api';
import type { Organization } from '../organizations/types';
import { pushError, pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
import { discoveryTerminalReasons, discoveryTypes } from '#lib/shared/stores/metadata.ts';
import { get, writable } from 'svelte/store';
import * as m from '#lib/paraglide/messages.js';
import { siteItems } from '#lib/features/sites/columns.ts';
import { daemonItems } from '#lib/features/daemons/columns.ts';
import {
	discoveryStreamConnected,
	forgetSession,
	observeSessions,
	recordSessionActivity,
	recordSessionMessage,
	sessionLastActivityAt,
	sessionLastMessageAt
} from './utils/staleness';

/**
 * Query hook for fetching all discoveries.
 *
 * Loads the full list, which is fine for scan configurations — there are only
 * ever a handful. Run *history* grows one row per run forever, so that tab uses
 * `useDiscoveryHistoryQuery` instead. This hook stays unpaginated because
 * several callers (the scheduled tab, CreateDaemonModal) need every row.
 */
export function useDiscoveriesQuery(enabled?: () => boolean) {
	return createQuery(() => ({
		queryKey: queryKeys.discovery.all,
		queryFn: async () => {
			return unwrapData(
				await apiClient.GET('/api/v1/discoveries', {
					params: { query: { limit: 0 } }
				})
			);
		},
		enabled: enabled?.() ?? true
	}));
}

/**
 * Query hook for fetching specific discoveries by id (for selective loading).
 *
 * For naming the runs other entities reference (the scan that first or last found a host).
 * Bounded by the ids asked for, unlike the full list.
 *
 * @param idsGetter - Getter function returning the distinct discovery ids to fetch
 */
export function useDiscoveriesByIds(idsGetter: () => string[]) {
	return createQuery(() => {
		const ids = idsGetter();
		return {
			queryKey: [...queryKeys.discovery.all, 'byIds', ids],
			queryFn: (): Promise<Discovery[]> =>
				fetchByIds(ids, async (batch) =>
					unwrapData(
						await apiClient.GET('/api/v1/discoveries', {
							params: { query: { ids: batch, limit: 0 } }
						})
					)
				),
			enabled: ids.length > 0
		};
	});
}

/**
 * One page of the scan configurations, the scheduled list. `historical: false` replaces the
 * browser-side `run_type` filter, which needed every run loaded.
 */
export function useScheduledDiscoveriesQuery(params: () => ListPageParams) {
	return useListPageQuery<Discovery>(
		[...queryKeys.discovery.all, 'scheduled'],
		({ query, querySerializer }) =>
			apiClient.GET('/api/v1/discoveries', {
				params: { query: { ...query, historical: false } },
				querySerializer
			}),
		params
	);
}

/**
 * Paginated, server-ordered run history.
 *
 * Separate from `useDiscoveriesQuery` so paginating here doesn't truncate the
 * full list every other caller depends on. `historical: true` replaces what the
 * history tab used to do by filtering `run_type` in the browser — which only
 * ever worked because the whole table was loaded.
 */
export function useDiscoveryHistoryQuery(params: () => ListPageParams) {
	return useListPageQuery<Discovery>(
		[...queryKeys.discovery.all, 'history'],
		({ query, querySerializer }) =>
			apiClient.GET('/api/v1/discoveries', {
				params: { query: { ...query, historical: true } },
				querySerializer
			}),
		params
	);
}

/**
 * Mutation hook for creating a discovery
 */
export function useCreateDiscoveryMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (discovery: Discovery) => {
			return unwrapData(await apiClient.POST('/api/v1/discoveries', { body: discovery }));
		},
		onSuccess: (newDiscovery: Discovery) => {
			queryClient.setQueryData<Discovery[]>(queryKeys.discovery.all, (old) =>
				old ? [...old, newDiscovery] : [newDiscovery]
			);
			// The history tab reads a paginated key under this prefix, which
			// setQueryData above doesn't touch.
			queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
			// A discovery's integration targets give a credential a target, which the Issues list re-checks.
			queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

/**
 * Mutation hook for updating a discovery
 */
export function useUpdateDiscoveryMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (discovery: Discovery) => {
			return unwrapData(
				await apiClient.PUT('/api/v1/discoveries/{id}', {
					params: { path: { id: discovery.id } },
					body: discovery
				})
			);
		},
		onSuccess: (updatedDiscovery: Discovery) => {
			queryClient.setQueryData<Discovery[]>(
				queryKeys.discovery.all,
				(old) => old?.map((d) => (d.id === updatedDiscovery.id ? updatedDiscovery : d)) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

/**
 * Turns the schedules of several scheduled discoveries on or off, changing nothing else about
 * them. The row toggle uses it with one id.
 */
export function useBulkSetDiscoveriesEnabledMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ ids, enabled }: { ids: string[]; enabled: boolean }) => {
			return unwrapData(
				await apiClient.POST('/api/v1/discoveries/bulk-set-enabled', { body: { ids, enabled } })
			);
		},
		onSuccess: (updated: Discovery[]) => {
			const byId = new Map(updated.map((d) => [d.id, d]));
			queryClient.setQueryData<Discovery[]>(
				queryKeys.discovery.all,
				(old) => old?.map((d) => byId.get(d.id) ?? d) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
		}
	}));
}
/**
 * Mutation hook for deleting a discovery
 */
export function useDeleteDiscoveryMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(
				await apiClient.DELETE('/api/v1/discoveries/{id}', {
					params: { path: { id } }
				})
			);
			return id;
		},
		onSuccess: (id: string) => {
			queryClient.setQueryData<Discovery[]>(
				queryKeys.discovery.all,
				(old) => old?.filter((d) => d.id !== id) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

/**
 * Mutation hook for bulk deleting discoveries
 */
export function useBulkDeleteDiscoveriesMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			requireSuccess(await apiClient.POST('/api/v1/discoveries/bulk-delete', { body: ids }));
			return ids;
		},
		onSuccess: (ids: string[]) => {
			queryClient.setQueryData<Discovery[]>(
				queryKeys.discovery.all,
				(old) => old?.filter((d) => !ids.includes(d.id)) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

import { utcTimeZoneSentinel, uuidv4Sentinel } from '#lib/shared/utils/formatting.ts';
import type { Daemon } from '../daemons/types/base';
import type { Site } from '../sites/types';
import type { OrderableFieldConfig } from '#lib/shared/components/data/types.ts';

// ============================================================================
// Utility Functions
// ============================================================================

/**
 * Create empty form data for a new discovery
 */
export function createEmptyDiscoveryFormData(daemon: Daemon | null): Discovery {
	return {
		id: uuidv4Sentinel,
		created_at: utcTimeZoneSentinel,
		updated_at: utcTimeZoneSentinel,
		tags: [],
		discovery_type: {
			type: 'Unified',
			host_id: daemon ? daemon.host_id : uuidv4Sentinel,
			subnet_ids: null,
			host_naming_fallback: 'BestService',
			scan_settings: {}
		},
		run_type: {
			type: 'Scheduled',
			cron_schedule: '0 0 0 * * 0',
			last_run: null,
			enabled: true,
			timezone: effectiveTimeZone()
		},
		name: '',
		daemon_id: daemon ? daemon.id : uuidv4Sentinel,
		site_id: daemon ? daemon.site_id : uuidv4Sentinel,
		integration_targets: []
	};
}

/**
 * Parse a simple cron expression back to hours
 * Only handles the patterns we generate
 */
export function parseCronToHours(cron: string): number | null {
	const parts = cron.split(' ');
	if (parts.length !== 6) return null;

	const [, , hour, day, ,] = parts;

	// Daily pattern: "0 0 0 * * *"
	if (hour === '0' && day === '*') {
		return 24;
	}

	// Every N days: "0 0 0 */N * *"
	if (hour === '0' && day.startsWith('*/')) {
		const days = parseInt(day.slice(2));
		return days * 24;
	}

	// Every N hours: "0 0 */N * * *"
	if (hour.startsWith('*/')) {
		return parseInt(hour.slice(2));
	}

	// Every hour: "0 0 * * * *"
	if (hour === '*') {
		return 1;
	}

	return null;
}

/**
 * Generate a cron expression for "every N hours"
 * Format: "0 0 *\/N * * *" (second minute hour day month weekday)
 */
export function generateCronSchedule(hours: number): string {
	if (hours === 0) {
		return '0 0 * * * *'; // Every hour as fallback
	}
	if (hours === 1) {
		return '0 0 * * * *'; // Every hour
	}
	if (hours === 24) {
		return '0 0 0 * * *'; // Daily at midnight
	}
	if (hours % 24 === 0) {
		// Every N days at midnight
		const days = hours / 24;
		return `0 0 0 */${days} * *`;
	}
	// Every N hours
	return `0 0 */${hours} * * *`;
}

/**
 * Generate a cron expression from day-of-week + hour + minute
 * Format: "0 minute hour * * day1,day2,..." (second minute hour day month weekday)
 */
export function generateDayTimeCronSchedule(
	daysOfWeek: number[],
	hour: number,
	minute: number
): string {
	const dayStr = daysOfWeek.length === 7 ? '*' : daysOfWeek.join(',');
	return `0 ${minute} ${hour} * * ${dayStr}`;
}

/**
 * Parse a day-of-week + time cron expression back to its components.
 * Returns null for cron expressions that don't match this pattern (legacy interval crons).
 * Expected format: "0 minute hour * * daySpec"
 */
export function parseDayTimeCronSchedule(
	cron: string
): { daysOfWeek: number[]; hour: number; minute: number } | null {
	const parts = cron.split(' ');
	if (parts.length !== 6) return null;

	const [sec, min, hour, day, month, weekday] = parts;

	// Must be: second=0, day=*, month=*
	if (sec !== '0' || day !== '*' || month !== '*') return null;

	// Minute and hour must be plain numbers
	const minuteNum = parseInt(min);
	const hourNum = parseInt(hour);
	if (isNaN(minuteNum) || isNaN(hourNum)) return null;
	if (String(minuteNum) !== min || String(hourNum) !== hour) return null;
	if (minuteNum < 0 || minuteNum > 59 || hourNum < 0 || hourNum > 23) return null;

	// Parse weekday field
	let daysOfWeek: number[];
	if (weekday === '*') {
		daysOfWeek = [0, 1, 2, 3, 4, 5, 6];
	} else {
		daysOfWeek = weekday.split(',').map((d) => parseInt(d));
		if (daysOfWeek.some((d) => isNaN(d) || d < 0 || d > 6)) return null;
	}

	return { daysOfWeek, hour: hourNum, minute: minuteNum };
}

/**
 * Format a schedule for display, e.g. "Mon, Wed, Fri at 03:00 (America/New_York)". The time stays
 * in the schedule's own zone, since that is when it runs; the clock and the day order follow the
 * user's display settings.
 */
export function formatScheduleDisplay(
	cron: string,
	timezone: string | null | undefined,
	settings: components['schemas']['DisplaySettings'] = displaySettings.current
): string {
	const tz = timezone || 'UTC';
	const parsed = parseDayTimeCronSchedule(cron);

	if (parsed) {
		const time = formatTimeOfDay(parsed.hour, parsed.minute, settings);
		if (parsed.daysOfWeek.length === 7) {
			return m.discovery_scheduleDaily({ time, timezone: tz });
		}
		const dayNames = [
			m.common_sun,
			m.common_mon,
			m.common_tue,
			m.common_wed,
			m.common_thu,
			m.common_fri,
			m.common_sat
		];
		const days = weekdayOrder(settings)
			.filter((d) => parsed.daysOfWeek.includes(d))
			.map((d) => dayNames[d]())
			.join(', ');
		return m.discovery_scheduleOnDays({ days, time, timezone: tz });
	}

	// Fallback: try legacy hours format
	const hours = parseCronToHours(cron);
	if (hours !== null) {
		return m.discovery_scheduleEveryHours({ hours });
	}

	// Raw cron fallback
	return `${cron} (${tz})`;
}

export type DiscoveryOrderField = components['schemas']['DiscoveryOrderField'];

/**
 * One server-orderable discovery field's settings; `defineRegistryFields` supplies the
 * `orderField` from its key, and the entity field registry anything a registry field leaves out.
 */
/** The discovery list endpoint's query params, which the filters are sent and linked as. */
export type DiscoveryListParam = keyof NonNullable<
	operations['list_discoveries']['parameters']['query']
>;

export type DiscoveryFieldEntry = Partial<
	Omit<OrderableFieldConfig<Discovery, DiscoveryOrderField, DiscoveryListParam>, 'orderField'>
>;

/**
 * The order fields read from a completed run's results. A scan configuration has none, so the
 * scheduled list leaves them out rather than offering a sort that orders nothing.
 */
export const RUN_RESULT_ORDER_FIELDS = [
	'phase',
	'started_at',
	'finished_at',
	'duration',
	'warnings'
] as const satisfies readonly DiscoveryOrderField[];

/**
 * The order fields only a scan configuration carries: how and when it runs. A run in the history
 * has none of them, so the history list leaves them out.
 */
export const CONFIG_ONLY_ORDER_FIELDS = [
	'run_type',
	'last_run',
	'scan_count',
	'force_full_scan',
	'legacy'
] as const satisfies readonly DiscoveryOrderField[];

/**
 * The order fields the scheduled list shows. Legacy-ness is left out: the table shows no Legacy
 * tag, and its Status column is a running scan's phase.
 */
export type DiscoveryConfigOrderField = Exclude<
	DiscoveryOrderField,
	(typeof RUN_RESULT_ORDER_FIELDS)[number] | 'legacy'
>;

/** The order fields a completed run carries. */
export type DiscoveryRunOrderField = Exclude<
	DiscoveryOrderField,
	(typeof CONFIG_ONLY_ORDER_FIELDS)[number]
>;

/** The order fields both lists carry. */
export type DiscoverySharedOrderField = Exclude<
	DiscoveryConfigOrderField,
	(typeof CONFIG_ONLY_ORDER_FIELDS)[number]
>;

/**
 * The discovery fields both lists order on, one per `DiscoverySharedOrderField`, for
 * `defineRegistryFields`. A new order field fails to compile here until it has an entry, or is
 * added to `RUN_RESULT_ORDER_FIELDS` or `CONFIG_ONLY_ORDER_FIELDS`.
 */
export const discoveryFields = (
	daemons: Daemon[],
	sites: Site[]
): Record<DiscoverySharedOrderField, DiscoveryFieldEntry> => ({
	name: {
		searchable: true,
		// Identity field: grouping by it would render a header per discovery.
		groupable: false
	},
	created_at: {
		type: 'date'
	},
	updated_at: {
		type: 'date'
	},
	daemon_id: {
		label: m.common_daemon(),
		type: 'string',
		searchable: true,
		filterable: true,
		queryParam: 'daemon_ids',
		getFilterValue: (item: Discovery) => item.daemon_id,
		filterLabel: (id: string) =>
			daemons.find((d) => d.id === id)?.name ??
			m.common_unknownEntity({ entity: m.common_daemon() }),
		groupable: true,
		// Displayed as a name, but grouped by id on the server.
		getGroupValue: (item: Discovery) => item.daemon_id,
		getValue: (item: Discovery) =>
			daemons.find((d) => d.id == item.daemon_id)?.name ??
			m.common_unknownEntity({ entity: m.common_daemon() }),
		display: { getItems: (item: Discovery) => daemonItems(item.daemon_id, daemons) }
	},
	site_id: {
		label: m.common_site(),
		type: 'string',
		searchable: true,
		filterable: true,
		queryParam: 'site_ids',
		getFilterValue: (item: Discovery) => item.site_id,
		filterLabel: (id: string) => sites.find((n) => n.id === id)?.name ?? m.common_unknownSite(),
		groupable: true,
		// Displayed as a name, but grouped by id on the server.
		getGroupValue: (item: Discovery) => item.site_id,
		getValue: (item: Discovery) =>
			sites.find((n) => n.id === item.site_id)?.name ?? m.common_unknownSite(),
		display: { getItems: (item: Discovery) => siteItems(item.site_id, sites) }
	},
	discovery_type: {
		label: m.common_type(),
		type: 'string',
		searchable: true,
		filterable: true,
		groupable: true,
		queryParam: 'discovery_types',
		// Every type the backend defines.
		filterOptions: discoveryTypes.getItems().map((type) => type.id),
		filterLabel: (id: string) => discoveryTypes.getName(id),
		getFilterValue: (item: Discovery) => item.discovery_type.type,
		getValue: (item: Discovery) => discoveryTypes.getName(item.discovery_type.type)
	}
});

// ============================================================================
// Discovery Sessions (TanStack Query + SSE)
// ============================================================================

/**
 * Store for tracking which sessions are being cancelled
 * This is UI-only state, not server data
 */
export const cancellingSessions = writable<Map<string, boolean>>(new Map());

/** The discoveries some session update has named, so each one refetches the lists at most once. */
const sessionDiscoveryIds = new Set<string>();

/**
 * Query hook for fetching active discovery sessions
 * @param getEnabled - Getter function that returns whether query is enabled (for reactivity with Svelte 5 runes)
 */
export function useActiveSessionsQuery(getEnabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.discovery.sessions(),
		queryFn: async () => {
			const sessions = unwrapData(
				await apiClient.GET('/api/v1/discoveries/active-sessions', {})
			) as DiscoveryUpdatePayload[];
			observeSessions(sessions, Date.now());
			sessions.forEach(recordSessionActivity);
			return sessions;
		},
		// Sessions change frequently, keep fresh
		staleTime: 5 * 1000,
		enabled: getEnabled()
	}));
}

/**
 * Mutation hook for initiating a discovery session
 */
export function useInitiateDiscoveryMutation() {
	const qc = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (discoveryId: string) => {
			return unwrapData(
				await apiClient.POST('/api/v1/discoveries/start-session', {
					body: discoveryId
				})
			) as DiscoveryUpdatePayload;
		},
		onSuccess: (session: DiscoveryUpdatePayload) => {
			// Add session to cache
			qc.setQueryData<DiscoveryUpdatePayload[]>(queryKeys.discovery.sessions(), (old) => {
				if (!old) return [session];
				const exists = old.find((s) => s.session_id === session.session_id);
				if (exists) {
					return old.map((s) => (s.session_id === session.session_id ? session : s));
				}
				return [...old, session];
			});

			pushSuccess(
				`${session.discovery_type.type} discovery session created with session ID ${session.session_id}`
			);
		}
	}));
}

/**
 * Mutation hook for cancelling a discovery session
 */
export function useCancelDiscoveryMutation() {
	return createMutation(() => ({
		mutationFn: async (sessionId: string) => {
			// Mark as cancelling
			cancellingSessions.update((c) => {
				const m = new Map(c);
				m.set(sessionId, true);
				return m;
			});
			const clearCancelling = () =>
				cancellingSessions.update((c) => {
					const m = new Map(c);
					m.delete(sessionId);
					return m;
				});

			const result = await apiClient
				.POST('/api/v1/discoveries/{session_id}/cancel', {
					params: { path: { session_id: sessionId } }
				})
				.catch((error: unknown) => {
					// A request that never answered (a timeout included) left the session marked as
					// cancelling for good; the stream only clears the mark when the session ends.
					clearCancelling();
					throw error;
				});

			if (!result.response.ok) {
				// Clear cancelling state on failure, before the throw below
				clearCancelling();
			}
			requireSuccess(result);

			return sessionId;
		}
		// Note: Success handling happens via SSE when the "Cancelled" phase is received
	}));
}

// ============================================================================
// Discovery SSE Manager
// ============================================================================

// Track last known progress per session to detect changes
const lastProgress = new Map<string, number>();

function isTerminalPhase(phase: DiscoveryUpdatePayload['phase']): boolean {
	return phase === 'Complete' || phase === 'Cancelled' || phase === 'Failed';
}

/**
 * A failed run's toast, sticky like every failure. A daemon's own failure shows its error. For any
 * other reason the toast names it; a stall shows what to check, since its error only restates
 * that the daemon went quiet.
 */
function pushFailureToast(update: DiscoveryUpdatePayload) {
	const reason = update.reason;
	if ((!reason || reason === 'DaemonReportedFailure') && update.error) {
		pushError(m.discovery_error({ error: update.error }), -1);
		return;
	}
	// A server older than the reason field, with no error to show either.
	if (!reason) return;
	const detail = discoveryTerminalReasons.getMetadata(reason).is_stall
		? discoveryTerminalReasons.getDescription(reason)
		: (update.error ?? discoveryTerminalReasons.getDescription(reason));
	pushError(
		m.discovery_stoppedWithReason({ reason: discoveryTerminalReasons.getName(reason), detail }),
		-1
	);
}

// Throttle configuration for query invalidations
const INVALIDATION_THROTTLE_MS = 1000; // At most 1 invalidation per second

/** Discovery events on the live-update stream (`liveUpdatesSSEManager`). */
class DiscoveryStream {
	/** When the stream last closed. A session list fetched before then is out of date. */
	private closedAt = 0;
	private invalidationPending = false;
	private invalidationTimeout: ReturnType<typeof setTimeout> | null = null;

	/**
	 * Throttled query invalidation - batches multiple invalidation requests
	 * and only executes at most once per INVALIDATION_THROTTLE_MS
	 */
	private scheduleInvalidation() {
		if (this.invalidationPending) {
			// Already have a pending invalidation, skip
			return;
		}

		this.invalidationPending = true;
		this.invalidationTimeout = setTimeout(() => {
			this.invalidationPending = false;
			this.invalidationTimeout = null;

			// Invalidate all relevant queries
			queryClient.invalidateQueries({ queryKey: queryKeys.hosts.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.services.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.daemons.all });
		}, INVALIDATION_THROTTLE_MS);
	}

	/**
	 * The stream closed (disconnect, or a hidden tab): drop the pending invalidation and the
	 * per-session tracking, which only means something while updates arrive.
	 */
	reset() {
		// Clear any pending invalidation
		if (this.invalidationTimeout) {
			clearTimeout(this.invalidationTimeout);
			this.invalidationTimeout = null;
			this.invalidationPending = false;
		}

		// Clear progress tracking for all sessions
		lastProgress.clear();
		sessionLastMessageAt.set(new Map());
		sessionLastActivityAt.set(new Map());
		discoveryStreamConnected.set(false);
		this.closedAt = Date.now();
	}

	/** The stream dropped. Toasts once per lost connection, not on every reconnect attempt. */
	lost() {
		if (get(discoveryStreamConnected)) pushError(m.discovery_lostConnection());
		discoveryStreamConnected.set(false);
		this.closedAt = Date.now();
	}

	opened() {
		// Every session's clock restarts from when the server last heard from its daemon. A
		// session list fetched before the stream closed holds older times than the server's, so
		// it is left to the refetch that follows a reconnect.
		sessionLastMessageAt.set(new Map());
		const cached = queryClient.getQueryState<DiscoveryUpdatePayload[]>(
			queryKeys.discovery.sessions()
		);
		if (cached?.data && cached.dataUpdatedAt > this.closedAt) {
			observeSessions(cached.data, Date.now());
		}
		discoveryStreamConnected.set(true);
	}

	async handleUpdate(update: DiscoveryUpdatePayload) {
		if (isTerminalPhase(update.phase)) {
			forgetSession(update.session_id);
		} else {
			recordSessionMessage(update.session_id, Date.now());
			recordSessionActivity(update);
		}

		// Check if progress increased
		const last = lastProgress.get(update.session_id) || 0;
		const current = update.progress || 0;

		if (current > last) {
			// Schedule throttled invalidation instead of immediate
			this.scheduleInvalidation();
			lastProgress.set(update.session_id, current);
		}

		// Handle terminal phases
		if (update.phase === 'Complete') {
			// The scan completed either way, so that is what the toast says. Warnings are
			// not toasted: a sticky toast carrying several paragraphs is the wrong surface
			// for detail the user needs to read at their own pace, and the run's history
			// card already tags itself "Warnings" and lists them in full.
			pushSuccess(m.discovery_completed({ type: update.discovery_type.type }));
			// Final refresh on completion - do this immediately, not throttled
			await Promise.all([
				queryClient.invalidateQueries({ queryKey: queryKeys.hosts.all }),
				queryClient.invalidateQueries({ queryKey: queryKeys.services.all }),
				queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all }),
				queryClient.invalidateQueries({ queryKey: queryKeys.daemons.all }),
				queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all })
			]);
		} else if (update.phase === 'Cancelled') {
			pushWarning(m.discovery_cancelled());
		} else if (update.phase === 'Failed') {
			pushFailureToast(update);
		}

		// Invalidate org cache until RunFirstScan is recorded
		const org = queryClient.getQueryData<Organization>(queryKeys.organizations.current());
		if (org && !org.setup.includes('RunFirstScan')) {
			queryClient.invalidateQueries({ queryKey: queryKeys.organizations.current() });
		}

		// Update sessions in TanStack cache
		queryClient.setQueryData<DiscoveryUpdatePayload[]>(
			queryKeys.discovery.sessions(),
			(current) => {
				if (!current) current = [];

				// Cleanup for terminal phases
				if (isTerminalPhase(update.phase)) {
					// Clear cancelling state
					cancellingSessions.update((c) => {
						const m = new Map(c);
						m.delete(update.session_id);
						return m;
					});

					lastProgress.delete(update.session_id);

					// Remove completed/cancelled/failed sessions
					return current.filter((session) => session.session_id !== update.session_id);
				}

				// For non-terminal phases, update or add the session
				const existingIndex = current.findIndex((s) => s.session_id === update.session_id);

				if (existingIndex >= 0) {
					const updated = [...current];
					updated[existingIndex] = update;
					return updated;
				} else {
					return [...current, update];
				}
			}
		);

		// If this session references a discovery not yet in cache
		// (e.g. auto-created on daemon registration), refetch discoveries. A paged list
		// holds only its page, so absence from it says nothing: each id refetches once.
		if (update.discovery_id && !sessionDiscoveryIds.has(update.discovery_id)) {
			sessionDiscoveryIds.add(update.discovery_id);
			const discoveries = queryClient.getQueryData<Discovery[]>(queryKeys.discovery.all);
			if (!discoveries?.some((d) => d.id === update.discovery_id)) {
				queryClient.invalidateQueries({ queryKey: queryKeys.discovery.all });
			}
		}
	}
}

export const discoveryStream = new DiscoveryStream();

/** Adds sessions to the active-sessions cache, replacing any it already holds. */
export function upsertSessions(
	qc: ReturnType<typeof useQueryClient>,
	sessions: DiscoveryUpdatePayload[]
) {
	qc.setQueryData<DiscoveryUpdatePayload[]>(queryKeys.discovery.sessions(), (old) => {
		const byId = new Map((old ?? []).map((s) => [s.session_id, s]));
		for (const session of sessions) byId.set(session.session_id, session);
		return [...byId.values()];
	});
}

/**
 * Starts a session for each discovery. On a daemon given several, the first runs and the rest
 * queue behind it.
 */
export function useBulkStartDiscoveriesMutation() {
	const qc = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (discoveryIds: string[]) => {
			return unwrapData(
				await apiClient.POST('/api/v1/discoveries/bulk-start-session', { body: discoveryIds })
			) as DiscoveryUpdatePayload[];
		},
		onSuccess: (sessions: DiscoveryUpdatePayload[]) => {
			upsertSessions(qc, sessions);
			pushSuccess(m.discovery_sessionsStartedToast({ count: sessions.length }));
		}
	}));
}

/**
 * Cancels the sessions of several discoveries. `sessionIds` marks them as cancelling until the
 * stream reports each ended, as the single cancel does.
 */
export function useBulkCancelDiscoveriesMutation() {
	return createMutation(() => ({
		mutationFn: async ({
			discoveryIds,
			sessionIds
		}: {
			discoveryIds: string[];
			sessionIds: string[];
		}) => {
			const mark = (cancelling: boolean) =>
				cancellingSessions.update((c) => {
					const next = new Map(c);
					for (const id of sessionIds) {
						if (cancelling) next.set(id, true);
						else next.delete(id);
					}
					return next;
				});
			mark(true);
			try {
				requireSuccess(
					await apiClient.POST('/api/v1/discoveries/bulk-cancel', { body: discoveryIds })
				);
			} catch (error) {
				// The stream only clears the mark when a session ends, which a refused request
				// never makes happen.
				mark(false);
				throw error;
			}
			return discoveryIds;
		}
		// Note: Success handling happens via SSE when each "Cancelled" phase is received
	}));
}

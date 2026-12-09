/**
 * TanStack Query hooks for Home: the dashboard summary and the Setup list
 */

import { createQuery } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { unwrapData } from '#lib/api/query-helpers.ts';

/**
 * Query hook for fetching the dashboard summary: per-site counts and plan usage
 * @param options.enabled - Optional getter function to control when query is enabled
 */
export function useDashboardQuery(options?: { enabled?: () => boolean }) {
	return createQuery(() => ({
		queryKey: queryKeys.dashboard.summary(),
		queryFn: async () => {
			return unwrapData(await apiClient.GET('/api/v1/dashboard/summary'));
		},
		enabled: options?.enabled?.() ?? true
	}));
}

/**
 * The Setup steps that apply to the caller, each with its state, in the server's order.
 * @param options.enabled - Optional getter function to control when query is enabled
 */
export function useSetupQuery(options?: { enabled?: () => boolean }) {
	return createQuery(() => ({
		queryKey: queryKeys.setup.all,
		queryFn: async () => {
			return unwrapData(await apiClient.GET('/api/v1/setup'));
		},
		enabled: options?.enabled?.() ?? true
	}));
}

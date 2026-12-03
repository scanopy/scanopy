/**
 * TanStack Query hooks for Issues
 */

import { createQuery } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { unwrapData } from '#lib/api/query-helpers.ts';
import { useListPageQuery, type ListPageParams } from '#lib/api/list-page.ts';
import type { IssueEntry } from './issue-list';

/** One page of the Issues the caller sees, grouped and ordered as asked. `list` carries the filters. */
export function useIssuesListQuery(params: () => ListPageParams) {
	return useListPageQuery<IssueEntry>(
		queryKeys.issues.list(),
		({ query, querySerializer }) =>
			apiClient.GET('/api/v1/issues', { params: { query }, querySerializer }),
		params
	);
}

/**
 * The Issues the caller sees, counted by priority, with each one's key and the entities it names.
 * The Bell, the Critical banner, the landing tab and entity chips read it.
 * @param options.enabled - Optional getter function to control when query is enabled
 */
export function useIssueSummaryQuery(options?: { enabled?: () => boolean }) {
	return createQuery(() => ({
		queryKey: queryKeys.issues.summary(),
		queryFn: async () => {
			return unwrapData(await apiClient.GET('/api/v1/issues/summary'));
		},
		enabled: options?.enabled?.() ?? true
	}));
}

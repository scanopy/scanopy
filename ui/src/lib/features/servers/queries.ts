import { createMutation, createQuery } from '@tanstack/svelte-query';
import { apiClient } from '#lib/api/client.ts';
import { queryClient, queryKeys } from '#lib/api/query-client.ts';
import { requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import { useListPageQuery, type ListPageParams } from '#lib/api/list-page.ts';
import type { components } from '#lib/api/schema';

export type Server = components['schemas']['Server'];
/** A server with its status, as the list sends it. */
export type ServerSummary = components['schemas']['ServerSummary'];
export type ServerHealth = components['schemas']['ServerHealth'];
export type ServerInstallSettings = components['schemas']['ServerInstallSettings'];
export type InstanceUsage = components['schemas']['InstanceUsage'];

/**
 * Every server of the organization, each with its status. Refreshed by the live-update stream
 * when a server reports an install stage or checks in.
 */
export function useServersQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.servers.all,
		enabled: enabled(),
		queryFn: async (): Promise<ServerSummary[]> =>
			unwrapData(await apiClient.GET('/api/v1/servers', { params: { query: { limit: 0 } } }))
	}));
}

/** One page of the servers list, paged, filtered and ordered on the server. */
export function useServersListQuery(params: () => ListPageParams) {
	return useListPageQuery<ServerSummary>(
		queryKeys.servers.all,
		({ query, querySerializer }) =>
			apiClient.GET('/api/v1/servers', { params: { query }, querySerializer }),
		params
	);
}

/** The servers counting against each limit on the license key, and the limits. */
export function useServerUsageQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.servers.usage(),
		enabled: enabled(),
		queryFn: async (): Promise<InstanceUsage> =>
			unwrapData(await apiClient.GET('/api/v1/servers/usage', {}))
	}));
}

/** Save the setup form's settings on the server the install will create, and return it. */
export function useSaveServerSetupMutation() {
	return createMutation(() => ({
		mutationFn: async (setup: components['schemas']['ServerSetupRequest']): Promise<Server> =>
			unwrapData(await apiClient.POST('/api/v1/servers/setup', { body: setup })),
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
		}
	}));
}

/** Update a server: its name, or marking an air-gapped server running. */
export function useUpdateServerMutation() {
	return createMutation(() => ({
		mutationFn: async (server: Server): Promise<Server> =>
			unwrapData(
				await apiClient.PUT('/api/v1/servers/{id}', {
					params: { path: { id: server.id } },
					body: server
				})
			),
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
		}
	}));
}

/** Delete a server, freeing its slot on the key. A server still running is recorded again at its next check-in. */
export function useDeleteServerMutation() {
	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(await apiClient.DELETE('/api/v1/servers/{id}', { params: { path: { id } } }));
			return id;
		},
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

/** Delete several servers at once. */
export function useBulkDeleteServersMutation() {
	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			requireSuccess(await apiClient.POST('/api/v1/servers/bulk-delete', { body: ids }));
			return ids;
		},
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

/** The commands that move a server to the latest release, by method, with the key as a placeholder. */
export function useServerUpgradeQuery(id: () => string | null) {
	return createQuery(() => ({
		queryKey: queryKeys.servers.upgrade(id()),
		enabled: id() != null,
		queryFn: async (): Promise<components['schemas']['ServerUpgrade']> =>
			unwrapData(
				await apiClient.GET('/api/v1/servers/{id}/upgrade', {
					params: { path: { id: id() ?? '' } }
				})
			)
	}));
}

/** Record that an air-gapped server runs the release its upgrade offered, which clears Outdated. */
export function useConfirmServerUpgradedMutation() {
	return createMutation(() => ({
		mutationFn: async (id: string): Promise<Server> =>
			unwrapData(
				await apiClient.POST('/api/v1/servers/{id}/upgraded', { params: { path: { id } } })
			),
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
			queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
		}
	}));
}

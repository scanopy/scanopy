import { createMutation, createQuery } from '@tanstack/svelte-query';
import { apiClient } from '#lib/api/client.ts';
import { queryClient, queryKeys } from '#lib/api/query-client.ts';
import { requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import type { components } from '#lib/api/schema';

export type Server = components['schemas']['Server'];
export type ServerSummary = components['schemas']['ServerSummary'];
export type ServersResponse = components['schemas']['ServersResponse'];
export type ServerHealth = components['schemas']['ServerHealth'];
export type ServerInstallSettings = components['schemas']['ServerInstallSettings'];

/**
 * The organization's licensed servers, each with its status, and the slots they use on the key.
 * Refreshed by the live-update stream when a server reports an install stage or checks in.
 */
export function useServersQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.servers.all,
		enabled: enabled(),
		queryFn: async (): Promise<ServersResponse> =>
			unwrapData(await apiClient.GET('/api/v1/servers', {}))
	}));
}

/** Save the setup form's settings on the server the install will create, and return it. */
export function useSaveServerSetupMutation() {
	return createMutation(() => ({
		mutationFn: async (settings: ServerInstallSettings): Promise<Server> =>
			unwrapData(await apiClient.POST('/api/v1/servers/setup', { body: settings })),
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

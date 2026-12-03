import { createQuery, useQueryClient } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { fetchByIds, unwrapData } from '#lib/api/query-helpers.ts';
import type { components } from '#lib/api/schema';

export type Interface = components['schemas']['Interface'];

export function useInterfacesQuery() {
	const queryClient = useQueryClient();
	return createQuery(() => ({
		queryKey: queryKeys.interfaces.all,
		queryFn: () => {
			// Interfaces are populated by hosts query - read from cache
			return queryClient.getQueryData<Interface[]>(queryKeys.interfaces.all) ?? [];
		}
	}));
}

/**
 * Query hook for fetching specific interfaces by IDs (for selective loading).
 *
 * For interfaces that belong to a host other than the ones loaded, such as the interface a
 * virtualizing host presents a network identity from.
 *
 * @param idsGetter - Getter function returning the distinct interface ids to fetch
 */
export function useInterfacesByIds(idsGetter: () => string[]) {
	return createQuery(() => {
		const ids = idsGetter();
		return {
			queryKey: [...queryKeys.interfaces.all, 'byIds', ids],
			queryFn: (): Promise<Interface[]> =>
				fetchByIds(ids, async (batch) =>
					unwrapData(
						await apiClient.GET('/api/v1/interfaces', {
							params: { query: { ids: batch, limit: 0 } }
						})
					)
				),
			enabled: ids.length > 0
		};
	});
}

/**
 * The interfaces of a few hosts, one request per host. For the devices discovery found on one
 * port, to tell which of their interfaces a person could still link it to.
 *
 * @param hostIdsGetter - Getter returning the distinct host ids
 */
export function useInterfacesOfHosts(hostIdsGetter: () => string[]) {
	return createQuery(() => {
		const ids = hostIdsGetter();
		return {
			queryKey: [...queryKeys.interfaces.all, 'byHosts', ids],
			queryFn: async (): Promise<Interface[]> =>
				(
					await Promise.all(
						ids.map(async (id) =>
							unwrapData(
								await apiClient.GET('/api/v1/interfaces', {
									params: { query: { host_id: id, limit: 0 } }
								})
							)
						)
					)
				).flat(),
			enabled: ids.length > 0
		};
	});
}

export type InterfaceNeighbours = components['schemas']['InterfaceNeighbours'];

/**
 * One interface's resolved adjacencies and the raw LLDP/CDP evidence behind them.
 *
 * @param interfaceId - Getter for the interface to read
 * @param enabled - Getter that holds the fetch, for an interface staged in a form and not saved yet
 */
export function useInterfaceNeighboursQuery(
	interfaceId: () => string,
	enabled: () => boolean = () => true
) {
	return createQuery(() => {
		const id = interfaceId();
		return {
			queryKey: [...queryKeys.interfaces.all, 'neighbours', id],
			queryFn: async (): Promise<InterfaceNeighbours> =>
				unwrapData(
					await apiClient.GET('/api/v1/interfaces/{id}/neighbours', { params: { path: { id } } })
				),
			enabled: enabled()
		};
	});
}

/**
 * One host's interfaces, for choosing which of them a link ends on.
 *
 * @param hostId - Getter for the host, or null to hold the fetch
 */
export function useHostInterfacesQuery(hostId: () => string | null) {
	return createQuery(() => {
		const id = hostId();
		return {
			queryKey: [...queryKeys.interfaces.all, 'byHost', id],
			queryFn: async (): Promise<Interface[]> =>
				unwrapData(
					await apiClient.GET('/api/v1/interfaces', {
						params: { query: { host_id: id ?? undefined, limit: 0 } }
					})
				),
			enabled: id !== null
		};
	});
}

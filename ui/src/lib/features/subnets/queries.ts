/**
 * TanStack Query hooks for Subnets
 */

import { createQuery, createMutation, useQueryClient } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { fetchByIds, requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import type { Subnet, SubnetCreatePurpose, SubnetResponse } from './types/base';
import { useListPageQuery, type ListPageParams } from '#lib/api/list-page.ts';

/**
 * Query hook for fetching all subnets
 */
/**
 * Subnets list. Called with no arguments this is the shared full-list cache
 * that topology, host cards and the like read, so any narrowing argument must
 * also change the query key — otherwise a filtered fetch would overwrite the
 * shared cache with a subset.
 */
export function useSubnetsQuery(
	atGetter?: () => string | undefined,
	enabledGetter?: () => boolean
) {
	return createQuery(() => {
		const at = atGetter?.();
		return {
			queryKey: at ? [...queryKeys.subnets.all, 'asOf', at] : queryKeys.subnets.all,
			enabled: enabledGetter?.() ?? true,
			queryFn: async () => {
				return unwrapData(
					await apiClient.GET('/api/v1/subnets', {
						params: { query: { limit: 0, at } }
					})
				);
			}
		};
	});
}

/**
 * The rows the subnets list shows: the user-managed ranges, and one copy of the Internet and Remote
 * Network ranges every site is seeded with. The list, its filter options and its CSV export all
 * send it, so they read the same rows.
 */
export const LISTED_SUBNETS = { user_managed: true, include_shared_ranges: true } as const;

/**
 * One page of the subnets list, paged, filtered, ordered and nested on the server.
 * `user_managed: true` replaces the browser-side `isUserManagedSubnet` filter, which needed every
 * subnet loaded.
 */
export function useSubnetsListQuery(params: () => ListPageParams) {
	return useListPageQuery<SubnetResponse>(
		queryKeys.subnets.all,
		({ query, querySerializer }) =>
			apiClient.GET('/api/v1/subnets', {
				params: { query: { ...query, ...LISTED_SUBNETS } },
				querySerializer
			}),
		params
	);
}

/** The subnets with these ids, such as the ranges heading a nesting group that sit on another page. */
export function useSubnetsByIds(idsGetter: () => string[]) {
	return createQuery(() => {
		const ids = idsGetter();
		return {
			queryKey: [...queryKeys.subnets.all, 'byIds', ids],
			queryFn: async (): Promise<SubnetResponse[]> => {
				if (ids.length === 0) return [];
				return fetchByIds(ids, async (batch) =>
					unwrapData(
						await apiClient.GET('/api/v1/subnets', { params: { query: { ids: batch, limit: 0 } } })
					)
				);
			},
			enabled: ids.length > 0
		};
	});
}

/**
 * Mutation hook for creating a subnet
 */
export function useCreateSubnetMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		// `purpose` is the create flow's first answer, sent with the `subnet_created` event.
		mutationFn: async ({ subnet, purpose }: { subnet: Subnet; purpose?: SubnetCreatePurpose }) => {
			return unwrapData(
				await apiClient.POST('/api/v1/subnets', { params: { query: { purpose } }, body: subnet })
			);
		},
		// A new range changes the nesting and utilization of the ranges around it, which only the
		// server derives, so the list is refetched rather than patched.
		onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all })
	}));
}

/**
 * Mutation hook for updating a subnet
 */
/**
 * Fold a subnet into the range that contains it.
 *
 * The resolution for a range Scanopy assumed that a later reading turned out to cover. Discovery
 * corrects such a range on its own only where the answer is unambiguous; folding several assumed
 * ranges into one means deleting rows, so it is a person's call and this is where they make it.
 */
export function useMergeSubnetMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ id, into }: { id: string; into: string }) => {
			return unwrapData(
				await apiClient.POST('/api/v1/subnets/{id}/merge', {
					params: { path: { id } },
					body: { into }
				})
			);
		},
		// The merged row is gone and the target may have gained addresses, so nothing local is
		// authoritative any more.
		onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all })
	}));
}

/** Confirms several assumed ranges in one request. */
export function useBulkConfirmSubnetsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) =>
			unwrapData(await apiClient.POST('/api/v1/subnets/bulk-confirm', { body: ids })),
		onSuccess: (confirmed: Subnet[]) => {
			const byId = new Map(confirmed.map((s) => [s.id, s]));
			queryClient.setQueryData<SubnetResponse[]>(
				queryKeys.subnets.all,
				(old) => old?.map((s) => ({ ...s, ...byId.get(s.id) })) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all });
		}
	}));
}

export function useUpdateSubnetMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (subnet: Subnet) => {
			return unwrapData(
				await apiClient.PUT('/api/v1/subnets/{id}', {
					params: { path: { id: subnet.id } },
					body: subnet
				})
			);
		},
		onSuccess: (updatedSubnet: Subnet) => {
			// The edited fields land at once; the derived ones (a corrected CIDR moves the nesting)
			// follow from the refetch.
			queryClient.setQueryData<SubnetResponse[]>(
				queryKeys.subnets.all,
				(old) => old?.map((s) => (s.id === updatedSubnet.id ? { ...s, ...updatedSubnet } : s)) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all });
		}
	}));
}

/**
 * Mutation hook for deleting a subnet
 */
export function useDeleteSubnetMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(
				await apiClient.DELETE('/api/v1/subnets/{id}', {
					params: { path: { id } }
				})
			);
			return id;
		},
		onSuccess: (id: string) => {
			queryClient.setQueryData<SubnetResponse[]>(
				queryKeys.subnets.all,
				(old) => old?.filter((s) => s.id !== id) ?? []
			);
			// The ranges that contained it lose its addresses.
			queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all });
		}
	}));
}

/**
 * Mutation hook for bulk deleting subnets
 */
export function useBulkDeleteSubnetsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			requireSuccess(await apiClient.POST('/api/v1/subnets/bulk-delete', { body: ids }));
			return ids;
		},
		onSuccess: (ids: string[]) => {
			queryClient.setQueryData<SubnetResponse[]>(
				queryKeys.subnets.all,
				(old) => old?.filter((s) => !ids.includes(s.id)) ?? []
			);
			queryClient.invalidateQueries({ queryKey: queryKeys.subnets.all });
		}
	}));
}

import { utcTimeZoneSentinel, uuidv4Sentinel } from '#lib/shared/utils/formatting.ts';
import { subnetTypes } from '#lib/shared/stores/metadata.ts';

// ============================================================================
// Utility Functions
// ============================================================================

/**
 * Check if a subnet is a container subnet (CIDR is 0.0.0.0/0 and source is System)
 */
export function isContainerSubnet(subnet: Subnet): boolean {
	return subnet.cidr === '0.0.0.0/0' && subnet.source.type === 'System';
}

/**
 * Whether this subnet belongs to the inventory the user curates, and so belongs in
 * the management lists (Subnets, Sites, Daemon and VLAN tabs).
 *
 * Mirrors `Subnet::is_user_managed` (`backend/src/server/subnets/impl/base.rs`), which
 * the dashboard's subnet count uses — the two must agree or the totals disagree with
 * the pages, as they did in GH #677.
 *
 * Provenance, not category: Scanopy fabricates the per-site `0.0.0.0/0` Internet and
 * Remote supernets and the loopback rows, and those stay out of the way; a subnet the
 * user created is theirs to manage whatever category they gave it.
 *
 * Fails open, like the metadata store it reads: a `subnet_type` this build doesn't
 * recognise yields no metadata, and an unrecognised subnet is shown rather than hidden.
 */
export function isUserManagedSubnet(subnet: Subnet): boolean {
	return (
		subnet.source.type === 'Manual' ||
		!subnetTypes.getMetadata(subnet.subnet_type).is_synthetic_category
	);
}

/**
 * Get a subnet by ID from a list of subnets
 */
export function getSubnetById(subnets: Subnet[], id: string): Subnet | null {
	return subnets.find((s) => s.id === id) ?? null;
}

/**
 * Get a subnet by ID from the cache
 */
export function getSubnetByIdFromCache(
	queryClient: ReturnType<typeof useQueryClient>,
	id: string
): Subnet | null {
	const subnets = queryClient.getQueryData<Subnet[]>(queryKeys.subnets.all) ?? [];
	return subnets.find((s) => s.id === id) ?? null;
}

/**
 * Create empty form data for a new subnet
 */
export function createEmptySubnetFormData(defaultSiteId?: string): Subnet {
	return {
		id: uuidv4Sentinel,
		created_at: utcTimeZoneSentinel,
		updated_at: utcTimeZoneSentinel,
		// A range a person is about to type is theirs to assert; the server stamps this too when it
		// marks the row Manual, and setting it here keeps the form's own value honest in between.
		cidr_source: 'Manual',
		tags: [],
		name: '',
		site_id: defaultSiteId ?? '',
		cidr: '',
		description: '',
		subnet_type: 'Unknown',
		virtualization_service_id: null,
		vlan_ids: [],
		source: {
			type: 'Manual'
		}
	};
}

/**
 * TanStack Query hooks for Shares
 */

import { createQuery, createMutation, useQueryClient } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import { publicApiClient, publicFailure } from '#lib/api/public-client.ts';
import type { Share, CreateUpdateShareRequest } from './types/base';
import type { TopologySearcher } from '#lib/features/topology/search.ts';

/**
 * Query hook for fetching all shares
 */
export function useSharesQuery() {
	return createQuery(() => ({
		queryKey: queryKeys.shares.all,
		queryFn: async () => {
			return unwrapData(
				await apiClient.GET('/api/v1/shares', {
					params: { query: { limit: 0 } }
				})
			);
		}
	}));
}

/**
 * Mutation hook for creating a share
 */
export function useCreateShareMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (request: CreateUpdateShareRequest) => {
			return unwrapData(await apiClient.POST('/api/v1/shares', { body: request }));
		},
		onSuccess: (newShare: Share) => {
			queryClient.setQueryData<Share[]>(queryKeys.shares.all, (old) =>
				old ? [...old, newShare] : [newShare]
			);
		}
	}));
}

/**
 * Mutation hook for updating a share
 */
export function useUpdateShareMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ id, request }: { id: string; request: CreateUpdateShareRequest }) => {
			return unwrapData(
				await apiClient.PUT('/api/v1/shares/{id}', {
					params: { path: { id } },
					body: request
				})
			);
		},
		onSuccess: (updatedShare: Share) => {
			queryClient.setQueryData<Share[]>(
				queryKeys.shares.all,
				(old) => old?.map((s) => (s.id === updatedShare.id ? updatedShare : s)) ?? []
			);
		}
	}));
}

/**
 * Mutation hook for deleting a share
 */
export function useDeleteShareMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(
				await apiClient.DELETE('/api/v1/shares/{id}', {
					params: { path: { id } }
				})
			);
			return id;
		},
		onSuccess: (id: string) => {
			queryClient.setQueryData<Share[]>(
				queryKeys.shares.all,
				(old) => old?.filter((s) => s.id !== id) ?? []
			);
		}
	}));
}

/**
 * Mutation hook for bulk deleting shares
 */
export function useBulkDeleteSharesMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			requireSuccess(await apiClient.POST('/api/v1/shares/bulk-delete', { body: ids }));
			return ids;
		},
		onSuccess: (ids: string[]) => {
			queryClient.setQueryData<Share[]>(
				queryKeys.shares.all,
				(old) => old?.filter((s) => !ids.includes(s.id)) ?? []
			);
		}
	}));
}

import type { PublicShareMetadata, ShareWithTopology, TopologyView } from './types/base';

// ============================================================================
// Public API Functions (no auth required)
// ============================================================================

/**
 * Fetch public share metadata
 */
export async function getPublicShareMetadata(
	shareId: string
): Promise<{ success: boolean; data?: PublicShareMetadata; error?: string }> {
	try {
		const { data, error } = await publicApiClient.GET('/api/v1/shares/public/{id}', {
			params: { path: { id: shareId } }
		});

		if (!data?.success || !data.data) {
			return publicFailure(error, 'Failed to fetch share');
		}

		return { success: true, data: data.data };
	} catch {
		// A rejected fetch: no connection, DNS, CORS.
		return { success: false, error: 'Failed to fetch share' };
	}
}

/**
 * Verify share password and exchange it for a server-issued access token.
 *
 * The returned `access_token` is an opaque string (HS256 JWT) tied to the
 * share's current password hash. Store it and send it on subsequent
 * `/topology` requests in place of the raw password.
 */
export async function verifySharePassword(
	shareId: string,
	password: string
): Promise<{
	success: boolean;
	access_token?: string;
	expires_at?: string;
	error?: string;
}> {
	try {
		const { data, error } = await publicApiClient.POST('/api/v1/shares/public/{id}/verify', {
			params: { path: { id: shareId } },
			body: password
		});

		if (!data?.success || !data.data) {
			return publicFailure(error, 'Invalid password');
		}

		return {
			success: true,
			access_token: data.data.access_token,
			expires_at: data.data.expires_at
		};
	} catch {
		return { success: false, error: 'Failed to verify password' };
	}
}

/**
 * Fetch public share topology. Pass the `access_token` obtained from
 * `verifySharePassword` for password-protected shares. On 401 (expired or
 * tampered token), `code === 'share_token_invalid'` is set so callers can
 * clear the stored token and re-prompt.
 */
export async function getPublicShareTopology(
	shareId: string,
	options: { embed?: boolean; access_token?: string; view: TopologyView }
): Promise<{
	success: boolean;
	data?: ShareWithTopology;
	error?: string;
	code?: string;
}> {
	try {
		const { data, error } = await publicApiClient.POST('/api/v1/shares/public/{id}/topology', {
			params: {
				path: { id: shareId },
				// The server defaults `embed` to false, so it is only sent when asked for.
				query: options.embed ? { embed: true } : undefined
			},
			body: { access_token: options.access_token, view: options.view }
		});

		if (!data?.success || !data.data) {
			return publicFailure(error, 'Failed to fetch topology');
		}

		return { success: true, data: data.data };
	} catch {
		return { success: false, error: 'Failed to fetch topology' };
	}
}

/**
 * The topology search for a share's viewer: the shared site's live entities matching `q`, read
 * through the share with its stored access token. Throws on a refused search, which the overlay
 * shows as no matches.
 */
export function shareTopologySearcher(shareId: string, embed: boolean): TopologySearcher {
	return {
		scope: () => [shareId, embed],
		search: async (q) => {
			const { data } = await publicApiClient.POST('/api/v1/shares/public/{id}/topology/search', {
				params: { path: { id: shareId }, query: embed ? { embed: true } : undefined },
				body: { access_token: getStoredShareAccessToken(shareId) ?? undefined, q }
			});
			if (!data?.success || !data.data) throw new Error('Share search failed');
			return data.data;
		}
	};
}

// ============================================================================
// Utility Functions
// ============================================================================

/**
 * Generate share URL
 */
export function generateShareUrl(shareId: string, theme?: 'light' | 'dark'): string {
	const suffix = theme ? `?theme=${theme}` : '';
	if (typeof window !== 'undefined') {
		return `${window.location.origin}/share/${shareId}${suffix}`;
	}
	return `/share/${shareId}${suffix}`;
}

/**
 * Generate embed URL for a share
 */
export function generateEmbedUrl(shareId: string, theme?: 'light' | 'dark'): string {
	const suffix = theme ? `?theme=${theme}` : '';
	if (typeof window !== 'undefined') {
		return `${window.location.origin}/share/${shareId}/embed${suffix}`;
	}
	return `/share/${shareId}/embed${suffix}`;
}

/**
 * Generate embed code for a share
 */
export function generateEmbedCode(
	shareId: string,
	width: string | number = '100%',
	height: string | number = '600px',
	theme?: 'light' | 'dark'
): string {
	const embedUrl = generateEmbedUrl(shareId, theme);
	const widthStr = typeof width === 'number' ? `${width}px` : width;
	const heightStr = typeof height === 'number' ? `${height}px` : height;
	const borderColor = theme === 'light' ? '#e2e8f0' : '#374151';
	return `<iframe src="${embedUrl}" width="${widthStr}" height="${heightStr}" frameborder="0" style="border: 1px solid ${borderColor}; border-radius: 8px;"></iframe>`;
}

/**
 * Store share access token in session storage.
 *
 * The token (not the raw password) is what's persisted across view
 * switches and iframe reloads. Changing the share password invalidates
 * all outstanding tokens server-side.
 */
export function storeShareAccessToken(shareId: string, token: string): void {
	if (typeof window !== 'undefined') {
		sessionStorage.setItem(`share_token_${shareId}`, token);
	}
}

/**
 * Get stored share access token from session storage
 */
export function getStoredShareAccessToken(shareId: string): string | null {
	if (typeof window !== 'undefined') {
		return sessionStorage.getItem(`share_token_${shareId}`);
	}
	return null;
}

/**
 * Drop the stored access token, e.g. after a 401 from the topology endpoint.
 */
export function clearStoredShareAccessToken(shareId: string): void {
	if (typeof window !== 'undefined') {
		sessionStorage.removeItem(`share_token_${shareId}`);
	}
}

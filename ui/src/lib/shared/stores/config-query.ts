/**
 * TanStack Query hook for server configuration
 */

import { createQuery } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { unwrapData } from '#lib/api/query-helpers.ts';
import type { components } from '#lib/api/schema';

export type OidcProviderMetadata = components['schemas']['OidcProviderMetadata'];
export type DeploymentType = components['schemas']['DeploymentType'];
export type PublicServerConfig = components['schemas']['PublicConfigResponse'];

const LOCKED_CONFIG_REFETCH_MS = 30_000;

export const isLicenseLocked = (cfg: PublicServerConfig) =>
	cfg.license_status === 'expired' ||
	cfg.license_status === 'invalid' ||
	cfg.license_status === 'pending';

// Helper functions for deployment type checks
export const isCloud = (cfg: PublicServerConfig) => cfg.deployment_type === 'cloud';
export const isCommercial = (cfg: PublicServerConfig) => cfg.deployment_type === 'commercial';
export const isCommunity = (cfg: PublicServerConfig) => cfg.deployment_type === 'community';
export const isSelfHosted = (cfg: PublicServerConfig) =>
	cfg.deployment_type === 'commercial' || cfg.deployment_type === 'community';

/**
 * True when this server holds a license signing key. Without one the mint
 * endpoints fail, so the license key card and the self-hosted plans are hidden.
 */
export const isLicenseSigningAvailable = (cfg: PublicServerConfig) => cfg.license_signing_available;

/**
 * Query hook for fetching server configuration
 */
export function useConfigQuery() {
	return createQuery(() => ({
		queryKey: queryKeys.config.all,
		queryFn: async () => {
			return unwrapData(await apiClient.GET('/api/config', {})) as PublicServerConfig;
		},
		staleTime: Infinity, // Config rarely changes
		gcTime: Infinity,
		// A check-in can lift the lock at any moment, and nothing else tells the
		// page, so a locked server watches for it.
		refetchInterval: (query) =>
			query.state.data && isLicenseLocked(query.state.data) ? LOCKED_CONFIG_REFETCH_MS : false
	}));
}

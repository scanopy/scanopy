/**
 * TanStack Query hooks for Hosts
 *
 * Hosts are the parent entity that populates child caches for interfaces, ports, and services.
 */

import {
	createQuery,
	createInfiniteQuery,
	createMutation,
	useQueryClient,
	keepPreviousData
} from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import { fetchByIds, requireSuccess, unwrapData, unwrapEnvelope } from '#lib/api/query-helpers.ts';
import { pushSuccess } from '#lib/shared/stores/feedback.ts';
import { hostDisplayName } from './host-display-name';
import {
	hosts_mergedToast,
	hosts_rescanStartedBulkToast,
	hosts_rescanStartedToast
} from '#lib/paraglide/messages.js';
import { upsertSessions } from '#lib/features/discovery/queries.ts';
import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';
import type {
	Host,
	HostWithAddresses,
	HostResponse,
	HostFormData,
	IPAddress,
	Interface,
	Port,
	CreateHostWithServicesRequest,
	UpdateHostWithServicesRequest,
	CreateHostRequest,
	UpdateHostRequest,
	IPAddressInput,
	PortInput,
	InterfaceInput,
	InterfaceNeighboursInput,
	ServiceInput,
	BindingInput
} from './types/base';
import type { Service } from '#lib/features/services/types/base.ts';
import type { components, operations } from '#lib/api/schema';
import { withListParams } from '#lib/api/list-params.ts';

// Re-export types for convenience
export type { Host, HostResponse, HostFormData, Interface, Port };

/**
 * Extract Host primitive from HostResponse (excludes children).
 * Uses rest spread to automatically include all Host fields.
 * If HostResponse adds new child arrays, TypeScript will error
 * because Host type won't have those fields.
 */
export function toHostPrimitive(response: HostResponse): Host {
	// eslint-disable-next-line @typescript-eslint/no-unused-vars
	const { ip_addresses, ports, services, interfaces, ...hostFields } = response;

	// Normalize optional fields from HostResponse to required nullable fields in Host.
	//
	// The discovered attributes, hostname included, go the other way: `HostResponse` still sends
	// them as nullable strings, while on `Host` each travels with the source that produced it, so
	// absence is `undefined` — a value with no source is not a state that exists.
	return {
		...hostFields,
		description: hostFields.description ?? null,
		virtualization_metadata: hostFields.virtualization_metadata ?? null,
		virtualization_service_id: hostFields.virtualization_service_id ?? null,
		virtualization_interface_id: hostFields.virtualization_interface_id ?? null,
		credential_assignments: hostFields.credential_assignments ?? [],
		hostname: hostFields.hostname ?? undefined,
		sys_descr: hostFields.sys_descr ?? undefined,
		sys_object_id: hostFields.sys_object_id ?? undefined,
		sys_location: hostFields.sys_location ?? undefined,
		sys_contact: hostFields.sys_contact ?? undefined,
		management_url: hostFields.management_url ?? undefined,
		chassis_id: hostFields.chassis_id ?? undefined,
		sys_name: hostFields.sys_name ?? undefined,
		manufacturer: hostFields.manufacturer ?? undefined,
		model: hostFields.model ?? undefined,
		serial_number: hostFields.serial_number ?? undefined,
		asset_tag: hostFields.asset_tag ?? undefined,
		firmware_revision: hostFields.firmware_revision ?? undefined,
		software_revision: hostFields.software_revision ?? undefined,
		os: hostFields.os ?? undefined
	};
}

/** A host primitive that keeps its addresses, for pickers and cards that show and search them. */
export function toHostWithAddresses(response: HostResponse): HostWithAddresses {
	return { ...toHostPrimitive(response), ip_addresses: response.ip_addresses };
}

/**
 * Extract Host primitive from HostFormData (excludes children).
 * Uses rest spread to automatically include all Host fields.
 */
export function formDataToHostPrimitive(formData: HostFormData): Host {
	// eslint-disable-next-line @typescript-eslint/no-unused-vars
	const { ip_addresses, ports, services, interfaces, ...hostFields } = formData;
	return hostFields;
}

/**
 * Helper to convert Service binding to BindingInput format for API
 */
function toBindingInput(binding: Service['bindings'][0]): BindingInput {
	if (binding.type === 'IPAddress') {
		return {
			type: 'IPAddress',
			id: binding.id,
			ip_address_id: binding.ip_address_id
		};
	} else {
		return {
			type: 'Port',
			id: binding.id,
			port_id: binding.port_id,
			ip_address_id: binding.ip_address_id ?? undefined
		};
	}
}

/**
 * Transform HostFormData to CreateHostRequest format for API.
 * Now includes services for single-step host creation with all children.
 */
function toCreateHostRequest(formData: HostFormData): CreateHostRequest {
	return {
		name: formData.name,
		site_id: formData.site_id,
		hostname: formData.hostname ?? null,
		description: formData.description,
		virtualization_metadata: formData.virtualization_metadata,
		virtualization_service_id: formData.virtualization_service_id,
		virtualization_interface_id: formData.virtualization_interface_id,
		tags: formData.tags,
		ip_addresses: formData.ip_addresses.map((iface, index): IPAddressInput => ({
			id: iface.id,
			subnet_id: iface.subnet_id,
			ip_address: iface.ip_address,
			mac_address: iface.mac_address,
			name: iface.name,
			position: index // Use array order as position
		})),
		ports: formData.ports.map((port): PortInput => ({
			id: port.id,
			number: port.number,
			protocol: port.protocol
		})),
		services: formData.services.map((service, index): ServiceInput => ({
			id: service.id,
			service_definition: service.service_definition,
			name: service.name,
			bindings: service.bindings.map(toBindingInput),
			virtualization_metadata: service.virtualization_metadata,
			virtualization_service_id: service.virtualization_service_id,
			tags: service.tags,
			position: index
		}))
	};
}

/** The host list endpoint's query. */
type HostListQuery = NonNullable<operations['list_hosts']['parameters']['query']>;

/**
 * Query options for host list queries: the page, an as-of time, and the list's view as the
 * endpoint's own params (search, filters, ordering), which `DataControls` builds and the URL shows.
 */
export type HostQueryOptions = Pick<HostListQuery, 'limit' | 'offset' | 'at'> & {
	list?: URLSearchParams;
};

/**
 * Pagination metadata from API response. Derived from the generated schema so
 * fields the server adds (e.g. per-group totals) reach consumers automatically.
 */
export type PaginationMeta = components['schemas']['PaginationMeta'];

/**
 * Result of a paginated query
 */
export interface PaginatedResult<T> {
	items: T[];
	pagination: PaginationMeta | null;
}

/**
 * Query hook for fetching hosts with optional pagination and ordering
 * Populates interfaces, ports, and services caches from the response
 *
 * @param optionsOrGetter - Query options or getter function returning options.
 *                          Use getter function for reactive options (e.g., when offset or ordering changes).
 *                          Omit or pass {} for default (limit=50).
 *                          Pass { limit: 0 } for unlimited (all hosts).
 */
/**
 * Write `responses`' children into the flat child caches (`ipAddresses`, `ports`, `services`,
 * `interfaces`), replacing what they held for those hosts and keeping every other host's.
 */
function mergeHostChildren(
	queryClient: ReturnType<typeof useQueryClient>,
	responses: HostResponse[]
) {
	const hostIds = new Set(responses.map((r) => r.id));
	const merge =
		<T extends { host_id: string }>(fresh: T[]) =>
		(old: T[] | undefined): T[] =>
			old ? [...old.filter((c) => !hostIds.has(c.host_id)), ...fresh] : fresh;
	queryClient.setQueryData<IPAddress[]>(
		queryKeys.ipAddresses.all,
		merge(responses.flatMap((r) => r.ip_addresses))
	);
	queryClient.setQueryData<Port[]>(queryKeys.ports.all, merge(responses.flatMap((r) => r.ports)));
	queryClient.setQueryData<Service[]>(
		queryKeys.services.all,
		merge(responses.flatMap((r) => r.services))
	);
	queryClient.setQueryData<Interface[]>(
		queryKeys.interfaces.all,
		merge(responses.flatMap((r) => r.interfaces))
	);
}

export function useHostsQuery(optionsOrGetter: HostQueryOptions | (() => HostQueryOptions) = {}) {
	const queryClient = useQueryClient();

	return createQuery(() => {
		const options = typeof optionsOrGetter === 'function' ? optionsOrGetter() : optionsOrGetter;

		return {
			queryKey: queryKeys.hosts.list({
				limit: options.limit,
				offset: options.offset,
				at: options.at,
				list: options.list?.toString()
			}),
			queryFn: async (): Promise<PaginatedResult<Host>> => {
				const envelope = unwrapEnvelope(
					await apiClient.GET('/api/v1/hosts', {
						params: { query: { limit: options.limit, offset: options.offset, at: options.at } },
						querySerializer: withListParams(options.list)
					})
				);

				const responses = envelope.data;
				mergeHostChildren(queryClient, responses);

				// Return host primitives with pagination metadata
				return {
					items: responses.map(toHostPrimitive),
					pagination: envelope.meta?.pagination ?? null
				};
			},
			// Keep showing previous page data while fetching next page
			placeholderData: keepPreviousData
		};
	});
}

/**
 * Options for {@link useHostSummariesQuery}. Deliberately narrower than
 * {@link HostQueryOptions}: a summary query is for picking and labelling hosts,
 * so it takes scoping and ordering but no offset paging.
 */
export interface HostSummaryQueryOptions {
	/** Filter by site ID. Prefer this over an org-wide query wherever the surface is site-scoped. */
	site_id?: string;
	/** Filter by specific host IDs. */
	ids?: string[];
	/** Filter by tag IDs (returns hosts that have ANY of the specified tags). */
	tag_ids?: string[];
	/** Maximum number of results. Defaults to 0 (no limit) — scope with `site_id` or `ids`. */
	limit?: number;
	/** As-of timestamp (ISO 8601) for a snapshot read instead of live state. */
	at?: string;
	/**
	 * Set false to hold the fetch — e.g. a picker inside a modal that is rendered
	 * unconditionally but not yet open. Excluded from the query key, so toggling it
	 * reuses the same cache entry rather than starting a new one.
	 */
	enabled?: boolean;
}

/**
 * Query hook for host identity only — no nested children.
 *
 * Use this for anything that needs hosts as *labels or options*: name lookups,
 * pickers, per-site lists. It requests `include_children=false`, so the
 * response carries the host row, its tags and its ip_addresses but not ports,
 * services or interfaces — which are the bulk of a host payload. The addresses
 * stay because a host's title can be its address, and pickers show and search them.
 *
 * Deliberately a separate hook rather than an option on {@link useHostsQuery},
 * for two reasons:
 *
 *  1. `useHostsQuery` populates the ip-addresses/ports/services/interfaces
 *     caches as a side effect, and that write *replaces* every cached row for
 *     the hosts in its response. A children-free response run through it would
 *     silently delete real child rows for those hosts. This hook has no such
 *     side effect, which is only safe because it never claims to carry children.
 *     Its addresses stay on the returned hosts and never reach the ip-addresses cache.
 *  2. It keys off `['hosts','summary',…]`, so a summary result can never be
 *     mistaken for — or dedupe against — a full nested `['hosts','list',…]`
 *     entry that some other feature is relying on.
 *
 * If you need children, you need {@link useHostsQuery} (paginated) or
 * `GET /api/v1/hosts/{id}` for a single host.
 *
 * @param optionsOrGetter - Options, or a getter for reactive options.
 */
export function useHostSummariesQuery(
	optionsOrGetter: HostSummaryQueryOptions | (() => HostSummaryQueryOptions) = {}
) {
	return createQuery(() => {
		const { enabled = true, ...options } =
			typeof optionsOrGetter === 'function' ? optionsOrGetter() : optionsOrGetter;
		// An explicitly empty id list means "nothing to look up", not "fetch everything".
		const hasEmptyIdFilter = options.ids !== undefined && options.ids.length === 0;

		return {
			queryKey: [...queryKeys.hosts.all, 'summary', options],
			queryFn: async (): Promise<PaginatedResult<HostWithAddresses>> => {
				const envelope = unwrapEnvelope(
					await apiClient.GET('/api/v1/hosts', {
						params: {
							query: {
								// One site stays the ergonomic shape for a picker; the
								// wire param takes a list.
								site_ids: options.site_id ? [options.site_id] : undefined,
								ids: options.ids,
								tag_ids: options.tag_ids,
								limit: options.limit ?? 0,
								at: options.at,
								include_children: false
							}
						}
					})
				);

				return {
					items: envelope.data.map(toHostWithAddresses),
					pagination: envelope.meta?.pagination ?? null
				};
			},
			enabled: enabled && !hasEmptyIdFilter,
			placeholderData: keepPreviousData
		};
	});
}

/** Hosts per page in a host picker. */
const HOST_PICKER_PAGE_SIZE = 50;

/** Options for {@link useHostPickerQuery}. */
export interface HostPickerQueryOptions {
	/** Filter by site ID. Omit for a picker that spans every site the user can see. */
	site_id?: string;
	/** Server-side search: name, hostname, sysName, chassis id, serial, asset tag, description, IPs, MACs, services. */
	search?: string;
	/** Set false to hold the fetch until the picker is shown. Excluded from the query key. */
	enabled?: boolean;
}

/**
 * Infinite query behind every host picker: pages of {@link HostWithAddresses}, ordered by the
 * title the picker shows and searched on the server.
 *
 * Searching on the server is what lets a picker page at all: a client-side filter over the loaded
 * pages would miss every match on a page not yet fetched. The server's `search` also matches
 * fields a picker row can't show in full (every address, MACs, description), so a host is found by
 * anything that identifies it.
 *
 * Same cache rules as {@link useHostSummariesQuery}: keyed under `['hosts','picker',…]` and writes
 * no child cache.
 *
 * @param optionsOrGetter - Options, or a getter for reactive options.
 */
export function useHostPickerQuery(
	optionsOrGetter: HostPickerQueryOptions | (() => HostPickerQueryOptions) = {}
) {
	return createInfiniteQuery(() => {
		const { enabled = true, ...options } =
			typeof optionsOrGetter === 'function' ? optionsOrGetter() : optionsOrGetter;
		const search = options.search?.trim() || undefined;

		return {
			queryKey: [...queryKeys.hosts.all, 'picker', { ...options, search }],
			queryFn: async ({ pageParam }: { pageParam: number }) => {
				const envelope = unwrapEnvelope(
					await apiClient.GET('/api/v1/hosts', {
						params: {
							query: {
								site_ids: options.site_id ? [options.site_id] : undefined,
								search,
								limit: HOST_PICKER_PAGE_SIZE,
								offset: pageParam,
								order_by: 'name',
								order_direction: 'asc',
								include_children: false
							}
						}
					})
				);

				return {
					items: envelope.data.map(toHostWithAddresses),
					pagination: envelope.meta?.pagination ?? null
				};
			},
			initialPageParam: 0,
			getNextPageParam: (last: PaginatedResult<HostWithAddresses>) =>
				last.pagination?.has_more ? last.pagination.offset + last.pagination.limit : undefined,
			enabled,
			placeholderData: keepPreviousData
		};
	});
}

/**
 * Query hook for fetching specific hosts by IDs (for selective loading)
 * Used for lookups where only a subset of hosts is needed (e.g., service → host name)
 *
 * With `children`, the hosts' children are fetched too and written to the flat child caches, as
 * the paged hosts query does for its page. An editor opened on a host off that page (from the
 * topology, a search, another entity's link) reads its children there, and hydrates its form once.
 *
 * @param idsGetter - Getter function returning array of host IDs to fetch
 */
export function useHostsByIds(idsGetter: () => string[], { children = false } = {}) {
	const queryClient = useQueryClient();
	return createQuery(() => {
		const ids = idsGetter();

		return {
			queryKey: [...queryKeys.hosts.all, 'byIds', ids, children ? 'children' : 'primitives'],
			queryFn: async (): Promise<Host[]> => {
				if (ids.length === 0) return [];

				const hostResponses = await fetchByIds(ids, async (batch) =>
					unwrapData(
						await apiClient.GET('/api/v1/hosts', {
							params: {
								query: {
									ids: batch,
									limit: 0, // No pagination when fetching by IDs
									// Without `children`, the nested entities would be downloaded and
									// thrown away: primitives drop them and no cache is written.
									include_children: children
								}
							}
						})
					)
				);

				if (children) mergeHostChildren(queryClient, hostResponses);
				return hostResponses.map(toHostPrimitive);
			},
			enabled: ids.length > 0
		};
	});
}

/**
 * Refetch every host list and the field values the list filters offer. A host write also moves
 * the services' field values: the host titles services group under, and the services a host runs.
 */
function invalidateHostLists(queryClient: ReturnType<typeof useQueryClient>) {
	queryClient.invalidateQueries({ queryKey: queryKeys.hosts.lists() });
	queryClient.invalidateQueries({ queryKey: queryKeys.hosts.fieldValues() });
	queryClient.invalidateQueries({ queryKey: queryKeys.services.fieldValues() });
}

/**
 * Mutation hook for creating a host
 */
export function useCreateHostMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (data: CreateHostWithServicesRequest) => {
			const request = toCreateHostRequest(data.host);
			return unwrapData(await apiClient.POST('/api/v1/hosts', { body: request }));
		},
		onSuccess: (response: HostResponse) => {
			// Invalidate all host list queries to refetch with updated data
			invalidateHostLists(queryClient);
			// credential_assignments changes are reflected on credentials' host_assignments
			queryClient.invalidateQueries({ queryKey: queryKeys.credentials.all });

			// Add children to their caches
			queryClient.setQueryData<IPAddress[]>(queryKeys.ipAddresses.all, (old) =>
				old ? [...old, ...response.ip_addresses] : response.ip_addresses
			);
			queryClient.setQueryData<Port[]>(queryKeys.ports.all, (old) =>
				old ? [...old, ...response.ports] : response.ports
			);
			queryClient.setQueryData<Service[]>(queryKeys.services.all, (old) =>
				old ? [...old, ...response.services] : response.services
			);
			queryClient.setQueryData<Interface[]>(queryKeys.interfaces.all, (old) =>
				old ? [...old, ...response.interfaces] : response.interfaces
			);
		}
	}));
}

/**
 * Mutation hook for updating a host.
 * All entities (interfaces, ports, services, bindings) use client-provided UUIDs.
 * Backend determines create vs update by checking if the ID exists for this host.
 */
export function useUpdateHostMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (data: UpdateHostWithServicesRequest) => {
			const request: UpdateHostRequest = {
				id: data.host.id,
				name: data.host.name,
				hostname: data.host.hostname ?? null,
				description: data.host.description,
				virtualization_metadata: data.host.virtualization_metadata,
				virtualization_service_id: data.host.virtualization_service_id,
				virtualization_interface_id: data.host.virtualization_interface_id,
				tags: data.host.tags,
				credential_assignments: data.host.credential_assignments ?? undefined,
				expected_updated_at: data.host.updated_at,
				...(data.facts ?? {}),
				// Only send arrays if provided (undefined = preserve existing)
				ip_addresses: data.ip_addresses
					? data.ip_addresses.map((iface, index): IPAddressInput => ({
							id: iface.id,
							subnet_id: iface.subnet_id,
							ip_address: iface.ip_address,
							mac_address: iface.mac_address,
							name: iface.name,
							position: index
						}))
					: undefined,
				ports: data.ports
					? data.ports.map((port): PortInput => ({
							id: port.id,
							number: port.number,
							protocol: port.protocol
						}))
					: undefined,
				services: data.services
					? data.services.map((service, index): ServiceInput => ({
							id: service.id,
							service_definition: service.service_definition,
							name: service.name,
							bindings: service.bindings.map(toBindingInput),
							virtualization_metadata: service.virtualization_metadata,
							virtualization_service_id: service.virtualization_service_id,
							tags: service.tags,
							position: index
						}))
					: undefined,
				interfaces: data.interfaces
					? data.interfaces.map((iface): InterfaceInput => ({
							id: iface.id,
							if_index: iface.if_index ?? null,
							if_descr: iface.if_descr ?? null,
							if_name: iface.if_name ?? null,
							if_alias: iface.if_alias ?? null,
							if_type: iface.if_type ?? null,
							ip_address_id: iface.ip_address_id ?? null
						}))
					: undefined,
				interface_neighbours: data.interface_neighbours
					? Object.entries(data.interface_neighbours).map(
							([interface_id, devices]): InterfaceNeighboursInput => ({
								interface_id,
								neighbours: devices.map(({ host_id, interface_id }) => ({ host_id, interface_id }))
							})
						)
					: undefined
			};

			const response = unwrapData(
				await apiClient.PUT('/api/v1/hosts/{id}', {
					params: { path: { id: data.host.id } },
					body: request
				})
			);

			return { response, interfaceNeighboursSent: !!data.interface_neighbours };
		},
		onSuccess: ({ response, interfaceNeighboursSent }) => {
			const hostId = response.id;

			// Invalidate all host list queries to refetch with updated data
			invalidateHostLists(queryClient);
			// credential_assignments changes are reflected on credentials' host_assignments
			queryClient.invalidateQueries({ queryKey: queryKeys.credentials.all });

			// Replace ip addresses for this host
			queryClient.setQueryData<IPAddress[]>(queryKeys.ipAddresses.all, (old) => {
				const others = old?.filter((i) => i.host_id !== hostId) ?? [];
				return [...others, ...response.ip_addresses];
			});

			// Replace ports for this host
			queryClient.setQueryData<Port[]>(queryKeys.ports.all, (old) => {
				const others = old?.filter((p) => p.host_id !== hostId) ?? [];
				return [...others, ...response.ports];
			});

			// Replace services for this host (synced via host endpoint with positions)
			queryClient.setQueryData<Service[]>(queryKeys.services.all, (old) => {
				const others = old?.filter((s) => s.host_id !== hostId) ?? [];
				return [...others, ...response.services];
			});

			// Replace interfaces for this host
			queryClient.setQueryData<Interface[]>(queryKeys.interfaces.all, (old) => {
				const others = old?.filter((e) => e.host_id !== hostId) ?? [];
				return [...others, ...response.interfaces];
			});

			// Connected devices saved with the host: the interface panels and the map read them.
			if (interfaceNeighboursSent) {
				queryClient.invalidateQueries({ queryKey: [...queryKeys.interfaces.all, 'neighbours'] });
				queryClient.invalidateQueries({ queryKey: queryKeys.topology.all });
			}
		}
	}));
}

/**
 * Confirm or dismiss an unconfirmed host: one a neighbour advertised or a switch learned the MAC
 * of. Confirming makes it a host a person vouches for; dismissing sets it aside so lists, the map
 * and scan warnings leave it out and later scans don't create it again.
 */
/**
 * Put the hosts as the server returned them into every cached host list, then refetch. A view
 * that opens on one of them straight after (the editor after Confirm and label) reads the stored
 * `updated_at` rather than the one from before the write, which the editor would send back as a
 * stale `expected_updated_at`.
 */
export function writeHostsToLists(
	queryClient: ReturnType<typeof useQueryClient>,
	responses: HostResponse[]
) {
	const written = new Map(responses.map((r) => [r.id, toHostPrimitive(r)]));
	queryClient.setQueriesData<PaginatedResult<Host>>({ queryKey: queryKeys.hosts.lists() }, (old) =>
		old?.items ? { ...old, items: old.items.map((host) => written.get(host.id) ?? host) } : old
	);
	invalidateHostLists(queryClient);
}

export function useSettleUnconfirmedHostMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ hostId, action }: { hostId: string; action: 'confirm' | 'dismiss' }) => {
			const path =
				action === 'confirm' ? '/api/v1/hosts/{id}/confirm' : '/api/v1/hosts/{id}/dismiss';
			return unwrapData(await apiClient.POST(path, { params: { path: { id: hostId } } }));
		},
		onSuccess: (response) => {
			writeHostsToLists(queryClient, [response]);
			queryClient.invalidateQueries({ queryKey: queryKeys.topology.all });
		}
	}));
}

/** Confirms or dismisses several unconfirmed hosts in one request. */
export function useBulkSettleUnconfirmedHostsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ ids, action }: { ids: string[]; action: 'confirm' | 'dismiss' }) => {
			const path =
				action === 'confirm' ? '/api/v1/hosts/bulk-confirm' : '/api/v1/hosts/bulk-dismiss';
			return unwrapData(await apiClient.POST(path, { body: ids }));
		},
		onSuccess: (responses) => {
			writeHostsToLists(queryClient, responses);
			queryClient.invalidateQueries({ queryKey: queryKeys.topology.all });
		}
	}));
}

/**
 * Mutation hook for deleting a host
 */
export function useDeleteHostMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(
				await apiClient.DELETE('/api/v1/hosts/{id}', {
					params: { path: { id } }
				})
			);
			return id;
		},
		onSuccess: (id: string) => {
			// Invalidate all host list queries to refetch with updated data
			invalidateHostLists(queryClient);

			// Remove children from their caches
			queryClient.setQueryData<IPAddress[]>(
				queryKeys.ipAddresses.all,
				(old) => old?.filter((i) => i.host_id !== id) ?? []
			);
			queryClient.setQueryData<Port[]>(
				queryKeys.ports.all,
				(old) => old?.filter((p) => p.host_id !== id) ?? []
			);
			queryClient.setQueryData<Service[]>(
				queryKeys.services.all,
				(old) => old?.filter((s) => s.host_id !== id) ?? []
			);
			queryClient.setQueryData<Interface[]>(
				queryKeys.interfaces.all,
				(old) => old?.filter((e) => e.host_id !== id) ?? []
			);
		}
	}));
}

/**
 * Mutation hook for bulk deleting hosts
 */
export function useBulkDeleteHostsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			requireSuccess(await apiClient.POST('/api/v1/hosts/bulk-delete', { body: ids }));
			return ids;
		},
		onSuccess: (ids: string[]) => {
			const idSet = new Set(ids);

			// Invalidate all host list queries to refetch with updated data
			invalidateHostLists(queryClient);

			// Remove children from their caches
			queryClient.setQueryData<IPAddress[]>(
				queryKeys.ipAddresses.all,
				(old) => old?.filter((i) => !idSet.has(i.host_id)) ?? []
			);
			queryClient.setQueryData<Port[]>(
				queryKeys.ports.all,
				(old) => old?.filter((p) => !idSet.has(p.host_id)) ?? []
			);
			queryClient.setQueryData<Service[]>(
				queryKeys.services.all,
				(old) => old?.filter((s) => !idSet.has(s.host_id)) ?? []
			);
			queryClient.setQueryData<Interface[]>(
				queryKeys.interfaces.all,
				(old) => old?.filter((e) => !idSet.has(e.host_id)) ?? []
			);
		}
	}));
}

/**
 * Mutation hook for merging hosts
 */
export function useMergeHostsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({
			destinationHostId,
			otherHostId,
			otherHostName
		}: {
			destinationHostId: string;
			otherHostId: string;
			otherHostName?: string;
		}) => {
			const response = unwrapData(
				await apiClient.POST('/api/v1/hosts/{id}/merge/{other_id}', {
					params: { path: { id: destinationHostId, other_id: otherHostId } }
				})
			);
			return { response, otherHostId, otherHostName };
		},
		onSuccess: ({ response, otherHostId, otherHostName }) => {
			// Invalidate all host list queries to refetch with updated data
			invalidateHostLists(queryClient);

			// Remove children of the merged-away host and update destination host children
			queryClient.setQueryData<IPAddress[]>(queryKeys.ipAddresses.all, (old) => {
				const others =
					old?.filter((i) => i.host_id !== otherHostId && i.host_id !== response.id) ?? [];
				return [...others, ...response.ip_addresses];
			});
			queryClient.setQueryData<Port[]>(queryKeys.ports.all, (old) => {
				const others =
					old?.filter((p) => p.host_id !== otherHostId && p.host_id !== response.id) ?? [];
				return [...others, ...response.ports];
			});
			queryClient.setQueryData<Service[]>(queryKeys.services.all, (old) => {
				const others =
					old?.filter((s) => s.host_id !== otherHostId && s.host_id !== response.id) ?? [];
				return [...others, ...response.services];
			});
			queryClient.setQueryData<Interface[]>(queryKeys.interfaces.all, (old) => {
				const others =
					old?.filter((e) => e.host_id !== otherHostId && e.host_id !== response.id) ?? [];
				return [...others, ...response.interfaces];
			});

			if (otherHostName) {
				pushSuccess(
					hosts_mergedToast({
						source: otherHostName,
						destination: hostDisplayName(response)
					})
				);
			}
		}
	}));
}

/**
 * Rescan a single host.
 *
 * Returns a discovery session, so the result streams over the same SSE channel
 * as any other scan — seed the sessions cache and connect, or the UI won't see
 * it until the next poll. Refusals (never scanned, daemon gone, daemon too old,
 * daemon not on a subnet holding the host's IPs) come back as a 400 whose
 * message the API client toasts automatically.
 */
export function useRescanHostMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async ({ id }: { id: string; name?: string }) => {
			return unwrapData(
				await apiClient.POST('/api/v1/hosts/{id}/rescan', {
					params: { path: { id } }
				})
			) as DiscoveryUpdatePayload;
		},
		onSuccess: (session: DiscoveryUpdatePayload, { name }) => {
			queryClient.setQueryData<DiscoveryUpdatePayload[]>(queryKeys.discovery.sessions(), (old) => {
				if (!old) return [session];
				const exists = old.find((s) => s.session_id === session.session_id);
				return exists
					? old.map((s) => (s.session_id === session.session_id ? session : s))
					: [...old, session];
			});

			pushSuccess(hosts_rescanStartedToast({ name: name ?? '' }));
		}
	}));
}

/**
 * Hydrate a Host primitive to HostFormData using TanStack Query cache.
 * Used for form editing where the full form structure is needed.
 */
export function hydrateHostToFormData(
	host: Host,
	queryClient: ReturnType<typeof useQueryClient>
): HostFormData {
	const allIPAddresses = queryClient.getQueryData<IPAddress[]>(queryKeys.ipAddresses.all) ?? [];
	const allPorts = queryClient.getQueryData<Port[]>(queryKeys.ports.all) ?? [];
	const allServices = queryClient.getQueryData<Service[]>(queryKeys.services.all) ?? [];
	const allInterfaces = queryClient.getQueryData<Interface[]>(queryKeys.interfaces.all) ?? [];

	// Sort explicitly rather than trusting the cache's arrival order. The form's
	// ListManagers render these in array order and `useUpdateHostMutation` writes
	// `position: index` back from that order — so if the cache is ever populated
	// from a source with different ordering (the standalone child endpoints return
	// `created_at ASC`, not `position ASC`), opening a host and saving it would
	// silently rewrite and persist the user's ordering.
	return {
		...host,
		// `position` is optional on IPAddress; unordered entries sort first.
		ip_addresses: allIPAddresses
			.filter((i) => i.host_id === host.id)
			.toSorted((a, b) => (a.position ?? 0) - (b.position ?? 0)),
		ports: allPorts.filter((p) => p.host_id === host.id),
		services: allServices
			.filter((s) => s.host_id === host.id)
			.toSorted((a, b) => a.position - b.position),
		interfaces: allInterfaces
			.filter((e) => e.host_id === host.id)
			// Unread indexes sort last, matching the `if_index ASC` the server orders by: a port
			// learned from a neighbour's advertisement has none.
			.toSorted((a, b) => (a.if_index ?? Infinity) - (b.if_index ?? Infinity)),
		// SNMP fields from host
		sys_descr: host.sys_descr,
		sys_object_id: host.sys_object_id,
		sys_location: host.sys_location,
		sys_contact: host.sys_contact,
		management_url: host.management_url,
		chassis_id: host.chassis_id,
		sys_name: host.sys_name,
		// Hardware identity from host
		manufacturer: host.manufacturer,
		model: host.model,
		serial_number: host.serial_number,
		firmware_revision: host.firmware_revision,
		software_revision: host.software_revision,
		os: host.os ?? undefined,
		credential_assignments: host.credential_assignments ?? []
	};
}

import { utcTimeZoneSentinel, uuidv4Sentinel } from '#lib/shared/utils/formatting.ts';

// ============================================================================
// Utility Functions
// ============================================================================

/**
 * Create empty form data for creating a new host.
 * @param defaultSiteId - Optional site ID to use as default.
 */
export function createEmptyHostFormData(defaultSiteId?: string): HostFormData {
	return {
		id: uuidv4Sentinel,
		created_at: utcTimeZoneSentinel,
		updated_at: utcTimeZoneSentinel,
		name: '',
		description: null,
		tags: [],
		services: [],
		ip_addresses: [],
		ports: [],
		source: {
			type: 'Manual'
		},
		virtualization_metadata: null,
		virtualization_service_id: null,
		virtualization_interface_id: null,
		site_id: defaultSiteId ?? '',
		// The discovered attributes are simply absent on a host nothing has scanned yet. They each
		// travel with the source that produced them, so there is no value here without one — which
		// is why these are omitted rather than set to null.
		credential_assignments: [],
		interfaces: []
	};
}

/**
 * Get a host by ID from the cache.
 * Searches through all paginated host query caches.
 */
export function getHostByIdFromCache(
	queryClient: ReturnType<typeof useQueryClient>,
	id: string
): Host | null {
	// Get all data from paginated host list queries
	const queriesData = queryClient.getQueriesData<PaginatedResult<Host>>({
		queryKey: queryKeys.hosts.lists()
	});

	for (const [, data] of queriesData) {
		if (data?.items) {
			const found = data.items.find((h) => h.id === id);
			if (found) return found;
		}
	}

	return null;
}

/**
 * Get a host by interface ID from the cache.
 * Searches through all paginated host query caches.
 */
export function getHostFromIPAddressIdFromCache(
	queryClient: ReturnType<typeof useQueryClient>,
	interfaceId: string
): Host | null {
	const interfaces = queryClient.getQueryData<Interface[]>(queryKeys.interfaces.all) ?? [];
	const iface = interfaces.find((i) => i.id === interfaceId);
	if (!iface) return null;

	return getHostByIdFromCache(queryClient, iface.host_id);
}

/**
 * Rescans several hosts. Hosts the same daemon last found share one rescan, so this starts one
 * session per daemon.
 */
export function useBulkRescanHostsMutation() {
	const queryClient = useQueryClient();

	return createMutation(() => ({
		mutationFn: async (ids: string[]) => {
			return unwrapData(
				await apiClient.POST('/api/v1/hosts/bulk-rescan', { body: ids })
			) as DiscoveryUpdatePayload[];
		},
		onSuccess: (sessions: DiscoveryUpdatePayload[], ids) => {
			upsertSessions(queryClient, sessions);
			pushSuccess(hosts_rescanStartedBulkToast({ count: ids.length }));
		}
	}));
}

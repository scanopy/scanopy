<script lang="ts">
	import { rowStatusBadges } from '#lib/shared/utils/row-badges.ts';
	import CreateButton from '#lib/shared/components/data/controls/CreateButton.svelte';
	import type {
		Host,
		CreateHostWithServicesRequest,
		UpdateHostWithServicesRequest
	} from '../types/base';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import LoadFailedState from '#lib/shared/components/layout/LoadFailedState.svelte';
	import { loadFailure } from '#lib/shared/utils/load-failure.ts';
	import EmptyState from '#lib/shared/components/layout/EmptyState.svelte';
	import PreDaemonEmptyState from '#lib/shared/components/layout/PreDaemonEmptyState.svelte';
	import { hostDisplayName } from '#lib/features/hosts/host-display-name.ts';
	import OsTag from './OsTag.svelte';
	import HostEditor from './HostEditModal/HostEditor.svelte';
	import HostMergeModal from './HostMergeModal.svelte';
	import UnconfirmedHostModal from './UnconfirmedHostModal.svelte';
	import { unconfirmedEvidence } from '../unconfirmed-evidence';
	import { isUnconfirmed } from '#lib/shared/utils/confirmation.ts';
	import HostExportModal from './HostExportModal.svelte';
	import DataControls from '#lib/shared/components/data/DataControls.svelte';
	import type { TableDefaults } from '#lib/shared/components/data/types.ts';
	import { disabledWhen, hiddenWhen, type RowAction } from '#lib/shared/components/data/types.ts';
	import { hostColumns } from './HostTab.columns';
	import { collectionLookup } from '#lib/shared/entity-fields/index.ts';
	import { Trash2, RefreshCw, Replace, Edit, CircleDashedCheck } from '@lucide/svelte';
	import { useTagGroupsQuery, useTagsQuery } from '#lib/features/tags/queries.ts';
	import { tagsInGroup } from '#lib/features/tags/groups.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import type { TabProps } from '#lib/shared/types.ts';
	import {
		common_confirmDeleteName,
		common_confirmDeleteNameWithGuests,
		common_merge,
		common_create,
		common_delete,
		common_edit,
		common_hosts,
		common_confirmBulkDelete,
		common_confirmBulkDeleteWithGuests,
		common_noEntityYet,
		common_rescan,
		daemons_installPromptHosts,
		hosts_alreadyConfirmed,
		hosts_resolveFirst,
		hosts_resolveFirstBulk,
		hosts_rescanNoAddresses,
		hosts_rescanNoAddressesBulk,
		hosts_resolveUnconfirmed
	} from '#lib/paraglide/messages.js';

	import { refusedUnless, useCan } from '#lib/features/auth/access.ts';

	let { isActive = false }: TabProps = $props();
	const can = useCan();
	import { missingRootIds } from '../virtualization-tree';
	import {
		useHostsQuery,
		useHostsByIds,
		useCreateHostMutation,
		useUpdateHostMutation,
		useDeleteHostMutation,
		useBulkDeleteHostsMutation,
		useMergeHostsMutation,
		useBulkRescanHostsMutation,
		useRescanHostMutation,
		useSettleUnconfirmedHostMutation,
		useBulkSettleUnconfirmedHostsMutation,
		toHostPrimitive,
		type HostQueryOptions
	} from '../queries';
	import { useServicesByIds, useServicesCacheQuery } from '#lib/features/services/queries.ts';
	import { virtualizedSummaryOnHosts } from '#lib/features/services/virtualized-count.ts';
	import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
	import { useIPAddressesQuery } from '#lib/features/ip-addresses/queries.ts';
	import { usePortsQuery } from '#lib/features/ports/queries.ts';
	import { useInterfacesByIds, useInterfacesQuery } from '#lib/features/interfaces/queries.ts';
	import { useDiscoveriesByIds } from '#lib/features/discovery/queries.ts';
	import { discoveryRunIds } from '#lib/features/discovery/columns.ts';
	import { useCredentialsQuery } from '#lib/features/credentials/queries.ts';
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { modalState, resolveModalDeepLink } from '#lib/shared/stores/modal-registry.ts';
	import type { components } from '#lib/api/schema';
	import { useFieldValuesQuery } from '#lib/shared/api/field-values.ts';

	type HostOrderField = components['schemas']['HostOrderField'];

	// Pagination state
	let pageSize = $state(20);
	let currentPage = $state(1);

	// The grouping and sort the table opens with until the user picks their own.
	const tableDefaults: TableDefaults<HostOrderField> = {
		group: 'virtualized_by',
		sort: { field: 'name', direction: 'asc' }
	};

	// The list's view as the endpoint's params: search, tags, staleness, field filters and ordering,
	// all server-side because the client holds one page of hosts, so filtering here would narrow
	// that page while the total count kept describing every match. Null until DataControls has
	// restored the view. The query is not held for it: the table only mounts once a first page
	// has loaded.
	let listQuery = $state<URLSearchParams | null>(null);

	// Queries
	const organizationQuery = useOrganizationQuery();
	let org = $derived(organizationQuery.data);
	let hostLimit = $derived(org?.plan?.included_hosts ?? null);
	let canBuyMoreHosts = $derived(
		org?.plan?.host_cents !== undefined && org?.plan?.host_cents !== null
	);
	let daemonConnected = $derived(org?.daemon_connected ?? false);

	const tagsQuery = useTagsQuery();
	// Paginated hosts with server-side pagination, ordering, and tag filtering.
	//
	// Deliberately NOT gated on `isActive`, unlike the other tabs' list queries.
	// `useHostsQuery` is the last remaining writer of the ip-addresses / ports /
	// services / interfaces caches (it populates them from its nested response),
	// and those caches have no fetcher of their own. Gating this would leave the
	// services tab's binding chips and the host editor's interface lists empty for
	// anyone who never opens the hosts tab. Un-gate it only once those caches have
	// real queries — see planned-work/child-cache-rearchitecture.md.
	const hostsQuery = useHostsQuery((): HostQueryOptions => ({
		limit: pageSize,
		offset: (currentPage - 1) * pageSize,
		list: listQuery ?? undefined
	}));
	const sitesQuery = useSitesQuery();
	useDaemonsQuery();
	const ipAddressesQuery = useIPAddressesQuery();
	const portsQuery = usePortsQuery();
	const interfacesQuery = useInterfacesQuery();
	const credentialsQuery = useCredentialsQuery();
	const subnetsQuery = useSubnetsQuery();
	// Filter options: the values the caller's hosts actually hold, counted by the server. The
	// loaded page would only offer the values on it, and the fixtures and caches would offer values
	// no host holds. None of these takes the tab's active filters, so the options do not shrink as
	// the user filters.
	const hostValuesQuery = useFieldValuesQuery(
		'/api/v1/hosts/field-values',
		['site_id', 'virtualized_by', 'source', 'os_family', 'manufacturer', 'model', 'sys_location'],
		undefined,
		() => isActive
	);
	// Every service belongs to a host, so the services' names are the names some host runs.
	const serviceValuesQuery = useFieldValuesQuery(
		'/api/v1/services/field-values',
		['name'],
		undefined,
		() => isActive
	);

	// Selective service lookup - only fetches services needed for virtualization display
	// Extract service IDs from visible hosts for "Virtualized By" field
	const servicesQuery = useServicesByIds(() => {
		return (hostsQuery.data?.items ?? [])
			.map((h) => h.virtualization_service_id)
			.filter((id): id is string => id != null)
			.filter((id, idx, arr) => arr.indexOf(id) === idx);
	});
	// The interface a virtualizing host presents each network identity from. It belongs to the
	// virtualizing host, which is rarely on this page, so fetched by id.
	const presentingInterfacesQuery = useInterfacesByIds(() => [
		...new Set(
			(hostsQuery.data?.items ?? [])
				.map((h) => h.virtualization_interface_id)
				.filter((id): id is string => id != null)
		)
	]);
	const discoveryRunsQuery = useDiscoveriesByIds(() =>
		discoveryRunIds(hostsQuery.data?.items ?? [])
	);
	// Hosts this page names but lists on another: the heads of its virtualization trees, so the
	// group header can name them, and the hosts above its hosts in the tiered map.
	const namedHostsQuery = useHostsByIds(() => {
		const hosts = hostsQuery.data?.items ?? [];
		const present = new Set(hosts.map((h) => h.id));
		const tierHosts = hosts
			.flatMap((h) => [h.upstream_host_id, h.root_bridge_host_id])
			.filter((id): id is string => !!id && !present.has(id));
		return [...new Set([...missingRootIds(hosts), ...tierHosts])];
	});

	// Mutations
	const createHostMutation = useCreateHostMutation();
	const updateHostMutation = useUpdateHostMutation();
	const deleteHostMutation = useDeleteHostMutation();
	const bulkDeleteHostsMutation = useBulkDeleteHostsMutation();
	const mergeHostsMutation = useMergeHostsMutation();
	const rescanHostMutation = useRescanHostMutation();
	const bulkRescanHostsMutation = useBulkRescanHostsMutation();
	const settleUnconfirmedMutation = useSettleUnconfirmedHostMutation();
	const bulkSettleUnconfirmedMutation = useBulkSettleUnconfirmedHostsMutation();

	// Derived data
	let tagsData = $derived(tagsQuery.data ?? []);
	const tagGroupsQuery = useTagGroupsQuery();
	let networkTierTags = $derived.by(() => {
		const group = (tagGroupsQuery.data ?? []).find((g) => g.group_type === 'NetworkTier');
		return group ? tagsInGroup(tagsData, group.id) : [];
	});
	let hostsData = $derived(hostsQuery.data?.items ?? []);
	let hostsPagination = $derived(hostsQuery.data?.pagination ?? null);
	let servicesData = $derived(servicesQuery.data ?? []);
	let presentingInterfacesData = $derived(presentingInterfacesQuery.data ?? []);
	let discoveryRunsData = $derived(discoveryRunsQuery.data ?? []);
	let namedHosts = $derived(
		new Map([...hostsData, ...(namedHostsQuery.data ?? [])].map((h) => [h.id, h]))
	);
	const servicesCacheQuery = useServicesCacheQuery();
	let allServicesData = $derived(servicesCacheQuery.data ?? []);
	let sitesData = $derived(sitesQuery.data ?? []);
	let ipAddressesData = $derived(ipAddressesQuery.data ?? []);
	let portsData = $derived(portsQuery.data ?? []);
	let interfacesData = $derived(interfacesQuery.data ?? []);
	let credentialsData = $derived(credentialsQuery.data ?? []);
	let subnetsData = $derived(subnetsQuery.data ?? []);
	// Only show full loading on initial load (no data yet)
	let isInitialLoading = $derived(hostsQuery.isPending && !hostsQuery.data);
	let pageLoad = $derived(loadFailure(organizationQuery, hostsQuery));

	// Host limit tracking
	let totalHostCount = $derived(hostsPagination?.total_count ?? hostsData.length);
	let isAtHostLimit = $derived(
		hostLimit !== null && totalHostCount >= hostLimit && !canBuyMoreHosts
	);
	let isNearHostLimit = $derived(
		hostLimit !== null &&
			totalHostCount >= hostLimit - 5 &&
			totalHostCount < hostLimit &&
			!canBuyMoreHosts
	);

	// Page change handler for server-side pagination
	function handlePageChange(page: number, newPageSize: number) {
		currentPage = page;
		pageSize = newPageSize;
	}

	// Export modal state
	let showExportModal = $state(false);
	// The list's own query: the export endpoint takes the same params, so an export mirrors what
	// the user was looking at rather than the whole network.
	let exportParams = $derived(listQuery ?? new URLSearchParams());

	let showHostEditor = $state(false);
	// Track the host being edited by id + a snapshot, and resolve `editingHost` from the
	// live query cache. So when an external change (e.g. a credential assignment removed
	// elsewhere) invalidates and refetches hosts, the open editor reflects it without a
	// page reload. The snapshot is the fallback for hosts not in the current page.
	let editingHostId = $state<string | null>(null);
	let editingHostSnapshot = $state<Host | null>(null);
	let editingHost = $derived(
		editingHostId ? (hostsData.find((h) => h.id === editingHostId) ?? editingHostSnapshot) : null
	);
	function setEditingHost(host: Host | null) {
		editingHostId = host?.id ?? null;
		editingHostSnapshot = host;
	}

	let otherHost = $state<Host | null>(null);
	// The host a merge opened from elsewhere (a scan warning) preselects to merge into.
	let mergeDestination = $state<Host | null>(null);
	let showHostMergeModal = $state(false);

	// The hosts a merge deep link names: `id` merges away into `subEntityId`. Either can sit off
	// this page, so they load by id.
	const mergeLinkQuery = useHostsByIds(() =>
		$modalState.name === 'host-merge'
			? [$modalState.id, $modalState.subEntityId].filter((id): id is string => !!id)
			: []
	);

	// Deep-link: merge duplicate hosts named by a scan warning.
	$effect(() => {
		const known = [...hostsData, ...(mergeLinkQuery.data ?? [])];
		const result = resolveModalDeepLink(
			$modalState,
			'host-merge',
			known,
			showHostMergeModal,
			otherHost?.id
		);
		if (!result) return;
		const destinationId = $modalState.subEntityId;
		const destination = destinationId ? known.find((h) => h.id === destinationId) : undefined;
		// Wait for the destination to load rather than open without it.
		if (destinationId && !destination) return;
		mergeDestination = destination ?? null;
		otherHost = result;
		showHostMergeModal = true;
	});
	// The hosts the Resolve modal settles: one from a row or a link, several from a selection.
	let resolvingHosts = $state<Host[]>([]);
	let resolvingHost = $derived(resolvingHosts.length === 1 ? resolvingHosts[0] : null);
	let showUnconfirmedHost = $state(false);

	// The host a resolve deep link names, by id: clearing the list's narrowing still leaves it on
	// whatever page it sorts to.
	const unconfirmedLinkQuery = useHostsByIds(() =>
		$modalState.name === 'unconfirmed-host' && $modalState.id ? [$modalState.id] : []
	);

	// Deep-link: resolve an unconfirmed host from anywhere that names one, such as a scan warning.
	$effect(() => {
		const result = resolveModalDeepLink(
			$modalState,
			'unconfirmed-host',
			[...hostsData, ...(unconfirmedLinkQuery.data ?? [])],
			showUnconfirmedHost,
			resolvingHost?.id,
			isUnconfirmed
		);
		if (result) {
			resolvingHosts = [result];
			showUnconfirmedHost = true;
		}
	});

	// The editor's host when it is off this page: opened from the topology, a search, or another
	// entity's link. Its children reach the child caches only through this fetch, and the form copies
	// them once on open, so the editor waits for it: opened on the bare host it was passed, a save
	// would send empty address, port and service lists.
	let linkedHostId = $derived(
		$modalState.name === 'host-editor' &&
			$modalState.id &&
			!hostsData.some((h) => h.id === $modalState.id)
			? $modalState.id
			: null
	);
	const linkedHostQuery = useHostsByIds(() => (linkedHostId ? [linkedHostId] : []), {
		children: true
	});

	// Deep-link: open host editor from URL (handles both fresh open and entity switch)
	$effect(() => {
		const linked = linkedHostQuery.data ?? [];
		const waiting = linkedHostId != null && !linked.some((h) => h.id === linkedHostId);
		const state = waiting ? { ...$modalState, entityData: undefined } : $modalState;
		const result = resolveModalDeepLink(
			state,
			'host-editor',
			waiting ? [] : [...hostsData, ...linked],
			showHostEditor,
			editingHost?.id
		);
		if (result !== undefined) {
			setEditingHost(result);
			showHostEditor = true;
		}
	});

	function hostIPAddresses(host: Host) {
		return ipAddressesData.filter((i) => i.host_id === host.id);
	}

	// Related entities the registry's host fields read, from the collections this page already
	// loads. Keyed by id, since a virtualizing service or presenting interface can sit in both the
	// page's cache and the by-id fetch, and a child lookup would otherwise list it twice.
	let lookup = $derived(
		collectionLookup({
			IPAddress: ipAddressesData,
			Port: portsData,
			Interface: [
				...new Map([...interfacesData, ...presentingInterfacesData].map((i) => [i.id, i])).values()
			],
			Service: [...new Map([...allServicesData, ...servicesData].map((s) => [s.id, s])).values()],
			Site: sitesData,
			Host: [...namedHosts.values()],
			Tag: tagsData
		})
	);

	let hostFields = $derived(
		hostColumns({
			lookup: () => lookup,
			hosts: () => hostsData,
			services: () => servicesData,
			allServices: () => allServicesData,
			ipAddresses: () => ipAddressesData,
			ports: () => portsData,
			interfaces: () => interfacesData,
			credentials: () => credentialsData,
			subnets: () => subnetsData,
			sites: () => sitesData,
			tags: () => tagsData,
			networkTierTags: () => networkTierTags,
			discoveryRuns: () => discoveryRunsData,
			virtualizationRoots: () => namedHosts,
			hostIPAddresses,
			siteValues: () => hostValuesQuery.data?.site_id,
			virtualizedByValues: () => hostValuesQuery.data?.virtualized_by,
			sourceValues: () => hostValuesQuery.data?.source,
			osFamilyValues: () => hostValuesQuery.data?.os_family,
			manufacturerValues: () => hostValuesQuery.data?.manufacturer,
			modelValues: () => hostValuesQuery.data?.model,
			sysLocationValues: () => hostValuesQuery.data?.sys_location,
			serviceNameValues: () => serviceValuesQuery.data?.name,
			osCell
		})
	);

	function handleCreateHost() {
		setEditingHost(null);
		showHostEditor = true;
	}

	/** Row actions. */
	function hostActions(host: Host): RowAction[] {
		if (!can('Host', 'Write')) return [];

		const writeRefusal = refusedUnless(can('Host', 'Write', host.site_id));
		// An unconfirmed host is settled first, through Resolve: confirm, merge or dismiss it.
		const unresolved =
			writeRefusal ??
			disabledWhen(isUnconfirmed(host), hosts_resolveFirst(), hosts_resolveFirstBulk());

		return [
			// Only where there is something to resolve, as on the Subnets tab.
			{
				label: hosts_resolveUnconfirmed(),
				icon: CircleDashedCheck,
				onClick: () => handleResolveHost(host),
				onBulk: handleBulkResolve,
				unavailable: hiddenWhen(!isUnconfirmed(host), hosts_alreadyConfirmed()) ?? writeRefusal
			},
			{
				label: common_edit(),
				icon: Edit,
				isOpen: true,
				onClick: () => handleEditHost(host),
				unavailable: unresolved
			},
			// A rescan targets the host's known addresses, so a host with none (a device identified
			// purely by a MAC) has nothing to scan, and the endpoint answers 400.
			{
				label: common_rescan(),
				icon: RefreshCw,
				onClick: () => handleRescanHost(host),
				onBulk: handleBulkRescan,
				unavailable:
					unresolved ??
					disabledWhen(
						hostIPAddresses(host).length === 0,
						hosts_rescanNoAddresses(),
						hosts_rescanNoAddressesBulk()
					)
			},
			{
				label: common_merge(),
				icon: Replace,
				onClick: () => handleStartMerge(host),
				unavailable: unresolved
			},
			{
				label: common_delete(),
				icon: Trash2,
				tone: 'danger',
				isDelete: true,
				onBulk: handleBulkDelete,
				onClick: () => handleDeleteHost(host),
				unavailable: refusedUnless(can('Host', 'Delete', host.site_id)) ?? unresolved
			}
		];
	}

	function handleEditHost(host: Host) {
		setEditingHost(host);
		showHostEditor = true;
	}

	function handleResolveHost(host: Host) {
		resolvingHosts = [host];
		showUnconfirmedHost = true;
	}

	/** Every selected row has Resolve, so every id names an unconfirmed host on this page. */
	function handleBulkResolve(ids: string[]) {
		resolvingHosts = hostsData.filter((h) => ids.includes(h.id));
		showUnconfirmedHost = true;
	}

	function handleCloseUnconfirmedHost() {
		showUnconfirmedHost = false;
		resolvingHosts = [];
	}

	/**
	 * Confirm first, so the labels a person types land on a host they have vouched for. The editor
	 * opens on the host the server returned, which the mutation has also written into the list
	 * cache the editor reads.
	 */
	async function handleConfirmAndLabel(host: Host) {
		try {
			const confirmed = await settleUnconfirmedMutation.mutateAsync({
				hostId: host.id,
				action: 'confirm'
			});
			handleCloseUnconfirmedHost();
			handleEditHost(toHostPrimitive(confirmed));
		} catch {
			// Error handled by mutation
		}
	}

	function handleMergeUnconfirmed(host: Host) {
		handleCloseUnconfirmedHost();
		handleStartMerge(host);
	}

	async function handleSettleUnconfirmed(hosts: Host[], action: 'confirm' | 'dismiss') {
		try {
			if (hosts.length === 1) {
				await settleUnconfirmedMutation.mutateAsync({ hostId: hosts[0].id, action });
			} else {
				await bulkSettleUnconfirmedMutation.mutateAsync({ ids: hosts.map((h) => h.id), action });
			}
			handleCloseUnconfirmedHost();
		} catch {
			// Error handled by mutation
		}
	}

	function handleStartMerge(host: Host) {
		otherHost = host;
		mergeDestination = null;
		showHostMergeModal = true;
	}

	function handleCloseMerge() {
		showHostMergeModal = false;
		mergeDestination = null;
	}

	function handleRescanHost(host: Host) {
		rescanHostMutation.mutate({ id: host.id, name: hostDisplayName(host) });
	}

	async function handleBulkRescan(ids: string[]) {
		await bulkRescanHostsMutation.mutateAsync(ids);
	}

	async function handleDeleteHost(host: Host) {
		// Deleting a hypervisor's or runtime's host deletes what it runs, so the question says how much.
		const guests = await virtualizedSummaryOnHosts([host.id]);
		const name = hostDisplayName(host);
		const question = guests
			? common_confirmDeleteNameWithGuests({ name, guests })
			: common_confirmDeleteName({ name });
		if (confirm(question)) {
			deleteHostMutation.mutate(host.id);
		}
	}

	async function handleHostCreate(data: CreateHostWithServicesRequest) {
		try {
			await createHostMutation.mutateAsync(data);
			showHostEditor = false;
			setEditingHost(null);
		} catch {
			// Error handled by mutation
		}
	}

	async function handleHostUpdate(data: UpdateHostWithServicesRequest) {
		try {
			await updateHostMutation.mutateAsync(data);
			showHostEditor = false;
			setEditingHost(null);
		} catch {
			// Error handled by mutation
		}
	}

	async function handleMergeHosts(destinationHostId: string, otherHostId: string) {
		try {
			await mergeHostsMutation.mutateAsync({
				destinationHostId,
				otherHostId,
				otherHostName: otherHost ? hostDisplayName(otherHost) : undefined
			});
			handleCloseMerge();
			otherHost = null;
		} catch {
			// Error handled by mutation
		}
	}

	async function handleBulkDelete(ids: string[]) {
		const guests = await virtualizedSummaryOnHosts(ids);
		const question = guests
			? common_confirmBulkDeleteWithGuests({ count: ids.length, entity: common_hosts(), guests })
			: common_confirmBulkDelete({ count: ids.length, entity: common_hosts() });
		if (confirm(question)) {
			await bulkDeleteHostsMutation.mutateAsync(ids);
		}
	}

	function getHostTags(host: Host): string[] {
		return host.tags;
	}

	function handleCloseHostEditor() {
		showHostEditor = false;
		setEditingHost(null);
	}
</script>

{#snippet osCell(host: Host)}
	{#if host.os}
		<OsTag os={host.os} source={host.os_source} />
	{:else}
		<span class="text-sm text-tertiary">—</span>
	{/if}
{/snippet}

<!-- The page's own actions, last in the table toolbar beside the filter and columns. -->
{#snippet toolbarActions()}
	{#if daemonConnected}
		<div class="flex items-center gap-3">
			{#if hostLimit !== null && !canBuyMoreHosts}
				<span
					class="text-sm {isAtHostLimit
						? 'text-amber-700 dark:text-amber-400'
						: isNearHostLimit
							? 'text-yellow-700 dark:text-yellow-400'
							: 'text-tertiary'}"
				>
					{totalHostCount} / {hostLimit}
				</span>
			{/if}
			{#if can('Host', 'Write')}
				<CreateButton
					onclick={handleCreateHost}
					upgrade={isAtHostLimit
						? { feature: 'hosts', surface: 'hosts_tab', gate_type: 'limit_hit' }
						: null}
				/>
			{/if}
		</div>
	{/if}
{/snippet}

<div class="space-y-6">
	{#if pageLoad.failed}
		<LoadFailedState onRetry={pageLoad.retry} />
	{:else if !daemonConnected}
		<PreDaemonEmptyState title={daemons_installPromptHosts()} />
	{:else if isInitialLoading}
		<!-- Loading state (only on initial load) -->
		<Loading />
	{:else if hostsData.length === 0 && !hostsPagination}
		<!-- Empty state -->
		<EmptyState
			title={common_noEntityYet({ entity: common_hosts() })}
			subtitle=""
			onClick={can('Host', 'Write') ? handleCreateHost : undefined}
			cta={can('Host', 'Write') ? common_create() : ''}
		/>
	{:else}
		<DataControls
			title={common_hosts()}
			{toolbarActions}
			items={hostsData}
			fields={hostFields}
			storageKey="scanopy-hosts-table-state"
			defaults={tableDefaults}
			entityType="Host"
			canEditTags={can('Tag', 'Write')}
			getItemTags={getHostTags}
			omitTagGroupTypes={['NetworkTier']}
			getItemId={(item) => item.id}
			serverPagination={hostsPagination}
			onPageChange={handlePageChange}
			onQueryChange={(query) => (listQuery = query)}
			onExportClick={() => {
				showExportModal = true;
			}}
			getActions={hostActions}
			getRowBadges={rowStatusBadges(() => sitesData, 'Host')}
			entityLabel={common_hosts()}
		></DataControls>
	{/if}
</div>

<HostEditor
	isOpen={showHostEditor}
	name="host-editor"
	host={editingHost}
	onCreate={handleHostCreate}
	onDelete={handleDeleteHost}
	onUpdate={handleHostUpdate}
	onClose={handleCloseHostEditor}
/>

<HostMergeModal
	isOpen={showHostMergeModal}
	{otherHost}
	destinationHost={mergeDestination}
	onMerge={handleMergeHosts}
	onClose={handleCloseMerge}
/>

<UnconfirmedHostModal
	isOpen={showUnconfirmedHost}
	hosts={resolvingHosts}
	known={resolvingHost ? unconfirmedEvidence(resolvingHost, interfacesQuery.data ?? []) : null}
	onConfirmAndLabel={handleConfirmAndLabel}
	onConfirm={(hosts) => handleSettleUnconfirmed(hosts, 'confirm')}
	onMerge={handleMergeUnconfirmed}
	onDismiss={(hosts) => handleSettleUnconfirmed(hosts, 'dismiss')}
	onClose={handleCloseUnconfirmedHost}
/>

<HostExportModal
	isOpen={showExportModal}
	onClose={() => (showExportModal = false)}
	{exportParams}
/>

<script lang="ts">
	import { ArrowBigUp, CircleCheck, Terminal, Trash2 } from '@lucide/svelte';
	import CreateButton from '#lib/shared/components/data/controls/CreateButton.svelte';
	import DataControls from '#lib/shared/components/data/DataControls.svelte';
	import {
		hiddenWhen,
		type RowAction,
		type TableDefaults
	} from '#lib/shared/components/data/types.ts';
	import { listPageState } from '#lib/shared/components/data/listPage.svelte.ts';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import EmptyState from '#lib/shared/components/layout/EmptyState.svelte';
	import LoadFailedState from '#lib/shared/components/layout/LoadFailedState.svelte';
	import { collectionLookup } from '#lib/shared/entity-fields/index.ts';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import { serverHealths } from '#lib/shared/stores/metadata.ts';
	import type { TabProps } from '#lib/shared/types.ts';
	import { downloadCsv } from '#lib/shared/utils/csvExport.ts';
	import { loadFailure } from '#lib/shared/utils/load-failure.ts';
	import { useFieldValuesQuery } from '#lib/shared/api/field-values.ts';
	import { refusedUnless, useCan } from '#lib/features/auth/access.ts';
	import { useIssueRowBadges } from '#lib/features/issues/issue-chips.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { isPlanLapsed } from '#lib/features/organizations/types.ts';
	import type { components } from '#lib/api/schema';
	import { serverColumns } from './ServersTab.columns.ts';
	import {
		useBulkDeleteServersMutation,
		useDeleteServerMutation,
		useServerUsageQuery,
		useServersListQuery,
		useUpdateServerMutation,
		type ServerSummary
	} from './queries.ts';
	import {
		common_confirmBulkDelete,
		common_confirmDeleteName,
		common_create,
		common_delete,
		common_noEntityYet,
		common_servers,
		common_upgrade,
		settings_billing_license_nonProductionOverLimit,
		settings_billing_license_overLimit,
		settings_servers_alreadyConfirmed,
		settings_servers_hint,
		settings_servers_markRunning,
		settings_servers_noSavedSetup,
		settings_servers_showCommand,
		settings_servers_upToDate
	} from '#lib/paraglide/messages.js';

	type ServerOrderField = components['schemas']['ServerOrderField'];

	let { isActive = false }: TabProps = $props();
	const can = useCan();

	const organizationQuery = useOrganizationQuery();
	let isLapsed = $derived(organizationQuery.data != null && isPlanLapsed(organizationQuery.data));

	const page = listPageState(() => isActive);
	const serversPageQuery = useServersListQuery(() => page.params());
	const usageQuery = useServerUsageQuery(() => isActive);
	// Filter options: the values the organization's servers hold, counted by the server.
	const fieldValuesQuery = useFieldValuesQuery(
		'/api/v1/servers/field-values',
		['key_type', 'non_production', 'server_version'],
		undefined,
		() => isActive
	);

	const updateMutation = useUpdateServerMutation();
	const deleteMutation = useDeleteServerMutation();
	const bulkDeleteMutation = useBulkDeleteServersMutation();

	let servers = $derived(serversPageQuery.data?.items ?? []);
	let pagination = $derived(serversPageQuery.data?.pagination ?? null);
	let usage = $derived(usageQuery.data ?? null);
	let isLoading = $derived(serversPageQuery.isPending && !serversPageQuery.data);
	let pageLoad = $derived(loadFailure(serversPageQuery));
	// The upgrade guide the Outdated status's fix links.
	const upgradeDocsUrl = serverHealths.getMetadata('outdated').issue_fix?.docs_url ?? null;

	function handleCreate() {
		openModal('server-setup', { source: 'servers_tab' });
	}

	function handleDelete(server: ServerSummary) {
		const name = server.name ?? server.instance_id ?? common_servers();
		if (confirm(common_confirmDeleteName({ name }))) deleteMutation.mutate(server.id);
	}

	async function handleBulkDelete(ids: string[]) {
		if (confirm(common_confirmBulkDelete({ count: ids.length, entity: common_servers() }))) {
			await bulkDeleteMutation.mutateAsync(ids);
		}
	}

	/**
	 * Row actions: Mark as running and Upgrade when the status calls for them, then the install
	 * command, which opens the server, and Delete on every row.
	 */
	function serverActions(server: ServerSummary): RowAction[] {
		const { health, ...entity } = server;
		const writeRefusal = refusedUnless(can('Server', 'Write'));
		return [
			{
				label: settings_servers_markRunning(),
				icon: CircleCheck,
				tone: 'info',
				onClick: () => updateMutation.mutate({ ...entity, confirmed_running: true }),
				unavailable:
					hiddenWhen(health !== 'unconfirmed', settings_servers_alreadyConfirmed()) ?? writeRefusal
			},
			{
				label: common_upgrade(),
				icon: ArrowBigUp,
				tone: 'info',
				onClick: () => {
					if (upgradeDocsUrl) window.open(upgradeDocsUrl, '_blank', 'noopener');
				},
				unavailable: hiddenWhen(
					health !== 'outdated' || upgradeDocsUrl == null,
					settings_servers_upToDate()
				)
			},
			// Opens the setup the server was installed with: its command, and for an install in
			// progress, the stages it has reported.
			{
				label: settings_servers_showCommand(),
				icon: Terminal,
				isOpen: true,
				onClick: () => openModal('server-setup', { id: server.id, source: 'servers_tab' }),
				unavailable:
					hiddenWhen(
						server.install_settings == null || isLapsed,
						settings_servers_noSavedSetup()
					) ?? writeRefusal
			},
			{
				label: common_delete(),
				icon: Trash2,
				tone: 'danger',
				isDelete: true,
				onBulk: handleBulkDelete,
				onClick: () => handleDelete(server),
				unavailable: refusedUnless(can('Server', 'Delete'))
			}
		];
	}

	async function handleCsvExport() {
		await downloadCsv('Server', page.listQuery);
	}

	const tableDefaults: TableDefaults<ServerOrderField> = {
		group: 'status',
		sort: { field: 'last_seen_at', direction: 'desc' }
	};

	// The registry's server fields reach no related entity.
	const lookup = collectionLookup({});

	let serverFields = $derived(
		serverColumns({
			lookup: () => lookup,
			keyTypeValues: () => fieldValuesQuery.data?.key_type,
			nonProductionValues: () => fieldValuesQuery.data?.non_production,
			versionValues: () => fieldValuesQuery.data?.server_version
		})
	);

	// A chip for each open Issue that names the row, from the summary the Bell counts.
	const issueBadges = useIssueRowBadges();
</script>

<!-- The page's own actions, last in the table toolbar beside the filter and columns. -->
{#snippet toolbarActions()}
	{#if can('Server', 'Write') && !isLapsed}
		<CreateButton onclick={handleCreate} />
	{/if}
{/snippet}

<div class="space-y-6">
	{#if pageLoad.failed}
		<LoadFailedState onRetry={pageLoad.retry} />
	{:else if isLoading}
		<Loading />
	{:else if page.isEmpty(serversPageQuery)}
		<EmptyState
			title={common_noEntityYet({ entity: common_servers() })}
			subtitle={settings_servers_hint()}
			onClick={can('Server', 'Write') && !isLapsed ? handleCreate : undefined}
			cta={can('Server', 'Write') && !isLapsed ? common_create() : ''}
		/>
	{:else}
		{#if usage && usage.limit != null && usage.active > usage.limit}
			<InlineWarning
				title={settings_billing_license_overLimit({ active: usage.active, limit: usage.limit })}
			/>
		{/if}
		{#if usage && usage.non_production_limit != null && usage.non_production_active > usage.non_production_limit}
			<InlineWarning
				title={settings_billing_license_nonProductionOverLimit({
					active: usage.non_production_active,
					limit: usage.non_production_limit
				})}
			/>
		{/if}
		<DataControls
			title={common_servers()}
			subtitle={settings_servers_hint()}
			{toolbarActions}
			items={servers}
			fields={serverFields}
			storageKey="scanopy-servers-table-state"
			defaults={tableDefaults}
			entityType="Server"
			getItemId={(item) => item.id}
			serverPagination={pagination}
			onPageChange={page.onPageChange}
			onQueryChange={page.onQueryChange}
			serverQuery={{ stale: false }}
			onCsvExport={handleCsvExport}
			getActions={serverActions}
			getRowBadges={issueBadges}
			entityLabel={common_servers()}
		></DataControls>
	{/if}
</div>

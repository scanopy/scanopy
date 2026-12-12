<script lang="ts">
	import { Trash2 } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import InstallStages from '#lib/shared/components/setup/InstallStages.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { modalState, openModal } from '#lib/shared/stores/modal-registry.ts';
	import { serverHealths } from '#lib/shared/stores/metadata.ts';
	import { formatTimestamp } from '#lib/shared/utils/formatting.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { isPlanLapsed } from '#lib/features/organizations/types.ts';
	import {
		nonProductionSlotTaken,
		productionSlotTaken
	} from '#lib/features/settings/ServerSetupModal/server-setup-plans.ts';
	import {
		useDeleteServerMutation,
		useServersQuery,
		useUpdateServerMutation,
		type Server
	} from './queries.ts';
	import {
		common_airGapped,
		common_delete,
		common_ipAddress,
		common_nonProduction,
		common_production,
		settings_billing_license_addServer,
		settings_billing_license_allServerSlotsTaken,
		settings_billing_license_lastCheckIn,
		settings_billing_license_nonProductionOverLimit,
		settings_billing_license_olderServers,
		settings_billing_license_overLimit,
		settings_billing_license_serverDeleteConfirm,
		settings_billing_license_serverDeleteTitle,
		settings_billing_license_setUpServer,
		settings_servers_empty,
		settings_servers_hint,
		settings_servers_markRunning,
		settings_servers_showCommand,
		settings_servers_upgrade,
		settings_serverSetup_featureUpdateCheckLinkText
	} from '#lib/paraglide/messages.js';

	let { enabled }: { enabled: boolean } = $props();

	const organizationQuery = useOrganizationQuery();
	let isLapsed = $derived(organizationQuery.data != null && isPlanLapsed(organizationQuery.data));

	const serversQuery = useServersQuery(() => enabled);
	const updateMutation = useUpdateServerMutation();
	const deleteMutation = useDeleteServerMutation();

	let servers = $derived(serversQuery.data?.servers ?? []);
	let usage = $derived(serversQuery.data?.usage ?? null);
	let allSlotsTaken = $derived(productionSlotTaken(usage) && nonProductionSlotTaken(usage));
	let pendingDelete = $state<string | null>(null);
	// The server an Issue link names, scrolled to once its card renders.
	let focusedId = $derived($modalState.subEntityId);
	$effect(() => {
		if (!focusedId || !servers.some((s) => s.id === focusedId)) return;
		document
			.getElementById(`server-${focusedId}`)
			?.scrollIntoView({ block: 'center', behavior: 'smooth' });
	});
	// The upgrade guide the Outdated status's fix links.
	const upgradeDocsUrl = serverHealths.getMetadata('outdated').issue_fix?.docs_url ?? null;

	function label(server: Server): string | null {
		if (server.name) return server.name;
		if (server.key_type === 'offline') return common_airGapped();
		return null;
	}

	async function markRunning(server: Server) {
		try {
			await updateMutation.mutateAsync({ ...server, confirmed_running: true });
		} catch {
			// The API client toasts the error.
		}
	}

	async function handleDelete() {
		const id = pendingDelete;
		pendingDelete = null;
		if (!id) return;
		try {
			await deleteMutation.mutateAsync(id);
		} catch {
			// The API client toasts the error.
		}
	}
</script>

<div class="flex min-h-0 flex-1 flex-col">
	<div class="flex-1 space-y-4 overflow-auto p-6">
		<div class="flex flex-wrap items-start justify-between gap-4">
			<p class="max-w-prose text-sm text-secondary">{settings_servers_hint()}</p>
			{#if !isLapsed}
				<!-- A disabled button fires no pointer events, so the tooltip sits on a wrapper. -->
				<span
					use:tooltip
					data-tooltip={allSlotsTaken ? settings_billing_license_allServerSlotsTaken() : null}
				>
					<button
						type="button"
						class="btn-primary"
						disabled={allSlotsTaken}
						onclick={() => openModal('server-setup', { source: 'servers_tab' })}
					>
						{servers.length > 0
							? settings_billing_license_addServer()
							: settings_billing_license_setUpServer()}
					</button>
				</span>
			{/if}
		</div>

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

		{#if serversQuery.isSuccess && servers.length === 0}
			<p class="text-sm text-tertiary">{settings_servers_empty()}</p>
		{/if}

		{#each servers as { health, ...server } (server.id)}
			{@const tag = serverHealths.getTag(health)}
			<div
				id="server-{server.id}"
				class="rounded-lg"
				class:ring-2={server.id === focusedId}
				style="--tw-ring-color: var(--color-primary)"
			>
				<InfoCard variant="compact">
					<div class="flex items-start justify-between gap-4">
						<div class="min-w-0 space-y-1">
							<div class="flex min-w-0 flex-wrap items-center gap-2">
								<p class="truncate text-sm font-medium text-primary">
									{#if label(server)}
										{label(server)}
									{:else if server.instance_id}
										<span class="font-mono">{server.instance_id}</span>
									{:else}
										{settings_billing_license_olderServers()}
									{/if}
								</p>
								<Tag {...tag} />
								<!-- Servers too old to declare a type carry no class tag. -->
								{#if server.non_production === true}
									<Tag label={common_nonProduction()} color="Gray" />
								{:else if server.non_production === false}
									<Tag label={common_production()} color="Blue" />
								{/if}
							</div>
							<p class="text-xs text-secondary">{serverHealths.getDescription(health)}</p>
							{#if server.last_seen_at}
								<p class="text-xs text-secondary">
									{#if server.last_seen_ip}
										{common_ipAddress()}: <span class="font-mono">{server.last_seen_ip}</span> ·
									{/if}
									{#if server.server_version}
										v{server.server_version} ·
									{/if}
									{settings_billing_license_lastCheckIn()}: {formatTimestamp(server.last_seen_at)}
								</p>
							{/if}
							{#if health === 'outdated' && upgradeDocsUrl}
								<DocsHint
									text={settings_servers_upgrade()}
									href={upgradeDocsUrl}
									linkText={settings_serverSetup_featureUpdateCheckLinkText()}
								/>
							{/if}
						</div>
						<div class="flex shrink-0 items-center gap-2">
							{#if server.install_settings && !isLapsed}
								<button
									type="button"
									class="btn-secondary"
									onclick={() =>
										openModal('server-setup', { id: server.id, source: 'servers_tab' })}
								>
									{settings_servers_showCommand()}
								</button>
							{/if}
							{#if health === 'unconfirmed'}
								<button
									type="button"
									class="btn-secondary"
									disabled={updateMutation.isPending}
									onclick={() => markRunning(server)}
								>
									{settings_servers_markRunning()}
								</button>
							{/if}
							<button
								type="button"
								class="btn-secondary flex items-center gap-2"
								onclick={() => (pendingDelete = server.id)}
								disabled={deleteMutation.isPending}
							>
								<Trash2 class="h-4 w-4" />
								{common_delete()}
							</button>
						</div>
					</div>
					<!-- An online server that hasn't checked in and has reported a stage shows how far its install got. -->
					{#if server.key_type === 'online' && !server.first_seen_at && server.install_report}
						<div class="mt-3 border-t pt-3" style="border-color: var(--color-border)">
							<InstallStages target="server" report={server.install_report} />
						</div>
					{/if}
				</InfoCard>
			</div>
		{/each}
	</div>
</div>

<ConfirmationDialog
	isOpen={pendingDelete != null}
	title={settings_billing_license_serverDeleteTitle()}
	message={settings_billing_license_serverDeleteConfirm()}
	confirmLabel={common_delete()}
	variant="danger"
	onConfirm={handleDelete}
	onCancel={() => (pendingDelete = null)}
	onClose={() => (pendingDelete = null)}
/>

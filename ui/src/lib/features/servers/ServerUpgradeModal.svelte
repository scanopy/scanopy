<script lang="ts">
	import { ArrowBigUpDash, ExternalLink } from '@lucide/svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import InlineSuccess from '#lib/shared/components/feedback/InlineSuccess.svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import CopiedFolderSteps from '#lib/shared/components/setup/CopiedFolderSteps.svelte';
	import { closeModal, modalState } from '#lib/shared/stores/modal-registry.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import { useCurrentLicenseKeyQuery, type InstallMethod } from '#lib/features/billing/queries.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { LICENSE_KEY_PLACEHOLDER } from '#lib/features/settings/ServerSetupModal/server-setup-form.ts';
	import {
		useConfirmServerUpgradedMutation,
		useServerUpgradeQuery,
		useServersQuery
	} from './queries.ts';
	import {
		common_close,
		common_servers,
		daemons_currentVersion,
		daemons_latestVersion,
		settings_serverSetup_airGappedCopyStep,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_methodLabel,
		settings_servers_upgradeAirGappedLabel,
		settings_servers_upgradeConfirmDesc,
		settings_servers_upgradeConfirmTitle,
		settings_servers_upgradeConfirmed,
		settings_servers_upgradeIntro,
		settings_servers_upgradeOnlineLabel,
		settings_servers_upgradeReleaseNotes,
		settings_servers_upgradeTitle,
		settings_servers_upgradeYes
	} from '#lib/paraglide/messages.js';

	let isOpen = $derived($modalState.name === 'server-upgrade');
	let serverId = $derived(isOpen ? ($modalState.id ?? null) : null);

	const serversQuery = useServersQuery(() => isOpen);
	const upgradeQuery = useServerUpgradeQuery(() => serverId);
	const organizationQuery = useOrganizationQuery();
	// Not while past due: the server refuses an air-gapped org's key until the overdue invoice is
	// paid, and the Billing modal covers every page then, so nothing here could use the key.
	const keyQuery = useCurrentLicenseKeyQuery(
		() =>
			isOpen && organizationQuery.data != null && organizationQuery.data.plan_status !== 'past_due'
	);
	const confirmMutation = useConfirmServerUpgradedMutation();

	let server = $derived(serversQuery.data?.find((s) => s.id === serverId) ?? null);
	let upgrade = $derived(upgradeQuery.data ?? null);
	let settings = $derived(server?.install_settings ?? null);
	let airGapped = $derived(server?.key_type === 'Offline');
	let windows = $derived(settings?.os === 'windows');

	// The method the setup recorded. Without one, the user picks: only the air-gapped download
	// differs by method, since the CLI finds how the server was installed.
	let pickedMethod = $state<InstallMethod | null>(null);
	let method = $derived<InstallMethod | null>(
		settings?.method ?? pickedMethod ?? (upgrade?.commands.compose ? null : 'binary')
	);
	let askMethod = $derived(
		airGapped && settings?.method == null && upgrade?.commands.compose != null
	);
	const methodOptions: { value: InstallMethod; label: string }[] = [
		{ value: 'compose', label: settings_serverSetup_dockerCompose() },
		{ value: 'binary', label: settings_serverSetup_linuxBinary() }
	];

	let command = $derived(method && upgrade ? upgrade.commands[method] : null);
	// The air-gapped download carries the key, filled in here like the setup's commands.
	let download = $derived.by(() => {
		const key = keyQuery.data?.key;
		if (!command?.prepare) return null;
		return key ? command.prepare.replaceAll(LICENSE_KEY_PLACEHOLDER, key) : command.prepare;
	});

	let confirmed = $state(false);

	function handleOpen() {
		pickedMethod = null;
		confirmed = false;
	}

	function handleConfirm() {
		if (!serverId) return;
		confirmMutation.mutate(serverId, { onSuccess: () => (confirmed = true) });
	}

	let colorHelper = entities.getColorHelper('Server');

	let actions = $derived<ModalAction[]>([
		{ role: 'cancel', label: common_close(), onClick: closeModal },
		...(airGapped && command && !confirmed
			? [
					{
						role: 'primary' as const,
						label: settings_servers_upgradeYes(),
						onClick: handleConfirm,
						busy: confirmMutation.isPending
					}
				]
			: [])
	]);
</script>

<GenericModal
	{isOpen}
	title={settings_servers_upgradeTitle()}
	size="xl"
	onClose={closeModal}
	onOpen={handleOpen}
	{actions}
	name="server-upgrade"
	entityId={serverId ?? undefined}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={ArrowBigUpDash} color={colorHelper.color} />
	{/snippet}

	<div class="space-y-6 p-6">
		{#if !upgrade || !server}
			<Loading />
		{:else}
			<p class="text-secondary">
				{settings_servers_upgradeIntro({ name: server.name ?? common_servers() })}
				{#if server.server_version}
					{daemons_currentVersion()} <span class="font-mono">{server.server_version}.</span>
				{/if}
				{daemons_latestVersion()} <span class="font-mono">{upgrade.version}.</span>
				<a
					href={upgrade.release_notes_url}
					target="_blank"
					rel="external noopener noreferrer"
					class="text-link hover:underline"
					>{settings_servers_upgradeReleaseNotes()}<ExternalLink class="ml-0.5 inline h-3 w-3" /></a
				>
			</p>

			{#if askMethod}
				<div class="space-y-2">
					<p class="text-sm font-medium text-secondary">{settings_serverSetup_methodLabel()}</p>
					<SegmentedControl
						options={methodOptions}
						selected={method ?? ''}
						onchange={(value) => (pickedMethod = value as InstallMethod)}
						size="md"
					/>
				</div>
			{/if}

			{#if command && download}
				<CopiedFolderSteps
					{download}
					{windows}
					installRequires={command.install_requires}
					copyStep={settings_serverSetup_airGappedCopyStep()}
					removeDownload={command.remove_download}
					archCheck={command.arch_check}
					installLabel={settings_servers_upgradeAirGappedLabel()}
					target="server"
					report={null}
				/>
			{:else if command}
				<p class="text-sm font-medium text-primary">{settings_servers_upgradeOnlineLabel()}</p>
			{/if}
			{#if command}
				<CodeContainer
					language={windows ? 'powershell' : 'bash'}
					expandable={false}
					maxHeight=""
					showLineNumbers={false}
					code={command.install}
				/>
			{/if}

			<!-- An air-gapped server never contacts Scanopy, so the owner's answer records the release. -->
			{#if airGapped && command}
				{#if confirmed}
					<InlineSuccess
						title=""
						body={settings_servers_upgradeConfirmed({ version: upgrade.version })}
					/>
				{:else}
					<div>
						<h3 class="text-base font-semibold text-primary">
							{settings_servers_upgradeConfirmTitle()}
						</h3>
						<p class="mt-1 text-sm text-secondary">
							{settings_servers_upgradeConfirmDesc({ version: upgrade.version })}
						</p>
					</div>
				{/if}
			{/if}
		{/if}
	</div>
</GenericModal>

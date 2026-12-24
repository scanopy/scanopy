<script lang="ts">
	import { AlertTriangle, CheckCircle2, Loader2 } from '@lucide/svelte';
	import { onMount } from 'svelte';
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import CollapsibleCard from '#lib/shared/components/data/CollapsibleCard.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import ConnectAgentCommand from '#lib/shared/components/setup/ConnectAgentCommand.svelte';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import { CONNECTION_POLL_MS } from '#lib/shared/components/setup/connection-status.ts';
	import {
		connectedKey,
		type AgentSetup,
		type SetupTarget
	} from '#lib/shared/components/setup/setup-method.ts';
	import {
		createEmptyUserApiKeyFormData,
		useCreateUserApiKeyMutation,
		useUserApiKeyQuery,
		useUserApiKeysListQuery,
		type UserOrgPermissions
	} from '#lib/features/user_api_keys/queries.ts';
	import { permissions } from '#lib/shared/stores/metadata.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import {
		common_loading,
		common_tryAgain,
		setupWithAi_agents,
		setupWithAi_commandReachedDesc,
		setupWithAi_commandReachedTitle,
		setupWithAi_commandTroubleTitle,
		setupWithAi_commandWaitingTitle,
		setupWithAi_connectedHint,
		setupWithAi_connectedHintWindows,
		setupWithAi_daemonWaitingDesc,
		setupWithAi_helpNoAgentDesc,
		setupWithAi_helpNoAgentLabel,
		setupWithAi_helpRunDesc,
		setupWithAi_helpRunLabel,
		setupWithAi_helpTitle,
		setupWithAi_installHint,
		setupWithAi_installHintWindows,
		setupWithAi_keyAccess,
		setupWithAi_keyFailed,
		setupWithAi_keyName,
		setupWithAi_keyTerms,
		setupWithAi_manualInstead,
		setupWithAi_newKeyInstead,
		setupWithAi_ownerAccess,
		setupWithAi_serverWaitingDesc,
		setupWithAi_windowsHint
	} from '#lib/paraglide/messages.js';

	/**
	 * The step after "Set up with AI": one command that connects the user's own AI agent and starts it
	 * on this setup, then a wait. The key in it outlives the setup, so the agent can go on to answer
	 * questions about the network. The caller watches for what the agent sets up.
	 */
	interface Props {
		target: SetupTarget;
		/** The step is on screen, so what the agent sets up can arrive. */
		onWaiting?: () => void;
		/** Leaves the agent for the manual steps. */
		onManual: () => void;
		progress: AgentSetup;
	}

	let { target, onWaiting, onManual, progress = $bindable() }: Props = $props();

	/** The key's level: the lowest one that can do this setup. */
	let level = $derived<UserOrgPermissions>(target === 'server' ? 'Owner' : 'Admin');

	const createKey = useCreateUserApiKeyMutation();
	const RECENT_KEYS = new URLSearchParams({ order_by: 'last_used', order_direction: 'desc' });
	const keysQuery = useUserApiKeysListQuery(() => ({
		limit: 100,
		offset: 0,
		list: RECENT_KEYS,
		// Read once when the step opens, by `prepare`.
		enabled: false
	}));

	async function createNewKey() {
		const created = await createKey.mutateAsync({
			...createEmptyUserApiKeyFormData(),
			name: setupWithAi_keyName(),
			key_type: 'mcp',
			permissions: level,
			site_ids: null,
			set_up: target
		});
		if (!created.mcpInstall) throw new Error('The new MCP key came without its command');
		return { type: 'new' as const, id: created.apiKey.id, commands: created.mcpInstall };
	}

	/** The key an agent of this user is connected with, if any. */
	async function findConnectedKey() {
		const recent = await keysQuery.refetch({ throwOnError: true });
		const connected = connectedKey(recent.data?.items ?? [], level, Date.now());
		if (connected?.last_used == null) return null;
		return { type: 'saved' as const, id: connected.id, usedBefore: connected.last_used };
	}

	/**
	 * Finds or creates the key for the command. `setup` is this opening of the modal: an answer that
	 * arrives after the modal closed doesn't reach the next one.
	 */
	async function prepare(setup: AgentSetup, useConnected: boolean) {
		if (setup.state.type === 'preparing') return;
		setup.state = { type: 'preparing' };
		try {
			const key = (useConnected ? await findConnectedKey() : null) ?? (await createNewKey());
			setup.state = { type: 'ready', key, command: 'waiting' };
		} catch {
			setup.state = { type: 'failed', useConnected };
		}
	}

	onMount(() => {
		onWaiting?.();
		const { state } = progress;
		if (state.type === 'idle') void prepare(progress, true);
		else if (state.type === 'failed') void prepare(progress, state.useConnected);
	});

	let ready = $derived(progress.state.type === 'ready' ? progress.state : null);

	const keyQuery = useUserApiKeyQuery(() => ({
		id: ready?.command === 'connected' ? undefined : ready?.key.id,
		refetchInterval: CONNECTION_POLL_MS
	}));
	$effect(() => {
		const key = keyQuery.data;
		if (ready == null || key?.id !== ready.key.id || key.last_used == null) return;
		if (ready.key.type === 'new' || key.last_used !== ready.key.usedBefore)
			ready.command = 'connected';
	});

	// On Windows the CLI is in Program Files, not on PATH.
	let commands = $derived(
		ready?.key.type === 'new'
			? ready.key.commands
			: {
					unix: `scanopy mcp install --set-up ${target}`,
					windows: `& "$env:ProgramFiles\\Scanopy\\scanopy.exe" mcp install --set-up ${target}`
				}
	);
	let isNewKey = $derived(ready?.key.type === 'new');
</script>

{#snippet manualLink()}
	<button type="button" class="text-sm text-link hover:underline" onclick={onManual}>
		{setupWithAi_manualInstead()}
	</button>
{/snippet}

<!-- The command contacts Scanopy before it looks for agents, so it needs help with agents only after that. -->
{#snippet helpRun()}
	<div class="text-left">
		<ChecklistItem label={setupWithAi_helpRunLabel()}>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{setupWithAi_helpRunDesc()}</p>
			{/snippet}
		</ChecklistItem>
	</div>
{/snippet}

{#snippet helpNoAgent()}
	<div class="text-left">
		<ChecklistItem label={setupWithAi_helpNoAgentLabel()}>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{setupWithAi_helpNoAgentDesc()}</p>
			{/snippet}
		</ChecklistItem>
	</div>
{/snippet}

<div class="space-y-6">
	{#if progress.state.type === 'failed'}
		{@const { useConnected } = progress.state}
		<InlineDanger title={setupWithAi_keyFailed()}>
			<button
				type="button"
				class="btn-secondary text-sm"
				onclick={() => prepare(progress, useConnected)}>{common_tryAgain()}</button
			>
		</InlineDanger>
	{:else if ready == null}
		<div class="flex items-center gap-3 py-8" role="status">
			<Loader2 class="h-6 w-6 shrink-0 animate-spin text-secondary" />
			<span class="text-sm text-secondary">{common_loading()}</span>
		</div>
	{:else}
		<section class="space-y-4">
			<ConnectAgentCommand
				{commands}
				hints={isNewKey
					? {
							unix: `${setupWithAi_installHint()} ${setupWithAi_agents()}`,
							windows: `${setupWithAi_windowsHint()} ${setupWithAi_installHintWindows()} ${setupWithAi_agents()}`
						}
					: { unix: setupWithAi_connectedHint(), windows: setupWithAi_connectedHintWindows() }}
				onCopy={() =>
					trackEvent('setup_with_ai_copied', { target, key: isNewKey ? 'new' : 'saved' })}
			/>
			{#if isNewKey}
				<p class="text-sm text-secondary">
					{target === 'server'
						? setupWithAi_ownerAccess()
						: setupWithAi_keyAccess({ level: permissions.getName(level) })}
					{setupWithAi_keyTerms()}
				</p>
			{:else}
				<button
					type="button"
					class="text-sm text-link hover:underline"
					onclick={() => prepare(progress, false)}
				>
					{setupWithAi_newKeyInstead()}
				</button>
			{/if}
		</section>
		<ConnectionWait
			status={ready.command}
			onTimeout={() => {
				if (ready) ready.command = 'trouble';
				trackEvent('setup_with_ai_timeout', { target });
			}}
		>
			{#snippet waiting()}
				<div class="flex items-center gap-3" role="status">
					<Loader2 class="h-6 w-6 shrink-0 animate-spin text-secondary" />
					<h3 class="text-base font-semibold text-primary">{setupWithAi_commandWaitingTitle()}</h3>
				</div>
				{@render manualLink()}
			{/snippet}
			{#snippet connected()}
				<CheckCircle2 class="h-10 w-10 text-green-400" />
				<div role="status">
					<h3 class="text-base font-semibold text-primary">{setupWithAi_commandReachedTitle()}</h3>
					<p class="mt-1 text-sm text-secondary">{setupWithAi_commandReachedDesc()}</p>
					<p class="mt-1 text-sm text-secondary">
						{target === 'server'
							? setupWithAi_serverWaitingDesc()
							: setupWithAi_daemonWaitingDesc()}
					</p>
				</div>
				<div class="w-full">
					<CollapsibleCard title={setupWithAi_helpTitle()} expanded={false}>
						{@render helpNoAgent()}
					</CollapsibleCard>
				</div>
				{@render manualLink()}
			{/snippet}
			{#snippet trouble()}
				<div class="flex items-center gap-3">
					<AlertTriangle class="h-6 w-6 shrink-0 text-yellow-400" />
					<h3 class="text-base font-semibold text-primary">{setupWithAi_commandTroubleTitle()}</h3>
				</div>
				{@render helpRun()}
				{@render manualLink()}
			{/snippet}
		</ConnectionWait>
	{/if}
</div>

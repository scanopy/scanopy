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

	async function createNewKey(setup: AgentSetup) {
		const created = await createKey.mutateAsync({
			...createEmptyUserApiKeyFormData(),
			name: setupWithAi_keyName(),
			key_type: 'mcp',
			permissions: level,
			site_ids: null,
			set_up: target
		});
		setup.key = { id: created.apiKey.id, commands: created.mcpInstall, usedBefore: null };
	}

	/** Whether the last try could settle for a key already in use, so "Try again" repeats that try. */
	let triedConnected = true;

	/**
	 * Finds or creates the key for the command. `setup` is this opening of the modal: an answer that
	 * arrives after the modal closed doesn't reach the next one.
	 */
	async function prepare(setup: AgentSetup, useConnected: boolean) {
		if (setup.preparing) return;
		triedConnected = useConnected;
		setup.preparing = true;
		setup.failed = false;
		setup.key = null;
		try {
			const recent = useConnected ? await keysQuery.refetch({ throwOnError: true }) : null;
			const connected = connectedKey(recent?.data?.items ?? [], level, Date.now());
			if (connected) {
				setup.key = { id: connected.id, commands: null, usedBefore: connected.last_used ?? null };
			} else {
				await createNewKey(setup);
			}
			setup.command = 'waiting';
		} catch {
			setup.failed = true;
		} finally {
			setup.preparing = false;
		}
	}

	onMount(() => {
		onWaiting?.();
		if (progress.key == null) void prepare(progress, true);
	});

	const keyQuery = useUserApiKeyQuery(() => ({
		id: progress.command === 'connected' ? undefined : progress.key?.id,
		refetchInterval: CONNECTION_POLL_MS
	}));
	$effect(() => {
		const key = keyQuery.data;
		if (progress.key == null || key?.id !== progress.key.id) return;
		if (key.last_used != null && key.last_used !== progress.key.usedBefore)
			progress.command = 'connected';
	});

	// On Windows the CLI is in Program Files, not on PATH.
	let commands = $derived(
		progress.key?.commands ?? {
			unix: `scanopy mcp install --set-up ${target}`,
			windows: `& "$env:ProgramFiles\\Scanopy\\scanopy.exe" mcp install --set-up ${target}`
		}
	);
	let isNewKey = $derived(progress.key?.commands != null);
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
	{#if progress.failed}
		<InlineDanger title={setupWithAi_keyFailed()}>
			<button
				type="button"
				class="btn-secondary text-sm"
				onclick={() => prepare(progress, triedConnected)}>{common_tryAgain()}</button
			>
		</InlineDanger>
	{:else if progress.key == null}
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
			status={progress.command}
			onTimeout={() => {
				progress.command = 'trouble';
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

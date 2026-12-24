<script lang="ts">
	import { AlertTriangle, CheckCircle2, Loader2 } from '@lucide/svelte';
	import { onMount } from 'svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import AgentTroubleshooting from '#lib/shared/components/setup/AgentTroubleshooting.svelte';
	import ConnectAgentCommand from '#lib/shared/components/setup/ConnectAgentCommand.svelte';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import { CONNECTION_POLL_MS } from '#lib/shared/components/setup/connection-status.ts';
	import {
		agentCommandCopied,
		agentCommands,
		connectedKey,
		selectAgentOs,
		usedSince,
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
		common_troubleshoot,
		common_tryAgain,
		installWait_terminalHint,
		setupWithAi_commandReachedDesc,
		setupWithAi_commandReachedTitle,
		setupWithAi_commandTroubleTitle,
		setupWithAi_commandWaitingTitle,
		setupWithAi_connectedHint,
		setupWithAi_connectedHintWindows,
		setupWithAi_installHint,
		setupWithAi_installHintWindows,
		setupWithAi_keyAccess,
		setupWithAi_keyFailed,
		setupWithAi_keyName,
		setupWithAi_keyTerms,
		setupWithAi_newKeyInstead,
		setupWithAi_ownerAccess,
		setupWithAi_windowsHint
	} from '#lib/paraglide/messages.js';

	/**
	 * The step after "Set up with AI": one command that connects the user's own AI agent and starts it
	 * on this setup, then the wait for the command, one view at a time as in a manual install. The key in it outlives the setup, so the agent can go on to answer
	 * questions about the network. The caller shows `agentActions` below it, and watches for what the
	 * agent sets up.
	 */
	interface Props {
		target: SetupTarget;
		/** Leaves the agent for the manual steps. */
		onManual: () => void;
		progress: AgentSetup;
	}

	let { target, onManual, progress = $bindable() }: Props = $props();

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
			setup.state = { type: 'ready', key, command: 'idle', copied: false };
		} catch {
			setup.state = { type: 'failed', useConnected };
		}
	}

	onMount(() => {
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
		if (ready == null || key?.id !== ready.key.id) return;
		// A saved key is also used by an agent at work, so its use counts once the user ran the command.
		if (ready.key.type === 'saved' && ready.command === 'idle') return;
		if (usedSince(ready.key, key.last_used)) ready.command = 'connected';
	});

	function showHelp(reason?: 'troubleshoot') {
		if (ready?.command !== 'waiting') return;
		ready.command = 'trouble';
		trackEvent(
			reason === 'troubleshoot' ? 'setup_with_ai_troubleshoot_opened' : 'setup_with_ai_timeout',
			{ target }
		);
	}

	let isNewKey = $derived(ready?.key.type === 'new');
</script>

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
	<Loading />
{:else if ready.command === 'idle'}
	<div class="space-y-4">
		<ConnectAgentCommand
			commands={agentCommands(ready.key, target)}
			hints={isNewKey
				? {
						unix: setupWithAi_installHint(),
						windows: `${setupWithAi_windowsHint()} ${setupWithAi_installHintWindows()}`
					}
				: { unix: setupWithAi_connectedHint(), windows: setupWithAi_connectedHintWindows() }}
			bind:os={() => progress.os, (os) => selectAgentOs(progress, os)}
			onCopy={() => agentCommandCopied(progress, target)}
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
	</div>
{:else}
	<ConnectionWait status={ready.command} onTimeout={() => showHelp()}>
		{#snippet waiting()}
			<Loader2 class="h-10 w-10 animate-spin text-secondary" />
			<div role="status">
				<h3 class="text-base font-semibold text-primary">{setupWithAi_commandWaitingTitle()}</h3>
				<p class="mt-1 text-sm text-secondary">{installWait_terminalHint()}</p>
			</div>
			<button type="button" class="btn-secondary text-sm" onclick={() => showHelp('troubleshoot')}>
				{common_troubleshoot()}
			</button>
		{/snippet}
		{#snippet connected()}
			<CheckCircle2 class="h-10 w-10 text-green-400" />
			<div role="status">
				<h3 class="text-base font-semibold text-primary">{setupWithAi_commandReachedTitle()}</h3>
				<p class="mt-1 text-sm text-secondary">{setupWithAi_commandReachedDesc()}</p>
			</div>
		{/snippet}
		{#snippet trouble()}
			<div class="flex items-center gap-3">
				<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
				<h3 class="text-base font-semibold text-primary">{setupWithAi_commandTroubleTitle()}</h3>
			</div>
			<AgentTroubleshooting step="agent" {target} {onManual} />
		{/snippet}
	</ConnectionWait>
{/if}

<script lang="ts">
	import { Loader2 } from '@lucide/svelte';
	import { onMount } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import type { components } from '#lib/api/schema';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import type { AgentSetup } from '#lib/shared/components/setup/setup-method.ts';
	import DateInput from '#lib/shared/components/forms/input/DateInput.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import { detectOS, type DaemonOS } from '#lib/features/daemons/utils.ts';
	import {
		createEmptyUserApiKeyFormData,
		useCreateUserApiKeyMutation,
		useUserApiKeysListQuery,
		type UserOrgPermissions
	} from '#lib/features/user_api_keys/queries.ts';
	import { permissions } from '#lib/shared/stores/metadata.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { formatLongDate, getLocalDateTimeMin } from '#lib/shared/utils/formatting.ts';
	import {
		common_expirationDateOptional,
		common_expirationNeverHelp,
		common_generating,
		setupWithAi_connectedHint,
		setupWithAi_connectedTitle,
		setupWithAi_createKey,
		setupWithAi_daemonWaitingDesc,
		setupWithAi_daemonWaitingTitle,
		setupWithAi_installHint,
		setupWithAi_installHintWindows,
		setupWithAi_installTitle,
		setupWithAi_keyName,
		setupWithAi_keyTerms,
		setupWithAi_keyTermsExpires,
		setupWithAi_ownerAccess,
		setupWithAi_serverWaitingDesc,
		setupWithAi_serverWaitingTitle,
		setupWithAi_windowsHint
	} from '#lib/paraglide/messages.js';

	/**
	 * The step after "Set up with AI": one command that connects the user's own AI agent and starts it
	 * on this setup, then a wait. The key in it outlives the setup, so the agent can go on to answer
	 * questions about the network. The caller watches for what the agent sets up.
	 */
	interface Props {
		target: components['schemas']['InstallTarget'];
		/** The user has a command to run, so what the agent sets up can now arrive. */
		onWaiting?: () => void;
		progress: AgentSetup;
	}

	let { target, onWaiting, progress = $bindable() }: Props = $props();

	/** The key's level: the lowest one that can do this setup. */
	let level = $derived<UserOrgPermissions>(target === 'server' ? 'Owner' : 'Admin');

	const createKey = useCreateUserApiKeyMutation();

	// The computer the agent runs on, which can differ from the one being set up.
	let os = $state<DaemonOS>(detectOS());
	let language = $derived<'powershell' | 'bash'>(os === 'windows' ? 'powershell' : 'bash');
	let commands = $derived(progress.created?.commands ?? null);
	let expiresAt = $derived(progress.created?.expiresAt ?? null);

	// A key an agent has used, at a level that can do this setup: its computer needs no second one.
	const RECENT_KEYS = new URLSearchParams({ order_by: 'last_used', order_direction: 'desc' });
	const keysQuery = useUserApiKeysListQuery(() => ({
		limit: 100,
		offset: 0,
		list: RECENT_KEYS,
		// Creating a key refreshes its list, and this step has no more use for it.
		enabled: commands == null && !createKey.isPending
	}));
	let isConnected = $derived(
		(keysQuery.data?.items ?? []).some(
			(key) =>
				key.key_type === 'mcp' &&
				key.is_enabled &&
				key.last_used != null &&
				key.permissions != null &&
				permissions.getMetadata(key.permissions).grantable_api_key_permissions.includes(level) &&
				(key.expires_at == null || Date.parse(key.expires_at) > Date.now())
		)
	);
	// On Windows the CLI is in Program Files, not on PATH.
	let connectedCommand = $derived(
		`${os === 'windows' ? '& "$env:ProgramFiles\\Scanopy\\scanopy.exe"' : 'scanopy'} mcp install --set-up ${target}`
	);

	const form = createForm(() => ({
		defaultValues: { expires_at: null as string | null },
		onSubmit: async ({ value }) => {
			try {
				const created = await createKey.mutateAsync({
					...createEmptyUserApiKeyFormData(),
					name: setupWithAi_keyName(),
					key_type: 'mcp',
					permissions: level,
					site_ids: null,
					expires_at: value.expires_at,
					set_up: target
				});
				if (created.mcpInstall)
					progress.created = { commands: created.mcpInstall, expiresAt: value.expires_at };
				startWaiting();
			} catch {
				// The API client reports the failure.
			}
		}
	}));

	function startWaiting() {
		if (progress.waiting) return;
		onWaiting?.();
		progress.waiting = true;
	}

	// Back on this step after leaving it: the command is still out, so the wait goes on.
	onMount(() => {
		if (progress.waiting) onWaiting?.();
	});

	function trackCopy(key: 'new' | 'saved') {
		trackEvent('setup_with_ai_copied', { target, key });
	}
</script>

<div class="space-y-6">
	<section class="space-y-4">
		<div>
			<h3 class="text-base font-semibold text-primary">{setupWithAi_installTitle()}</h3>
			<p class="mt-1 text-sm text-secondary">
				{#if os === 'windows'}
					{setupWithAi_installHintWindows()}
					{setupWithAi_windowsHint()}
				{:else}
					{setupWithAi_installHint()}
				{/if}
			</p>
		</div>
		<OsSelector
			osOptions={['macos', 'linux', 'windows']}
			selectedOS={os}
			onOsSelect={(value) => (os = value)}
			showMethods={false}
		/>
		{#if commands}
			<CodeContainer
				{language}
				expandable={false}
				maxHeight=""
				showLineNumbers={false}
				code={os === 'windows' ? commands.windows : commands.unix}
				onCopy={() => trackCopy('new')}
			/>
			<p class="text-sm text-secondary">
				{expiresAt
					? setupWithAi_keyTermsExpires({
							level: permissions.getName(level),
							date: formatLongDate(expiresAt)
						})
					: setupWithAi_keyTerms({ level: permissions.getName(level) })}
			</p>
		{:else}
			{#if target === 'server'}
				<p class="text-sm text-secondary">{setupWithAi_ownerAccess()}</p>
			{/if}
			<div class="max-w-sm">
				<form.Field name="expires_at">
					{#snippet children(field)}
						<DateInput
							label={common_expirationDateOptional()}
							id="setup-with-ai-expires-at"
							{field}
							helpText={common_expirationNeverHelp()}
							min={getLocalDateTimeMin()}
						/>
					{/snippet}
				</form.Field>
			</div>
			<button
				type="button"
				class="btn-primary"
				onclick={() => form.handleSubmit()}
				disabled={createKey.isPending}
			>
				{createKey.isPending ? common_generating() : setupWithAi_createKey()}
			</button>
		{/if}
	</section>
	{#if isConnected && !commands}
		<section class="space-y-3">
			<div>
				<h3 class="text-base font-semibold text-primary">{setupWithAi_connectedTitle()}</h3>
				<p class="mt-1 text-sm text-secondary">{setupWithAi_connectedHint()}</p>
			</div>
			<CodeContainer
				{language}
				expandable={false}
				maxHeight=""
				showLineNumbers={false}
				code={connectedCommand}
				onCopy={() => {
					trackCopy('saved');
					startWaiting();
				}}
			/>
		</section>
	{/if}
	{#if progress.waiting}
		<div class="flex items-center gap-3" role="status">
			<Loader2 class="h-6 w-6 shrink-0 animate-spin text-secondary" />
			<div>
				<h3 class="text-base font-semibold text-primary">
					{target === 'server'
						? setupWithAi_serverWaitingTitle()
						: setupWithAi_daemonWaitingTitle()}
				</h3>
				<p class="text-sm text-secondary">
					{target === 'server' ? setupWithAi_serverWaitingDesc() : setupWithAi_daemonWaitingDesc()}
				</p>
			</div>
		</div>
	{/if}
</div>

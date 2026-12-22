<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Bot, Loader2 } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import { detectOS, type DaemonOS } from '#lib/features/daemons/utils.ts';
	import { useEmailVerificationPending } from '#lib/features/auth/queries.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import type { PlanPickerHosting } from '#lib/features/billing/types.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import {
		createEmptyUserApiKeyFormData,
		mcpShipped,
		useCreateUserApiKeyMutation,
		type UserApiKey,
		type UserOrgPermissions
	} from '#lib/features/user_api_keys/queries.ts';
	import { billingPlans, permissions } from '#lib/shared/stores/metadata.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import {
		common_generating,
		setupWithAi_createKey,
		setupWithAi_description,
		setupWithAi_installHint,
		setupWithAi_installTitle,
		setupWithAi_keyTerms,
		setupWithAi_promptHint,
		setupWithAi_promptTitle,
		setupWithAi_title,
		setupWithAi_verifyEmail
	} from '#lib/paraglide/messages.js';

	/**
	 * Setup by the user's own AI agent, offered at the start of the daemon and server setups. Closed,
	 * it is the offer. Open, it creates a short-lived MCP key inside the command that connects the
	 * agent, then gives the prompt to paste, then waits. The caller watches for what the agent sets up
	 * and closes this when it connects.
	 */
	interface Props {
		open: boolean;
		target: components['schemas']['InstallTarget'];
		/** What the user tells the agent. */
		prompt: string;
		/** The key's level: the lowest one that can do this setup. */
		level: UserOrgPermissions;
		/** The sites the key reaches. `null` is all of them. */
		siteIds: string[] | null;
		/** The plans an organization without the MCP server is shown. */
		hosting?: PlanPickerHosting;
		waitingTitle: string;
		waitingDescription: string;
		onKeyCreated: (key: UserApiKey) => void;
		/** Choices the prompt needs, such as the site. They are fixed once the key exists. */
		choices?: Snippet<[{ locked: boolean }]>;
	}

	let {
		open = $bindable(),
		target,
		prompt,
		level,
		siteIds,
		hosting,
		waitingTitle,
		waitingDescription,
		onKeyCreated,
		choices
	}: Props = $props();

	const KEY_DAYS = 7;

	const organizationQuery = useOrganizationQuery();
	const verification = useEmailVerificationPending();
	const createKey = useCreateUserApiKeyMutation();

	let askedUnverified = $state(false);
	// The computer the agent runs on, which can differ from the one being set up.
	let os = $state<DaemonOS>(detectOS());
	let commands = $state<components['schemas']['McpInstallCommands'] | null>(null);
	let expiresAt = $state('');

	function start() {
		const plan = organizationQuery.data?.plan?.type ?? null;
		if (billingPlans.getMetadata(plan).features?.mcp_server !== true) {
			triggerUpgrade({
				feature: 'mcp_server',
				source: 'setup_with_ai',
				surface: target === 'server' ? 'server_setup' : 'daemon_setup',
				hosting
			});
			return;
		}
		if (verification.pending) {
			askedUnverified = true;
			return;
		}
		trackEvent('setup_with_ai_opened', { target });
		expiresAt = new Date(Date.now() + KEY_DAYS * 24 * 60 * 60 * 1000).toISOString();
		commands = null;
		open = true;
	}

	async function create() {
		try {
			const created = await createKey.mutateAsync({
				...createEmptyUserApiKeyFormData(),
				name: setupWithAi_title(),
				key_type: 'mcp',
				permissions: level,
				site_ids: siteIds,
				expires_at: expiresAt
			});
			commands = created.mcpInstall;
			onKeyCreated(created.apiKey);
		} catch {
			// The API client reports the failure.
		}
	}

	function trackCopy(step: 'install' | 'prompt') {
		trackEvent('setup_with_ai_copied', { target, step });
	}
</script>

{#if mcpShipped()}
	{#if !open}
		<button type="button" class="card flex w-full items-center gap-3 p-4 text-left" onclick={start}>
			<Bot class="h-5 w-5 shrink-0 text-secondary" />
			<span>
				<span class="block text-sm font-medium text-primary">{setupWithAi_title()}</span>
				<span class="block text-sm text-secondary">{setupWithAi_description()}</span>
			</span>
		</button>
		{#if askedUnverified}
			<EmailVerificationNotice body={setupWithAi_verifyEmail()} />
		{/if}
	{:else}
		<div class="space-y-6">
			{@render choices?.({ locked: commands != null })}
			<section class="space-y-3">
				<div>
					<h3 class="text-base font-semibold text-primary">{setupWithAi_installTitle()}</h3>
					<p class="mt-1 text-sm text-secondary">{setupWithAi_installHint()}</p>
				</div>
				<OsSelector
					osOptions={['macos', 'linux', 'windows']}
					selectedOS={os}
					onOsSelect={(value) => (os = value)}
					showMethods={false}
				/>
				{#if commands}
					<CodeContainer
						language={os === 'windows' ? 'powershell' : 'bash'}
						expandable={false}
						maxHeight=""
						showLineNumbers={false}
						code={os === 'windows' ? commands.windows : commands.unix}
						onCopy={() => trackCopy('install')}
					/>
				{:else}
					<button
						type="button"
						class="btn-primary"
						onclick={create}
						disabled={createKey.isPending || siteIds?.length === 0}
					>
						{createKey.isPending ? common_generating() : setupWithAi_createKey()}
					</button>
				{/if}
				<p class="text-sm text-secondary">
					{setupWithAi_keyTerms({
						level: permissions.getName(level),
						date: formatLongDate(expiresAt)
					})}
				</p>
			</section>
			{#if commands}
				<section class="space-y-3">
					<div>
						<h3 class="text-base font-semibold text-primary">{setupWithAi_promptTitle()}</h3>
						<p class="mt-1 text-sm text-secondary">{setupWithAi_promptHint()}</p>
					</div>
					<CodeContainer
						language="text"
						expandable={false}
						maxHeight=""
						showLineNumbers={false}
						code={prompt}
						onCopy={() => trackCopy('prompt')}
					/>
				</section>
				<div class="flex items-center gap-3" role="status">
					<Loader2 class="h-6 w-6 shrink-0 animate-spin text-secondary" />
					<div>
						<h3 class="text-base font-semibold text-primary">{waitingTitle}</h3>
						<p class="text-sm text-secondary">{waitingDescription}</p>
					</div>
				</div>
			{/if}
		</div>
	{/if}
{/if}

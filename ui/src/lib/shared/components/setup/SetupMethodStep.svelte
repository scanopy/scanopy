<script lang="ts">
	import { Bot, ListChecks } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';
	import { useEmailVerificationPending } from '#lib/features/auth/queries.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import type { SetupMethod } from '#lib/shared/components/setup/setup-method.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import {
		setupWithAi_description,
		setupWithAi_manualDaemonDescription,
		setupWithAi_manualServerDescription,
		setupWithAi_manualTitle,
		setupWithAi_methodQuestion,
		setupWithAi_title,
		setupWithAi_verifyEmail
	} from '#lib/paraglide/messages.js';

	/**
	 * The first step of the daemon and server setups. The caller shows the steps of the method picked,
	 * and none until one is.
	 */
	let {
		method = $bindable(),
		target
	}: {
		method: SetupMethod | null;
		target: components['schemas']['InstallTarget'];
	} = $props();

	const organizationQuery = useOrganizationQuery();
	const verification = useEmailVerificationPending();
	let askedUnverified = $state(false);

	let options = $derived<
		{ id: SetupMethod; icon: IconComponent; title: string; description: string }[]
	>([
		{
			id: 'ai',
			icon: Bot,
			title: setupWithAi_title(),
			description: setupWithAi_description()
		},
		{
			id: 'manual',
			icon: ListChecks,
			title: setupWithAi_manualTitle(),
			description:
				target === 'server'
					? setupWithAi_manualServerDescription()
					: setupWithAi_manualDaemonDescription()
		}
	]);

	/** Whether the user can create the key an agent needs. When not, says what they need first. */
	function canUseAi(): boolean {
		const plan = organizationQuery.data?.plan?.type ?? null;
		if (billingPlans.getMetadata(plan).features?.mcp_server !== true) {
			triggerUpgrade({
				feature: 'mcp_server',
				source: 'setup_with_ai',
				surface: target === 'server' ? 'server_setup' : 'daemon_setup'
			});
			return false;
		}
		askedUnverified = verification.pending;
		return !askedUnverified;
	}

	function pick(event: Event & { currentTarget: HTMLInputElement }, id: SetupMethod) {
		if (id === 'ai' && !canUseAi()) {
			// The browser has already moved the selection.
			event.currentTarget.checked = false;
			method = null;
			return;
		}
		askedUnverified = false;
		method = id;
	}
</script>

<fieldset class="space-y-4">
	<legend class="text-base font-semibold text-primary">{setupWithAi_methodQuestion()}</legend>
	<div class="grid gap-4 md:grid-cols-2">
		{#each options as option (option.id)}
			{@const selected = method === option.id}
			<div class="card-static card p-0 {selected ? 'card-selected' : ''}">
				<label
					class="flex h-full cursor-pointer items-start gap-3 p-4"
					for="setup-method-{target}-{option.id}"
				>
					<input
						type="radio"
						id="setup-method-{target}-{option.id}"
						name="setup-method-{target}"
						class="checkbox-card mt-1 h-4 w-4 shrink-0"
						checked={selected}
						onchange={(event) => pick(event, option.id)}
					/>
					<div
						class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {selected
							? 'bg-blue-500/20 text-blue-400'
							: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
					>
						<option.icon class="h-5 w-5" />
					</div>
					<div class="min-w-0 flex-1">
						<span class="text-sm font-medium text-primary">{option.title}</span>
						<p class="mt-1 text-sm text-secondary">{option.description}</p>
					</div>
				</label>
			</div>
		{/each}
	</div>
	{#if askedUnverified}
		<EmailVerificationNotice body={setupWithAi_verifyEmail()} />
	{/if}
</fieldset>

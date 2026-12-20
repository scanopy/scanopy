<script lang="ts">
	import type { AirGappedBlocker } from './license-key-type.svelte.ts';
	import {
		billing_addPaymentMethod,
		settings_billing_changePlan,
		settings_billing_license_airGappedNeedsCard,
		settings_billing_license_airGappedOpenInvoice,
		settings_billing_license_airGappedPastDue,
		settings_billing_license_airGappedAcceptQuote,
		settings_billing_license_offlineKeyUpsell,
		settings_billing_payInvoice
	} from '#lib/paraglide/messages.js';

	/**
	 * Why an air-gapped key can't be chosen, with the action that unlocks it. Shown in a popover on
	 * the Air-gapped option, in Settings > License and in the server setup.
	 */
	let {
		blocker,
		openInvoiceUrl,
		onChangePlan,
		onAddPaymentMethod
	}: {
		blocker: AirGappedBlocker;
		openInvoiceUrl: string | null;
		onChangePlan: () => void;
		onAddPaymentMethod: () => void;
	} = $props();
</script>

<div class="space-y-2 px-3 py-2 text-xs text-secondary">
	{#if blocker === 'plan'}
		<p>{settings_billing_license_offlineKeyUpsell()}</p>
		<button type="button" class="text-link hover:underline" onclick={onChangePlan}>
			{settings_billing_changePlan()}
		</button>
	{:else if blocker === 'payment'}
		<p>{settings_billing_license_airGappedNeedsCard()}</p>
		<!-- A Plus trial with no card: add one, or move to another plan, such as back to Standard. -->
		<div class="flex flex-wrap gap-x-4 gap-y-1">
			<button type="button" class="text-link hover:underline" onclick={onAddPaymentMethod}>
				{billing_addPaymentMethod()}
			</button>
			<button type="button" class="text-link hover:underline" onclick={onChangePlan}>
				{settings_billing_changePlan()}
			</button>
		</div>
	{:else if blocker === 'quote'}
		<p>{settings_billing_license_airGappedAcceptQuote()}</p>
	{:else if blocker === 'pastDue'}
		<p>{settings_billing_license_airGappedPastDue()}</p>
	{:else if blocker === 'openInvoice'}
		<p>{settings_billing_license_airGappedOpenInvoice()}</p>
		{#if openInvoiceUrl}
			<!-- eslint-disable svelte/no-navigation-without-resolve -->
			<a
				href={openInvoiceUrl}
				target="_blank"
				rel="external noopener noreferrer"
				class="text-link hover:underline"
			>
				{settings_billing_payInvoice()}
			</a>
			<!-- eslint-enable svelte/no-navigation-without-resolve -->
		{/if}
	{/if}
</div>

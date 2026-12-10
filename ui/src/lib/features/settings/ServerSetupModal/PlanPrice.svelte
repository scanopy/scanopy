<script lang="ts">
	import { ChevronDown, ChevronRight } from '@lucide/svelte';
	import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
	import { periodPriceLabel } from '#lib/features/billing/renewal.ts';
	import type { BillingPlan } from '#lib/features/billing/types.ts';
	import type { Organization } from '#lib/features/organizations/types.ts';
	import { billingPlans, features } from '#lib/shared/stores/metadata.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import {
		settings_serverSetup_compareAllPlans,
		settings_serverSetup_planAddsOver,
		settings_serverSetup_planTrialStarts,
		settings_serverSetup_planTrialUntil,
		settings_serverSetup_planUpgradeAdds
	} from '#lib/paraglide/messages.js';
	import { planDelta, planTrial, selfHostedPlans } from './server-setup-plans.ts';

	/**
	 * The plan a server type runs on, inside its card: name, price and trial, and on expanding,
	 * what it adds over the plan below and what the plan above would add.
	 */
	let {
		planType,
		rate,
		org,
		trialPending,
		onComparePlans
	}: {
		planType: string;
		rate: BillingPlan['rate'];
		org: Organization | null | undefined;
		trialPending: boolean;
		onComparePlans: () => void;
	} = $props();

	let expanded = $state(false);
	let options = $derived(selfHostedPlans(purchasablePlans, rate));
	let plan = $derived(options.find((option) => option.type === planType) ?? null);
	let delta = $derived(plan ? planDelta(plan, options) : null);
	let trial = $derived(plan ? planTrial(plan, org, trialPending) : null);
	// What this plan adds over the one below, then what the one above would add.
	let groups = $derived.by(() => {
		if (!delta) return [];
		const { below, above } = delta;
		return [
			...(below
				? [
						{
							heading: settings_serverSetup_planAddsOver({
								plan: billingPlans.getName(below.plan.type)
							}),
							adds: below.adds
						}
					]
				: []),
			...(above
				? [
						{
							heading: settings_serverSetup_planUpgradeAdds({
								plan: billingPlans.getName(above.plan.type),
								price: periodPriceLabel(above.plan.base_cents, above.plan.rate)
							}),
							adds: above.adds
						}
					]
				: [])
		];
	});
</script>

{#if plan && delta}
	<div class="border-t pt-2" style="border-color: var(--color-border)">
		<!-- A button inside the card's label, so expanding doesn't pick the card. -->
		<button
			type="button"
			class="flex items-center gap-2 text-left text-sm"
			aria-expanded={expanded}
			onclick={() => (expanded = !expanded)}
		>
			{#if expanded}
				<ChevronDown class="h-4 w-4 shrink-0 text-secondary" />
			{:else}
				<ChevronRight class="h-4 w-4 shrink-0 text-secondary" />
			{/if}
			<span class="font-medium text-primary">{billingPlans.getName(plan.type)}</span>
			<span class="text-secondary">{periodPriceLabel(plan.base_cents, plan.rate)}</span>
		</button>
		{#if trial}
			<p class="ml-6 text-xs text-tertiary">
				{trial.type === 'starts'
					? settings_serverSetup_planTrialStarts({ days: trial.days })
					: settings_serverSetup_planTrialUntil({ date: formatLongDate(trial.date) })}
			</p>
		{/if}
		{#if expanded}
			<div
				class="mt-2 ml-2 space-y-2 border-l-2 pl-4 text-sm text-secondary"
				style="border-color: var(--color-border)"
			>
				{#each groups as group (group.heading)}
					<div>
						<p class="text-primary">{group.heading}</p>
						<ul class="mt-1 list-disc space-y-0.5 pl-4">
							{#each group.adds as id (id)}
								<li>{features.getName(id)}</li>
							{/each}
						</ul>
					</div>
				{/each}
				<button type="button" class="text-link hover:underline" onclick={onComparePlans}>
					{settings_serverSetup_compareAllPlans()}
				</button>
			</div>
		{/if}
	</div>
{/if}

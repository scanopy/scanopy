<script lang="ts">
	import { ChevronDown, ChevronUp } from '@lucide/svelte';
	import type { RenewalSummary } from '#lib/features/billing/renewal.ts';
	import PlanFeatureList from '#lib/features/billing/PlanFeatureList.svelte';
	import { planFeatureKeys, planPickerHelpers } from '#lib/features/billing/plan-features.ts';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import {
		billing_hideFeatures,
		billing_nextRenewalOn,
		billing_renewalAutoMonthly,
		billing_renewalAutoYearly,
		billing_renewalCancel,
		billing_renewalFirstCharge,
		billing_renewalPriceMonthly,
		billing_renewalPriceYearly,
		billing_renewalSummaryTitle,
		billing_showFeatures
	} from '#lib/paraglide/messages.js';

	let {
		summary,
		listsFeatures = true
	}: {
		summary: RenewalSummary;
		/** Offers the plan's feature list. Off where the plan cards already list them. */
		listsFeatures?: boolean;
	} = $props();

	const { billingPlanHelpers, featureHelpers, productAreaHelpers, integrationHelpers } =
		planPickerHelpers;
	const configQuery = useConfigQuery();

	let planType = $derived(summary.plan.type);
	let PlanIcon = $derived(billingPlanHelpers.getIconComponent(planType));
	let price = $derived(
		(summary.periodCents / 100).toLocaleString('en-US', { style: 'currency', currency: 'USD' })
	);
	let yearly = $derived(summary.rate === 'Year');
	let date = $derived(formatLongDate(summary.nextChargeAt));

	let features = $derived(
		planFeatureKeys(
			billingPlanHelpers,
			featureHelpers,
			productAreaHelpers.getIds(),
			planType,
			configQuery.data?.snapshot_retention_days_override
		)
	);
	let integrations = $derived(billingPlanHelpers.getMetadata(planType)?.integrations ?? []);
	let showFeatures = $state(false);
</script>

<!-- What the customer agrees to renew, shown before they pay. -->
<section class="flex h-full flex-col gap-4" aria-label={billing_renewalSummaryTitle()}>
	<div class="space-y-1">
		<div class="flex items-center gap-2">
			<PlanIcon class="{billingPlanHelpers.getColorHelper(planType).icon} h-5 w-5" />
			<p class="text-lg font-semibold text-primary">{billingPlanHelpers.getName(planType)}</p>
		</div>
		<p class="text-sm text-primary">
			{yearly ? billing_renewalPriceYearly({ price }) : billing_renewalPriceMonthly({ price })}
		</p>
		<p class="text-sm text-secondary">
			{summary.trialEnds ? billing_renewalFirstCharge({ date }) : billing_nextRenewalOn({ date })}
		</p>
	</div>

	{#if listsFeatures && (features.length > 0 || integrations.length > 0)}
		<div>
			<button
				type="button"
				class="flex items-center gap-1 text-xs font-medium text-tertiary"
				aria-expanded={showFeatures}
				onclick={() => (showFeatures = !showFeatures)}
			>
				{showFeatures ? billing_hideFeatures() : billing_showFeatures()}
				{#if showFeatures}
					<ChevronUp class="h-3 w-3" />
				{:else}
					<ChevronDown class="h-3 w-3" />
				{/if}
			</button>
			{#if showFeatures}
				<!-- px-5: the list's striped rows bleed 1.25rem past each side. -->
				<div class="mt-2 px-5">
					<PlanFeatureList
						{planType}
						{features}
						{integrations}
						{billingPlanHelpers}
						{featureHelpers}
						{productAreaHelpers}
						{integrationHelpers}
					/>
				</div>
			{/if}
		</div>
	{/if}

	<p class="mt-auto text-xs text-tertiary">
		{yearly ? billing_renewalAutoYearly() : billing_renewalAutoMonthly()}
		{billing_renewalCancel()}
	</p>
</section>

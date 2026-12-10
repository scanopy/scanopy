<script lang="ts">
	import type { RenewalSummary } from '#lib/features/billing/renewal.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import {
		billing_nextRenewalOn,
		billing_renewalAutoMonthly,
		billing_renewalAutoYearly,
		billing_renewalCancel,
		billing_renewalFirstCharge,
		billing_renewalPriceMonthly,
		billing_renewalPriceYearly,
		billing_renewalSummaryTitle
	} from '#lib/paraglide/messages.js';

	let { summary }: { summary: RenewalSummary } = $props();

	let price = $derived(
		(summary.periodCents / 100).toLocaleString('en-US', { style: 'currency', currency: 'USD' })
	);
	let yearly = $derived(summary.rate === 'Year');
	let date = $derived(formatLongDate(summary.nextChargeAt));
</script>

<!-- What the customer agrees to renew, shown before they pay. -->
<section class="card space-y-3 p-4" aria-label={billing_renewalSummaryTitle()}>
	<h3 class="text-sm font-semibold text-secondary">{billing_renewalSummaryTitle()}</h3>
	<div>
		<p class="text-lg font-semibold text-primary">{billingPlans.getName(summary.plan.type)}</p>
		<p class="text-sm text-primary">
			{yearly ? billing_renewalPriceYearly({ price }) : billing_renewalPriceMonthly({ price })}
		</p>
	</div>
	<ul class="space-y-1 text-sm text-secondary">
		<li>{yearly ? billing_renewalAutoYearly() : billing_renewalAutoMonthly()}</li>
		<li>
			{summary.trialEnds ? billing_renewalFirstCharge({ date }) : billing_nextRenewalOn({ date })}
		</li>
		<li>{billing_renewalCancel()}</li>
	</ul>
</section>

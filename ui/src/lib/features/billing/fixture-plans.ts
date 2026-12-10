import billingPlansJson from '#lib/data/billing-plans.json';
import type { BillingPlan } from '#lib/features/billing/types.ts';

/**
 * The plans an org can move to in-app, as checkout takes them: the website's plans, without
 * Community (on GitHub), Enterprise (sold through the website) or a yearly Free, one per plan and
 * rate.
 */
export const purchasablePlans: BillingPlan[] = (() => {
	const seen = new Set<string>();
	return billingPlansJson
		.filter((p) => p.metadata.purchase_flow !== 'none' || p.metadata.is_free)
		.filter((p) => !(p.metadata.is_free && p.metadata.rate === 'Year'))
		.filter((p) => !p.metadata.is_enterprise)
		.map(
			(p) =>
				({
					type: p.id,
					base_cents: p.metadata.base_cents,
					rate: p.metadata.rate,
					trial_days: p.metadata.trial_days,
					seat_cents: p.metadata.seat_cents,
					site_cents: p.metadata.site_cents,
					included_seats: p.metadata.included_seats,
					included_sites: p.metadata.included_sites,
					// Checkout validates the full plan config; self-hosted plans carry an org cap.
					included_orgs: p.metadata.included_orgs ?? null,
					host_cents: p.metadata.host_cents ?? null,
					included_hosts: p.metadata.included_hosts ?? null
				}) as BillingPlan
		)
		.filter((p) => {
			const key = `${p.type}-${p.rate}`;
			if (seen.has(key)) return false;
			seen.add(key);
			return true;
		});
})();

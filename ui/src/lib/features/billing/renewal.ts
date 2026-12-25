import * as m from '#lib/paraglide/messages.js';
import type { components } from '#lib/api/schema';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import { isPlanLapsed } from '#lib/features/organizations/types.ts';
import { formatDate, formatLongDate } from '#lib/shared/utils/formatting.ts';
import { billingPlans } from '#lib/shared/stores/metadata.ts';
import { isInTrial, trialChargeDate } from '#lib/shared/utils/trial.ts';

type OrgBase = components['schemas']['OrganizationBase'];
type Organization = components['schemas']['OrganizationResponse'];

/**
 * "Next renewal on ..." for an active subscription on the org's current plan.
 * Renders in BillingTab under the plan name when no plan-state line is shown.
 *
 * Returns null for every other status. Trialing, pending cancellation, paused
 * and lapsed each get their own status line in BillingTab, and Free /
 * past_due have either no renewal concept or a stale stored value.
 *
 * Forward-looking first-invoice copy on plans the user is *picking* lives
 * on `BillingPlanForm` (it computes `now + trial_days` predictively) — this
 * helper is for the user's *current* plan only.
 */
export function renewalLabel(org: OrgBase | undefined | null): string | null {
	if (!org?.next_renewal_at || org.plan_status !== 'active') return null;
	return m.billing_nextRenewalOn({ date: formatDate(org.next_renewal_at) });
}

/** A price in whole dollars, for comparing plans side by side. */
export function wholeDollarPrice(cents: number): string {
	return (cents / 100).toLocaleString('en-US', {
		style: 'currency',
		currency: 'USD',
		minimumFractionDigits: 0,
		maximumFractionDigits: 0
	});
}

/** "$4,000.00 per year": the price of one billing period at `rate`. */
export function periodPriceLabel(cents: number, rate: BillingPlan['rate']): string {
	const price = (cents / 100).toLocaleString('en-US', { style: 'currency', currency: 'USD' });
	return rate === 'Year'
		? m.billing_renewalPriceYearly({ price })
		: m.billing_renewalPriceMonthly({ price });
}

/** What a purchase renews into: shown before the customer pays. */
export interface RenewalSummary {
	plan: BillingPlan;
	/** The price for one billing period, in cents. */
	periodCents: number;
	rate: BillingPlan['rate'];
	/** When the card is next charged: the trial's end, or the next renewal. */
	nextChargeAt: Date;
	/** The next charge ends a trial rather than renewing a paid period. */
	trialEnds: boolean;
}

/**
 * The renewal terms of buying `plan` at `now`. A trial defers the first charge to its end,
 * unless the purchase `chargesNow` (an air-gapped key ends the trial when it is issued). A plan
 * change at the org's current rate keeps its billing period, so the next renewal stays where it
 * was. Anything else starts a new period today.
 */
export function renewalSummary(
	plan: BillingPlan,
	org: Organization | null | undefined,
	chargesNow: boolean = false,
	now: number = Date.now()
): RenewalSummary {
	const base = { plan, periodCents: plan.base_cents, rate: plan.rate };
	const trialEnd = chargesNow ? null : trialChargeDate(org, plan, now);
	if (trialEnd != null) return { ...base, nextChargeAt: trialEnd, trialEnds: true };

	const keepsPeriod =
		org?.next_renewal_at != null && org.plan_status === 'active' && org.plan.rate === plan.rate;
	if (keepsPeriod && org.next_renewal_at != null) {
		return { ...base, nextChargeAt: new Date(org.next_renewal_at), trialEnds: false };
	}

	const next = new Date(now);
	// UTC, like Stripe's billing anchor, so a daylight-saving change doesn't shift the hour.
	if (plan.rate === 'Year') next.setUTCFullYear(next.getUTCFullYear() + 1);
	else next.setUTCMonth(next.getUTCMonth() + 1);
	return { ...base, nextChargeAt: next, trialEnds: false };
}

/** Whether `type` is a self-hosted plan, which runs on a license key. */
function isLicensed(type: BillingPlan['type']): boolean {
	return billingPlans.getMetadata(type)?.license_plan != null;
}

/**
 * Whether an air-gapped key current until `keyUntil` keeps the org from picking `plan`: the key
 * holds a self-hosted org on its plan.
 */
export function isLockedByAirGappedKey(
	plan: BillingPlan,
	currentPlanType: string | null,
	keyUntil: string | null | undefined
): boolean {
	return keyUntil != null && plan.type !== currentPlanType && isLicensed(plan.type);
}

/**
 * What the org gives up by moving to `plan`: its inventory in Scanopy Cloud when it leaves a cloud
 * plan, or the time left on an air-gapped key when it leaves a self-hosted one, which the move
 * doesn't credit. Null when it gives up neither.
 */
export function planMoveWarning(
	org: Organization | null | undefined,
	plan: BillingPlan | null
): string | null {
	if (!org || !plan) return null;
	if (isLicensed(plan.type))
		return isLicensed(org.plan.type) ? null : m.billing_moveClosesCloudInventory();
	const until = org.air_gapped_key_current_until;
	return until ? m.billing_airGappedMoveToCloud({ date: formatLongDate(until) }) : null;
}

/**
 * The plan the payment dialog summarizes, or null when saving the card commits no charge.
 * A card bought with a plan (`pendingPlan`), a card that ends a running trial, and a card for an
 * air-gapped key (charged when the key is issued) each commit one. Replacing the card on a
 * subscription that is already paid for does not.
 */
export function paymentSummaryPlan(
	org: Organization | null | undefined,
	pendingPlan: BillingPlan | null,
	forAirGapped: boolean,
	now: number = Date.now()
): BillingPlan | null {
	if (pendingPlan != null) return pendingPlan;
	if (org == null || org.plan.base_cents === 0) return null;
	if (forAirGapped || isInTrial(org, now)) return org.plan;
	return null;
}

/**
 * The plan a link opens the picker's confirm step at, of those `offered`. Null when the picker's own
 * card couldn't be picked, and for Free: it is applied with no confirm step, and a link must not
 * change the plan by itself.
 */
export function linkedPlan(
	offered: BillingPlan[],
	type: string,
	org: Organization,
	currentPlanType: string | null
): BillingPlan | null {
	const plans = offered.filter((plan) => plan.type === type && plan.base_cents > 0);
	const plan = plans.find((plan) => plan.rate === org.plan.rate) ?? plans[0];
	if (!plan || (plan.type === currentPlanType && !isPlanLapsed(org))) return null;
	return isLockedByAirGappedKey(plan, currentPlanType, org.air_gapped_key_current_until)
		? null
		: plan;
}

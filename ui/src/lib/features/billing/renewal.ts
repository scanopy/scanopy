import * as m from '#lib/paraglide/messages.js';
import type { components } from '#lib/api/schema';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import { hasLiveSubscription, isPlanLapsed } from '#lib/features/organizations/types.ts';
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

/**
 * How a purchase is paid: by the method the org has on file or is adding (a card, or our invoices
 * for an org that already pays by them), by an invoice it asks for in the payment dialog, or later,
 * when the air-gapped key the card is for is issued.
 */
export type PurchasePayment = 'method_on_file' | 'new_invoice' | 'air_gapped_key';

/** What the caller has established about a purchase. Neither fact has a safe default. */
export interface PurchaseTerms {
	payment: PurchasePayment;
	/** The invoice for the org's current term is unpaid. Null when that can't be told. */
	termUnpaid: boolean | null;
}

/** Whether a plan change at the same rate keeps the running billing period. */
const KEEPS_BILLING_PERIOD: Record<components['schemas']['PlanStatus'], boolean> = {
	active: true,
	pending_cancellation: true,
	paused: true,
	past_due: false,
	trialing: false,
	cancelled: false
};

/**
 * What a purchase bills today. A change to a paid subscription credits the unused time on
 * `creditedPlan`. At the same rate it bills the rest of the running period, at another rate a new
 * period.
 */
export type TodaysCharge =
	| { type: 'charge' | 'invoice' | 'invoice_on_send' }
	| {
			type: 'rest_of_period' | 'new_period' | 'invoice_change';
			creditedPlan: BillingPlan['type'];
	  };

/** The line that tells the customer what is billed today. */
export function todaysChargeLabel(today: TodaysCharge): string {
	switch (today.type) {
		case 'charge':
			return m.billing_renewalChargedToday();
		case 'invoice':
			return m.billing_renewalInvoicedToday();
		case 'invoice_on_send':
			return m.billing_renewalInvoiceOnSend();
		case 'rest_of_period':
			return m.billing_renewalChargedRestOfPeriod({
				plan: billingPlans.getName(today.creditedPlan)
			});
		case 'new_period':
			return m.billing_renewalChargedNewPeriod({ plan: billingPlans.getName(today.creditedPlan) });
		case 'invoice_change':
			return m.billing_renewalInvoicedChange({ plan: billingPlans.getName(today.creditedPlan) });
	}
}

/** What a purchase renews into: shown before the customer pays. */
export interface RenewalSummary {
	plan: BillingPlan;
	/** The price for one billing period, in cents. */
	periodCents: number;
	rate: BillingPlan['rate'];
	/** When the next payment is billed: the trial's end, or the next renewal. */
	nextChargeAt: Date;
	/** The next charge ends a trial rather than renewing a paid period. */
	trialEnds: boolean;
	/**
	 * Null when a trial defers the charge, when the card is for an air-gapped key and is charged as
	 * the key is issued, when an invoice only changes how a paid subscription's next period is paid,
	 * and when it can't be told whether the current term is paid.
	 */
	today: TodaysCharge | null;
}

/**
 * The end of the billing period that starts at `from`, or of a later one: `periods` counts them. A
 * shorter month ends the period on its last day, as in Stripe. UTC, like Stripe's billing anchor, so
 * a daylight-saving change doesn't shift the hour.
 */
function periodEnd(from: number, rate: BillingPlan['rate'], periods: number = 1): Date {
	const end = new Date(from);
	const day = end.getUTCDate();
	if (rate === 'Year') end.setUTCFullYear(end.getUTCFullYear() + periods);
	else end.setUTCMonth(end.getUTCMonth() + periods);
	// A day the month doesn't have rolls into the next month. Day 0 goes back to the last one.
	if (end.getUTCDate() !== day) end.setUTCDate(0);
	return end;
}

/**
 * The end of the billing period running at `now`. `next_renewal_at` moves only once a renewal is
 * paid. Stripe's periods go on without that, as in a pause, which leaves its renewals unpaid. Counted
 * from the stored date: a renewal on the last day of a short month can fall up to 3 days later.
 */
function runningPeriodEnd(nextRenewalAt: string, rate: BillingPlan['rate'], now: number): Date {
	const stored = new Date(nextRenewalAt);
	let end = stored;
	for (let periods = 1; end.getTime() <= now; periods++) {
		end = periodEnd(stored.getTime(), rate, periods);
	}
	return end;
}

const DAY_MS = 24 * 60 * 60 * 1000;
/** Days a customer has to pay an invoice: the server's `INVOICE_DAYS_UNTIL_DUE`. */
const INVOICE_DUE_DAYS = 30;

/**
 * Whether `openInvoice` bills the org's whole current term, which a plan change then voids without a
 * credit. The invoice for a term is sent as the term starts. That is one period before
 * `next_renewal_at`, or at that date for a renewal, because the date moves only once a renewal is
 * paid. An invoice sent at another time is for the difference after a plan change, or for a
 * subscription that ended. The server treats those two differently and the response doesn't tell
 * them apart, so the answer is null. Either one reads as the term's own when it was sent within a
 * day of the term's start.
 */
export function isTermUnpaid(
	org: Organization,
	openInvoice: components['schemas']['InvoiceSummary'] | null | undefined
): boolean | null {
	if (openInvoice == null) return false;
	if (openInvoice.due_date == null || org.next_renewal_at == null) return null;
	const sent = new Date(openInvoice.due_date).getTime() - INVOICE_DUE_DAYS * DAY_MS;
	const renewal = new Date(org.next_renewal_at).getTime();
	const opensTerm = Math.abs(periodEnd(sent, org.plan.rate).getTime() - renewal) <= DAY_MS;
	// Only from the date on: one sent just before it is for a plan change late in the term.
	const renewsTerm = sent >= renewal && sent - renewal <= DAY_MS;
	return opensTerm || renewsTerm ? true : null;
}

/**
 * The renewal terms of buying `plan` at `now`. A trial defers the first charge to its end, unless
 * an invoice ends the trial. A plan change at the org's current rate keeps its billing period, so
 * the next renewal stays where it was. Anything else starts a new period today. So does a move to
 * a cloud plan under a current air-gapped key, which keeps the license term, and a change while the
 * invoice for the current term is unpaid (`termUnpaid`), which the server voids. When that can't be
 * told, the summary names no charge and no credit.
 */
export function renewalSummary(
	plan: BillingPlan,
	org: Organization,
	{ payment, termUnpaid }: PurchaseTerms,
	now: number = Date.now()
): RenewalSummary {
	const base = { plan, periodCents: plan.base_cents, rate: plan.rate };
	const trialEnd = payment === 'method_on_file' ? trialChargeDate(org, plan, now) : null;
	if (trialEnd != null) return { ...base, nextChargeAt: trialEnd, trialEnds: true, today: null };

	// The paid subscription the purchase changes. An invoice ends a trial, so none is left to change.
	const changed = hasLiveSubscription(org) && !isInTrial(org, now) ? org : null;
	// Once the org is on a cloud plan, the key it left with no longer holds a term of this subscription.
	const keyKeepsTerm =
		changed?.air_gapped_key_current_until != null &&
		isLicensed(changed.plan.type) &&
		!isLicensed(plan.type);
	// No time is left to credit: the current term was never paid, or the key keeps it.
	const creditsNothing = changed?.plan_status === 'past_due' || termUnpaid === true || keyKeepsTerm;
	const keptRenewal =
		changed?.plan_status != null &&
		KEEPS_BILLING_PERIOD[changed.plan_status] &&
		changed.next_renewal_at != null &&
		changed.plan.rate === plan.rate &&
		!creditsNothing
			? runningPeriodEnd(changed.next_renewal_at, plan.rate, now)
			: null;

	function billedToday(): TodaysCharge | null {
		if (payment === 'air_gapped_key') return null;
		// On a paid subscription an invoice only changes how the next period is paid.
		if (payment === 'new_invoice') return changed ? null : { type: 'invoice_on_send' };
		if (!changed) return { type: 'charge' };
		if (creditsNothing) return { type: changed.bills_by_invoice ? 'invoice' : 'charge' };
		if (termUnpaid == null) return null;
		const creditedPlan = changed.plan.type;
		if (changed.bills_by_invoice) return { type: 'invoice_change', creditedPlan };
		return { type: keptRenewal ? 'rest_of_period' : 'new_period', creditedPlan };
	}

	return {
		...base,
		nextChargeAt: keptRenewal ?? periodEnd(now, plan.rate),
		trialEnds: false,
		today: billedToday()
	};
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

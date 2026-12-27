import { describe, expect, it } from 'vitest';
import type { Organization } from '#lib/features/organizations/types.ts';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import {
	isTermUnpaid,
	linkedPlan,
	paymentSummaryPlan,
	planMoveWarning,
	renewalSummary
} from '#lib/features/billing/renewal.ts';
import * as m from '#lib/paraglide/messages.js';
import { formatLongDate } from '#lib/shared/utils/formatting.ts';

const now = Date.UTC(2026, 9, 25);
const day = 24 * 60 * 60 * 1000;

function plan(rate: BillingPlan['rate'], fields: Partial<BillingPlan> = {}): BillingPlan {
	return { type: 'Pro', rate, base_cents: 2000, trial_days: 0, ...fields } as BillingPlan;
}

function org(fields: Partial<Organization>): Organization {
	return {
		plan: plan('Month'),
		plan_status: null,
		trial_end_date: null,
		trial_available: true,
		next_renewal_at: null,
		...fields
	} as Organization;
}

describe('renewalSummary', () => {
	it('defers the first charge to the end of a trial', () => {
		const summary = renewalSummary(
			plan('Month', { trial_days: 14 }),
			org({}),
			{ payment: 'method_on_file', termUnpaid: false },
			now
		);
		expect(summary.trialEnds).toBe(true);
		expect(summary.today).toBeNull();
		expect(summary.nextChargeAt).toEqual(new Date(now + 14 * day));
	});

	it.each(['trialing', 'pending_cancellation'] as const)(
		'bills an invoice from today in a trial, and a card at its end (%s)',
		(plan_status) => {
			const trialEnd = '2026-11-01T00:00:00Z';
			const trialing = org({
				plan: plan('Year'),
				plan_status,
				trial_available: false,
				trial_end_date: trialEnd,
				next_renewal_at: trialEnd
			});
			const invoice = renewalSummary(
				plan('Year'),
				trialing,
				{ payment: 'new_invoice', termUnpaid: false },
				now
			);
			expect(invoice.trialEnds).toBe(false);
			expect(invoice.today).toEqual({ type: 'invoice_on_send' });
			expect(invoice.nextChargeAt).toEqual(new Date(Date.UTC(2027, 9, 25)));

			const card = renewalSummary(
				plan('Year'),
				trialing,
				{ payment: 'method_on_file', termUnpaid: false },
				now
			);
			expect(card.trialEnds).toBe(true);
			expect(card.today).toBeNull();
			expect(card.nextChargeAt).toEqual(new Date(trialEnd));
		}
	);

	it.each(['active', 'pending_cancellation', 'paused'] as const)(
		'keeps the billing period on a change at the same rate (%s)',
		(plan_status) => {
			const holder = org({
				plan_status,
				trial_available: false,
				next_renewal_at: '2026-11-15T00:00:00Z'
			});
			const summary = renewalSummary(
				plan('Month', { base_cents: 5000 }),
				holder,
				{ payment: 'method_on_file', termUnpaid: false },
				now
			);
			expect(summary.nextChargeAt).toEqual(new Date('2026-11-15T00:00:00Z'));
			expect(summary.periodCents).toBe(5000);
			expect(summary.today).toEqual({ type: 'rest_of_period', creditedPlan: 'Pro' });
		}
	);

	it.each([
		['one renewal', '2026-10-20T00:00:00Z', '2026-11-20T00:00:00Z'],
		// The day is clamped in September only, not carried on from there.
		['two renewals', '2026-08-31T00:00:00Z', '2026-10-31T00:00:00Z']
	])('names the renewal still to come after a pause ran past %s', (_, stored, next) => {
		const paused = org({ plan_status: 'paused', trial_available: false, next_renewal_at: stored });
		const summary = renewalSummary(
			plan('Month', { type: 'Business' }),
			paused,
			{ payment: 'method_on_file', termUnpaid: false },
			now
		);
		expect(summary.nextChargeAt).toEqual(new Date(next));
		expect(summary.today).toEqual({ type: 'rest_of_period', creditedPlan: 'Pro' });
	});

	it('starts a new period, less the credit, on a change of rate', () => {
		const active = org({
			plan_status: 'active',
			trial_available: false,
			next_renewal_at: '2026-11-15T00:00:00Z'
		});
		const summary = renewalSummary(
			plan('Year'),
			active,
			{ payment: 'method_on_file', termUnpaid: false },
			now
		);
		expect(summary.nextChargeAt).toEqual(new Date(Date.UTC(2027, 9, 25)));
		expect(summary.today).toEqual({ type: 'new_period', creditedPlan: 'Pro' });
	});

	it.each([
		['lapsed', { plan_status: 'cancelled' }],
		['past due', { plan_status: 'past_due' }],
		[
			'on Free with a status',
			{ plan_status: 'active', plan: plan('Month', { type: 'Free', base_cents: 0 }) }
		]
	] as [string, Partial<Organization>][])(
		'charges a new period in full for an org that is %s',
		(_, fields) => {
			const holder = org({
				trial_available: false,
				next_renewal_at: '2026-11-15T00:00:00Z',
				...fields
			});
			const summary = renewalSummary(
				plan('Month', { trial_days: 14 }),
				holder,
				{ payment: 'method_on_file', termUnpaid: false },
				now
			);
			expect(summary.today).toEqual({ type: 'charge' });
			expect(summary.nextChargeAt).toEqual(new Date(Date.UTC(2026, 10, 25)));
		}
	);

	it('credits a cloud plan as usual after a move that left an air-gapped key running', () => {
		const moved = org({
			plan_status: 'active',
			trial_available: false,
			next_renewal_at: '2026-11-15T00:00:00Z',
			air_gapped_key_current_until: '2027-05-01T00:00:00Z'
		});
		const summary = renewalSummary(
			plan('Month', { type: 'Business' }),
			moved,
			{ payment: 'method_on_file', termUnpaid: false },
			now
		);
		expect(summary.today).toEqual({ type: 'rest_of_period', creditedPlan: 'Pro' });
		expect(summary.nextChargeAt).toEqual(new Date('2026-11-15T00:00:00Z'));
	});

	it('credits nothing when a current air-gapped key keeps the license term', () => {
		const holdsKey = org({
			plan: plan('Year', { type: 'SelfHostedPlus' }),
			plan_status: 'active',
			trial_available: false,
			next_renewal_at: '2027-05-01T00:00:00Z',
			air_gapped_key_current_until: '2027-05-01T00:00:00Z'
		});
		const summary = renewalSummary(
			plan('Year'),
			holdsKey,
			{ payment: 'method_on_file', termUnpaid: false },
			now
		);
		expect(summary.today).toEqual({ type: 'charge' });
		expect(summary.nextChargeAt).toEqual(new Date(Date.UTC(2027, 9, 25)));
	});

	it('invoices a plan change for an org that pays by invoice', () => {
		const invoiced = org({ plan_status: 'active', trial_available: false, bills_by_invoice: true });
		expect(
			renewalSummary(plan('Year'), invoiced, { payment: 'method_on_file', termUnpaid: false }, now)
				.today
		).toEqual({
			type: 'invoice_change',
			creditedPlan: 'Pro'
		});
	});

	it('credits nothing and starts a new period while the invoice for the term is unpaid', () => {
		const invoiced = org({
			plan: plan('Year', { type: 'SelfHostedStandard' }),
			plan_status: 'active',
			trial_available: false,
			bills_by_invoice: true,
			next_renewal_at: '2027-05-01T00:00:00Z'
		});
		const plus = plan('Year', { type: 'SelfHostedPlus' });
		const summary = renewalSummary(
			plus,
			invoiced,
			{ payment: 'method_on_file', termUnpaid: true },
			now
		);
		expect(summary.today).toEqual({ type: 'invoice' });
		expect(summary.nextChargeAt).toEqual(new Date(Date.UTC(2027, 9, 25)));
	});

	it('names no charge and no credit when it cannot tell whether the term is paid', () => {
		const invoiced = org({
			plan: plan('Year'),
			plan_status: 'active',
			trial_available: false,
			bills_by_invoice: true,
			next_renewal_at: '2027-05-01T00:00:00Z'
		});
		const business = plan('Year', { type: 'Business' });
		const summary = renewalSummary(
			business,
			invoiced,
			{ payment: 'method_on_file', termUnpaid: null },
			now
		);
		expect(summary.today).toBeNull();
		expect(summary.nextChargeAt).toEqual(new Date('2027-05-01T00:00:00Z'));
	});

	it('bills nothing today for a card that waits for an air-gapped key', () => {
		const active = org({ plan_status: 'active', trial_available: false });
		expect(
			renewalSummary(active.plan, active, { payment: 'air_gapped_key', termUnpaid: false }, now)
				.today
		).toBeNull();
	});

	it.each([
		['Month', Date.UTC(2027, 0, 31, 12), Date.UTC(2027, 1, 28, 12)],
		['Month', Date.UTC(2026, 11, 31), Date.UTC(2027, 0, 31)],
		['Year', Date.UTC(2028, 1, 29), Date.UTC(2029, 1, 28)]
	] as const)('renews on the last day of a shorter month (%s)', (rate, bought, renews) => {
		const lapsed = org({ plan_status: 'cancelled', trial_available: false });
		expect(
			renewalSummary(plan(rate), lapsed, { payment: 'method_on_file', termUnpaid: false }, bought)
				.nextChargeAt
		).toEqual(new Date(renews));
	});
});

describe('isTermUnpaid', () => {
	const holder = org({ plan: plan('Year'), next_renewal_at: '2027-05-01T10:00:00Z' });
	const due = (due_date: string | null) => ({ amount_due_cents: 1, currency: 'usd', due_date });

	it("knows the term's own invoice by when it was sent, and a paid term by none being open", () => {
		expect(isTermUnpaid(holder, null)).toBe(false);
		// Sent on May 1, 2026, an hour after the term started.
		expect(isTermUnpaid(holder, due('2026-05-31T11:00:00Z'))).toBe(true);
		// Sent on May 1, 2027, an hour after the renewal. The date moves once it is paid.
		expect(isTermUnpaid(holder, due('2027-05-31T11:00:00Z'))).toBe(true);
	});

	it.each([
		['sent mid-term for the difference after a plan change', '2026-10-15T00:00:00Z'],
		['sent hours before the renewal, for a plan change late in the term', '2027-05-31T04:00:00Z'],
		['sent before the term started, for a subscription that ended', '2026-05-10T00:00:00Z'],
		['with no due date', null]
	])('cannot tell for an invoice %s', (_, date) => {
		expect(isTermUnpaid(holder, due(date))).toBeNull();
	});
});

describe('paymentSummaryPlan', () => {
	const picked = plan('Year');

	it('summarizes the plan being bought', () => {
		expect(paymentSummaryPlan(org({ plan_status: 'active' }), picked, false, now)).toBe(picked);
	});

	it("summarizes the org's plan when the card ends a trial or pays for an air-gapped key", () => {
		const trialing = org({ plan_status: 'trialing', trial_end_date: '2026-11-01T00:00:00Z' });
		expect(paymentSummaryPlan(trialing, null, false, now)).toBe(trialing.plan);
		const active = org({ plan_status: 'active' });
		expect(paymentSummaryPlan(active, null, true, now)).toBe(active.plan);
	});

	it('shows no summary when the card replaces one on a paid subscription or the plan is free', () => {
		expect(paymentSummaryPlan(org({ plan_status: 'active' }), null, false, now)).toBeNull();
		expect(paymentSummaryPlan(org({ plan_status: 'past_due' }), null, false, now)).toBeNull();
		const free = org({ plan: plan('Month', { base_cents: 0 }) });
		expect(paymentSummaryPlan(free, null, true, now)).toBeNull();
	});
});

describe('planMoveWarning', () => {
	const cloud = plan('Year');
	const selfHosted = plan('Year', { type: 'SelfHostedStandard' });
	const keyUntil = '2027-05-01T12:00:00Z';

	it('says what closes when a cloud org moves to a self-hosted plan', () => {
		expect(planMoveWarning(org({ plan: cloud }), selfHosted)).toBe(
			m.billing_moveClosesCloudInventory()
		);
	});

	it('says what a current air-gapped key loses when its org moves to a cloud plan', () => {
		const holdsKey = org({ plan: selfHosted, air_gapped_key_current_until: keyUntil });
		expect(planMoveWarning(holdsKey, cloud)).toBe(
			m.billing_airGappedMoveToCloud({ date: formatLongDate(keyUntil) })
		);
	});

	it('says nothing when the move gives up neither', () => {
		const holdsKey = org({ plan: selfHosted, air_gapped_key_current_until: keyUntil });
		expect(planMoveWarning(holdsKey, selfHosted)).toBeNull();
		expect(planMoveWarning(org({ plan: selfHosted }), cloud)).toBeNull();
		expect(planMoveWarning(org({ plan: cloud }), cloud)).toBeNull();
		expect(planMoveWarning(org({ plan: cloud }), null)).toBeNull();
	});
});

describe('linkedPlan', () => {
	const monthly = plan('Month', { type: 'SelfHostedStandard' });
	const yearly = plan('Year', { type: 'SelfHostedStandard' });
	const plus = plan('Year', { type: 'SelfHostedPlus' });
	const free = plan('Month', { type: 'Free', base_cents: 0 });
	const offered = [free, plan('Month'), monthly, yearly, plus];
	const open = (type: string, holder: Organization) =>
		linkedPlan(offered, type, holder, holder.plan.type);

	it("opens the plan at the org's rate", () => {
		const holder = org({ plan: plan('Year'), plan_status: 'active' });
		expect(open('SelfHostedStandard', holder)).toBe(yearly);
	});

	it('opens nothing that would change the plan with no confirm step, or that is not sold', () => {
		const holder = org({ plan_status: 'active' });
		expect(open('Free', holder)).toBeNull();
		expect(open('Nonsense', holder)).toBeNull();
	});

	it("opens the org's own plan only once it has lapsed", () => {
		const holder = org({ plan: yearly, plan_status: 'active' });
		expect(open('SelfHostedStandard', holder)).toBeNull();
		expect(open('SelfHostedStandard', { ...holder, plan_status: 'cancelled' })).toBe(yearly);
	});

	it('opens no other self-hosted plan while an air-gapped key is current', () => {
		const holder = org({
			plan: yearly,
			plan_status: 'active',
			air_gapped_key_current_until: '2027-05-01T12:00:00Z'
		});
		expect(open('SelfHostedPlus', holder)).toBeNull();
		expect(open('Pro', holder)).not.toBeNull();
	});
});

import { describe, expect, it } from 'vitest';
import type { Organization } from '#lib/features/organizations/types.ts';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import {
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
		next_renewal_at: null,
		...fields
	} as Organization;
}

describe('renewalSummary', () => {
	it('defers the first charge to the end of a trial', () => {
		const summary = renewalSummary(plan('Month', { trial_days: 14 }), org({}), false, now);
		expect(summary.trialEnds).toBe(true);
		expect(summary.nextChargeAt).toEqual(new Date(now + 14 * day));
	});

	it('charges at once when the purchase ends the trial', () => {
		const trialing = org({ plan_status: 'trialing', trial_end_date: '2026-11-01T00:00:00Z' });
		const summary = renewalSummary(plan('Year'), trialing, true, now);
		expect(summary.trialEnds).toBe(false);
		expect(summary.nextChargeAt).toEqual(new Date(Date.UTC(2027, 9, 25)));
	});

	it('keeps the billing period on a change at the same rate', () => {
		const active = org({ plan_status: 'active', next_renewal_at: '2026-11-15T00:00:00Z' });
		const summary = renewalSummary(plan('Month', { base_cents: 5000 }), active, false, now);
		expect(summary.nextChargeAt).toEqual(new Date('2026-11-15T00:00:00Z'));
		expect(summary.periodCents).toBe(5000);
	});

	it('starts a new period on a change of rate or a new purchase', () => {
		const active = org({ plan_status: 'active', next_renewal_at: '2026-11-15T00:00:00Z' });
		expect(renewalSummary(plan('Year'), active, false, now).nextChargeAt).toEqual(
			new Date(Date.UTC(2027, 9, 25))
		);
		const lapsed = org({ plan_status: 'cancelled', trial_end_date: '2026-01-01T00:00:00Z' });
		expect(renewalSummary(plan('Month'), lapsed, false, now).nextChargeAt).toEqual(
			new Date(Date.UTC(2026, 10, 25))
		);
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

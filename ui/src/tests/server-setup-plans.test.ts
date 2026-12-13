import { describe, expect, it } from 'vitest';
import type { components } from '#lib/api/schema';
import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
import type { Organization } from '#lib/features/organizations/types.ts';
import {
	keyPlanType,
	nonProductionSlotTaken,
	planTrial,
	productionSlotTaken,
	selfHostedPlans
} from '#lib/features/settings/ServerSetupModal/server-setup-plans.ts';
import { billingPlans } from '#lib/shared/stores/metadata.ts';

type InstanceUsage = components['schemas']['InstanceUsage'];

function usage(fields: Partial<InstanceUsage>): InstanceUsage {
	return {
		active: 0,
		limit: null,
		non_production_active: 0,
		non_production_limit: null,
		...fields
	};
}

describe('selfHostedPlans', () => {
	const options = selfHostedPlans(purchasablePlans, 'Year');

	it('offers only licensed plans at the rate, cheapest first', () => {
		expect(options.length).toBeGreaterThanOrEqual(2);
		for (const plan of options) {
			expect(plan.rate).toBe('Year');
			expect(billingPlans.getMetadata(plan.type).license_plan).not.toBeNull();
		}
		const prices = options.map((plan) => plan.base_cents);
		expect(prices).toEqual([...prices].sort((a, b) => a - b));
	});

	it('leaves out cloud plans', () => {
		const cloud = purchasablePlans.filter(
			(plan) => billingPlans.getMetadata(plan.type).license_plan == null
		);
		expect(cloud.length).toBeGreaterThan(0);
		for (const plan of cloud) expect(options).not.toContain(plan);
	});
});

describe('planTrial', () => {
	const [plan] = selfHostedPlans(purchasablePlans, 'Year');

	it("names the plan's trial when the key will start it", () => {
		expect(planTrial(plan, undefined, true)).toEqual({
			type: 'starts',
			days: billingPlans.getMetadata(plan.type).trial_days
		});
	});

	it('names the end date of a running trial', () => {
		const org = {
			plan_status: 'trialing',
			trial_end_date: '2027-01-08T00:00:00Z'
		} as Organization;
		expect(planTrial(plan, org, false)).toEqual({
			type: 'until',
			date: '2027-01-08T00:00:00Z'
		});
	});

	it('names no trial on a paid plan', () => {
		expect(planTrial(plan, { plan_status: 'active' } as Organization, false)).toBeNull();
	});
});

describe('keyPlanType', () => {
	const [standard, plus] = selfHostedPlans(purchasablePlans, 'Year');
	const org = { plan: { type: standard.type } } as Organization;

	it("keeps an online key on the org's plan", () => {
		expect(keyPlanType(false, { airGappedIncluded: false, airGappedPlan: plus }, org)).toBe(
			standard.type
		);
	});

	it('moves an air-gapped key to the plan that includes it', () => {
		expect(keyPlanType(true, { airGappedIncluded: false, airGappedPlan: plus }, org)).toBe(
			plus.type
		);
	});

	it('keeps an air-gapped key on a plan that already includes it', () => {
		expect(keyPlanType(true, { airGappedIncluded: true, airGappedPlan: null }, org)).toBe(
			standard.type
		);
	});
});

describe('productionSlotTaken', () => {
	it('keeps production open until a server has checked in', () => {
		expect(productionSlotTaken(null)).toBe(false);
		expect(productionSlotTaken(usage({ limit: 1 }))).toBe(false);
	});

	it('closes production once the active servers fill the limit', () => {
		expect(productionSlotTaken(usage({ active: 1, limit: 1 }))).toBe(true);
		expect(productionSlotTaken(usage({ active: 2, limit: 1 }))).toBe(true);
	});

	it('never closes on a plan with no limit', () => {
		expect(productionSlotTaken(usage({ active: 5, limit: null }))).toBe(false);
	});

	it('counts non-production servers against their own limit', () => {
		const full = usage({ active: 1, limit: 1, non_production_active: 2, non_production_limit: 2 });
		expect(nonProductionSlotTaken(full)).toBe(true);
		expect(nonProductionSlotTaken({ ...full, non_production_active: 1 })).toBe(false);
	});
});

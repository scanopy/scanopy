import { describe, expect, it } from 'vitest';
import type { components } from '#lib/api/schema';
import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
import type { Organization } from '#lib/features/organizations/types.ts';
import {
	nonProductionSlotTaken,
	planDelta,
	planTrial,
	productionSlotTaken,
	selfHostedPlans
} from '#lib/features/settings/ServerSetupModal/server-setup-plans.ts';
import { billingPlans, features } from '#lib/shared/stores/metadata.ts';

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

describe('planDelta', () => {
	const options = selfHostedPlans(purchasablePlans, 'Year');
	const [lower, higher] = options;

	it('names what the higher plan adds from both sides of the comparison', () => {
		const fromLower = planDelta(lower, options);
		const fromHigher = planDelta(higher, options);
		expect(fromLower.below).toBeNull();
		expect(fromLower.above?.plan).toBe(higher);
		expect(fromHigher.below?.plan).toBe(lower);
		expect(fromHigher.below?.adds).toEqual(fromLower.above?.adds);
	});

	it('lists the listed features the higher plan adds over the lower one', () => {
		const adds = planDelta(higher, options).below?.adds ?? [];
		expect(adds.length).toBeGreaterThan(0);
		expect(billingPlans.getMetadata(higher.type).previous_tier).toBe(lower.type);
		for (const id of adds) {
			expect(billingPlans.getMetadata(higher.type).incremental_features).toContain(id);
			expect(features.getMetadata(id)?.listed_on_plans).toBe(true);
		}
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

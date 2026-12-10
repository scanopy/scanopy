import { describe, expect, it } from 'vitest';
import {
	SNAPSHOT_RETENTION,
	isItemizedAsIntegrations,
	planFeatureKeys,
	planPickerHelpers
} from '#lib/features/billing/plan-features.ts';

const { billingPlanHelpers, featureHelpers, productAreaHelpers } = planPickerHelpers;
const order = productAreaHelpers.getIds();

function flags(planType: string): Record<string, unknown> {
	return billingPlanHelpers.getMetadata(planType).features as unknown as Record<string, unknown>;
}

describe('planFeatureKeys', () => {
	it('lists only features the plan has, never the ones the integrations itemize', () => {
		for (const planType of ['Free', 'Pro', 'Business', 'SelfHostedStandard']) {
			const keys = planFeatureKeys(billingPlanHelpers, featureHelpers, order, planType, null);
			expect(keys.length).toBeGreaterThan(0);
			for (const key of keys) {
				if (key !== SNAPSHOT_RETENTION) expect(flags(planType)[key]).toBe(true);
				expect(isItemizedAsIntegrations(featureHelpers, key)).toBe(false);
			}
		}
	});

	it('lists every feature a higher tier has over a lower one', () => {
		const pro = planFeatureKeys(billingPlanHelpers, featureHelpers, order, 'Pro', null);
		const business = planFeatureKeys(billingPlanHelpers, featureHelpers, order, 'Business', null);
		expect(business).toEqual(expect.arrayContaining(pro));
		expect(business.length).toBeGreaterThan(pro.length);
	});

	it('lists snapshot retention on a cloud plan that keeps snapshots, not on self-hosted', () => {
		expect(planFeatureKeys(billingPlanHelpers, featureHelpers, order, 'Business', null)).toContain(
			SNAPSHOT_RETENTION
		);
		expect(
			planFeatureKeys(billingPlanHelpers, featureHelpers, order, 'SelfHostedStandard', 30)
		).not.toContain(SNAPSHOT_RETENTION);
	});
});

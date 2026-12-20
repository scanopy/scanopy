import type { components } from '#lib/api/schema';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import type { Organization } from '#lib/features/organizations/types.ts';
import { billingPlans } from '#lib/shared/stores/metadata.ts';

type InstanceUsage = components['schemas']['InstanceUsage'];

/** The self-hosted plans the org can be on at `rate`, cheapest first. */
export function selfHostedPlans(plans: BillingPlan[], rate: BillingPlan['rate']): BillingPlan[] {
	return plans
		.filter(
			(plan) => plan.rate === rate && billingPlans.getMetadata(plan.type).license_plan != null
		)
		.sort((a, b) => a.base_cents - b.base_cents);
}

/**
 * The trial the price line names: one the key will start, one running, or none. A trial still to
 * start needs no card; its length is the plan's.
 */
export type PlanTrial = { type: 'starts'; days: number } | { type: 'until'; date: string } | null;

export function planTrial(
	plan: BillingPlan,
	org: Organization | null | undefined,
	trialPending: boolean
): PlanTrial {
	if (trialPending) {
		const days = billingPlans.getMetadata(plan.type).trial_days ?? plan.trial_days ?? 0;
		return days > 0 ? { type: 'starts', days } : null;
	}
	if (org?.plan_status === 'trialing' && org.trial_end_date) {
		return { type: 'until', date: org.trial_end_date };
	}
	return null;
}

/**
 * The plan a key of the chosen type puts the org on: its own plan, except an air-gapped key on a
 * plan without air-gapped servers, which moves the org to `airGappedPlan`.
 */
export function keyPlanType(
	airGapped: boolean,
	access: { airGappedIncluded: boolean; airGappedPlan: BillingPlan | null | undefined },
	org: Organization | null | undefined
): string | null {
	const orgPlanType = org?.plan?.type ?? null;
	if (!airGapped || access.airGappedIncluded) return orgPlanType;
	return access.airGappedPlan?.type ?? null;
}

/** The day the trial `planTrial` describes ends: the running one's end, or one still to start, its
 * full length from today. */
export function trialEndDate(trial: PlanTrial): string | null {
	if (trial?.type === 'until') return trial.date;
	if (trial?.type === 'starts') return new Date(Date.now() + trial.days * 86_400_000).toISOString();
	return null;
}

/**
 * Every production slot on the key is held, so a new server can only be non-production. The
 * server refuses a check-in past the limit by the same rule (`holds_slot`), and a plan with no
 * limit never fills.
 */
export function productionSlotTaken(usage: InstanceUsage | null | undefined): boolean {
	return usage != null && usage.limit != null && usage.active >= usage.limit;
}

/** The same for non-production slots: a new server of either type would be refused. */
export function nonProductionSlotTaken(usage: InstanceUsage | null | undefined): boolean {
	return (
		usage != null &&
		usage.non_production_limit != null &&
		usage.non_production_active >= usage.non_production_limit
	);
}

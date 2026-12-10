import billingPlansJson from '#lib/data/billing-plans.json';
import featuresJson from '#lib/data/features.json';
import productAreasJson from '#lib/data/product-areas.json';
import credentialIntegrationsJson from '#lib/data/credential-integrations.json';
import planLimitsJson from '#lib/data/plan-limits.json';
import { billing_betaFeatureTooltip } from '#lib/paraglide/messages.js';
import { betaProgramUrl } from '#lib/features/support/support.ts';
import { getStabilityTagProps } from '#lib/shared/utils/stability.ts';
import {
	createStaticHelpers,
	type BillingPlanMetadata,
	type CredentialIntegrationMetadata,
	type FeatureMetadata
} from '#lib/shared/stores/metadata.ts';

/** The plan picker's metadata, read from the static fixtures (no API call). */
export const planPickerHelpers = {
	billingPlanHelpers: createStaticHelpers<BillingPlanMetadata>('billing_plans', billingPlansJson),
	featureHelpers: createStaticHelpers<FeatureMetadata>('features', featuresJson),
	productAreaHelpers: createStaticHelpers<object>('product_areas', productAreasJson),
	integrationHelpers: createStaticHelpers<CredentialIntegrationMetadata>(
		'credential_integrations',
		credentialIntegrationsJson
	),
	limitHelpers: createStaticHelpers<object>('plan_limits', planLimitsJson)
};

/** Names and metadata of features; `getIds` gives the backend's declaration order. */
export interface FeatureHelpers {
	getIds: () => string[];
	getMetadata: (id: string | null) => FeatureMetadata;
	getCategory: (id: string | null) => string;
}

export interface PlanHelpers {
	getMetadata: (id: string | null) => BillingPlanMetadata;
}

export const DISCOVERY_INTEGRATIONS = 'discovery_integrations';
export const SNAPSHOT_RETENTION = 'snapshot_retention_days';

export function isComingSoon(featureHelpers: FeatureHelpers, featureKey: string): boolean {
	return featureHelpers.getMetadata(featureKey)?.is_coming_soon === true;
}

/**
 * Features the cards and the comparison show as the itemized integrations instead: the general
 * discovery-integrations flag, and each feature that gates one integration.
 */
export function isItemizedAsIntegrations(
	featureHelpers: FeatureHelpers,
	featureKey: string
): boolean {
	return (
		featureKey === DISCOVERY_INTEGRATIONS ||
		featureHelpers.getMetadata(featureKey)?.gates_integration === true
	);
}

/** Whether the cards and the comparison list this feature (`listed_on_plans`). */
export function isListed(featureHelpers: FeatureHelpers, featureKey: string): boolean {
	return featureHelpers.getMetadata(featureKey)?.listed_on_plans !== false;
}

/**
 * A plan's snapshot retention in days. `SCANOPY_SNAPSHOT_RETENTION_DAYS_OVERRIDE` (`override`)
 * wins for every plan, like the backend's `BillingPlan::snapshot_retention_days`.
 */
export function snapshotRetentionDays(
	planHelpers: PlanHelpers,
	planType: string,
	override: number | null | undefined
): number | null {
	if (override != null) return override;
	const value = (
		planHelpers.getMetadata(planType)?.features as unknown as Record<string, unknown> | undefined
	)?.[SNAPSHOT_RETENTION];
	return typeof value === 'number' ? value : null;
}

/**
 * Features sorted into category display order (`categoryOrder`). Within a category, coming-soon
 * features sort to the end, the rest keep declaration order.
 */
export function sortFeaturesByCategory(
	featureHelpers: FeatureHelpers,
	categoryOrder: string[],
	features: string[]
): string[] {
	const featureOrder = featureHelpers.getIds();
	return [...features].sort((a, b) => {
		const catA = categoryOrder.indexOf(featureHelpers.getCategory(a));
		const catB = categoryOrder.indexOf(featureHelpers.getCategory(b));
		if (catA !== catB) return (catA === -1 ? 99 : catA) - (catB === -1 ? 99 : catB);
		const soon =
			(isComingSoon(featureHelpers, a) ? 1 : 0) - (isComingSoon(featureHelpers, b) ? 1 : 0);
		return soon !== 0 ? soon : featureOrder.indexOf(a) - featureOrder.indexOf(b);
	});
}

/**
 * Every feature a plan includes, as a plan card lists it: in category order, without the features
 * the integrations itemize, and with snapshot retention on a cloud plan that keeps snapshots.
 */
export function planFeatureKeys(
	planHelpers: PlanHelpers,
	featureHelpers: FeatureHelpers,
	categoryOrder: string[],
	planType: string,
	retentionOverride: number | null | undefined
): string[] {
	const metadata = planHelpers.getMetadata(planType);
	const flags = (metadata?.features ?? {}) as unknown as Record<string, unknown>;
	const keys = featureHelpers
		.getIds()
		.filter(
			(key) =>
				flags[key] === true &&
				!isItemizedAsIntegrations(featureHelpers, key) &&
				isListed(featureHelpers, key)
		);
	const retention = snapshotRetentionDays(planHelpers, planType, retentionOverride);
	if (metadata?.hosting !== 'SelfHosted' && retention != null && retention > 0) {
		keys.push(SNAPSHOT_RETENTION);
	}
	return sortFeaturesByCategory(featureHelpers, categoryOrder, keys);
}

/**
 * A beta feature's tag, linking to the beta program sign-up; `null` for a stable feature, and for
 * one still coming soon, which carries the Coming Soon tag instead.
 */
export function featureBetaTag(featureHelpers: FeatureHelpers, featureKey: string, cloud: boolean) {
	if (isComingSoon(featureHelpers, featureKey)) return null;
	return getStabilityTagProps(
		featureHelpers.getMetadata(featureKey)?.stability,
		billing_betaFeatureTooltip(),
		betaProgramUrl('app_plans', cloud)
	);
}

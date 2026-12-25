<script lang="ts">
	/**
	 * BillingPlanForm Component
	 *
	 * Card-based layout with explained plan limits, incremental feature highlights,
	 * and expandable full comparison grid. Responsive: 1 col mobile, 2 col tablet,
	 * auto-fit desktop.
	 */
	import { tick, untrack } from 'svelte';
	import { SvelteMap, SvelteSet } from 'svelte/reactivity';
	import { Check, X, ChevronDown, ChevronUp, Info, Loader2 } from '@lucide/svelte';
	import {
		billing_compareAllFeatures,
		billing_dayFreeTrial,
		billing_dayRetention,
		billing_everythingInPlanPlus,
		billing_extraSeatsMonthly,
		billing_extraSitesMonthly,
		billing_includedCount,
		billing_nonProductionCount,
		billing_rateMonthly,
		billing_rateMonthlyEquivalent,
		billing_rateMonthlyEquivalentApprox,
		billing_rateYearly,
		billing_hostingCloudTooltip,
		billing_hostingSelfHostedTooltip,
		billing_selfHosted,
		billing_showFeatures,
		billing_hideFeatures,
		billing_startDayFreeTrial,
		billing_switchPlan,
		billing_trialContinues,
		billing_viewOnGithub,
		billing_yourCurrentPlan,
		common_cloud,
		common_comingSoon,
		common_custom,
		common_feature,
		common_getStarted,
		billing_continueOnPlan,
		common_hide,
		common_servers,
		common_monthly,
		common_sites,
		common_seats,
		common_unlimited,
		common_yearly,
		common_recommended,
		billing_recommendationReason,
		errors_billing_air_gapped_plan_change_blocked
	} from '#lib/paraglide/messages.js';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import ToggleGroup from './ToggleGroup.svelte';
	import {
		recommendationFor,
		type BillingPlan,
		type PlanPickerHosting,
		type PlanRecommendations
	} from './types';
	import { signupIntents } from '#lib/shared/stores/metadata.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import type {
		BillingPlanMetadata,
		CredentialIntegrationMetadata,
		FeatureMetadata
	} from '#lib/shared/stores/metadata.ts';
	import type { ColorStyle } from '#lib/shared/utils/styling.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import PlanFeatureList from './PlanFeatureList.svelte';
	import { isLockedByAirGappedKey } from './renewal.ts';
	import {
		DISCOVERY_INTEGRATIONS,
		SNAPSHOT_RETENTION,
		featureBetaTag,
		isComingSoon as isComingSoonFeature,
		isItemizedAsIntegrations as isItemized,
		isListed as isListedFeature,
		snapshotRetentionDays,
		sortFeaturesByCategory as sortByCategory
	} from './plan-features';

	const configQuery = useConfigQuery();

	/**
	 * Interface for metadata helpers props.
	 * Both app store helpers and website fixture helpers satisfy this interface.
	 */
	interface MetadataHelpers<T> {
		getMetadata: (id: string | null) => T;
		getDescription: (id: string | null) => string;
		getName: (id: string | null) => string;
		getCategory: (id: string | null) => string;
		getIconComponent: (id: string | null) => IconComponent;
		getColorHelper: (id: string | null) => ColorStyle;
	}

	// ============================================================================
	// Props
	// ============================================================================

	interface Props {
		plans: BillingPlan[];
		billingPlanHelpers: MetadataHelpers<BillingPlanMetadata>;
		/** Feature names and metadata; `getIds` gives the backend's declaration order. */
		featureHelpers: MetadataHelpers<FeatureMetadata> & { getIds: () => string[] };
		/** Names and icons of the category headings features are grouped under, in display order
		 * (`product-areas.json`). */
		productAreaHelpers: MetadataHelpers<object> & { getIds: () => string[] };
		/** Names the discovery integrations itemized on each card (`credential-integrations.json`). */
		integrationHelpers: MetadataHelpers<CredentialIntegrationMetadata>;
		/** Explains each counted limit on the cards (`plan-limits.json`). */
		limitHelpers: MetadataHelpers<object>;
		onPlanSelect: (plan: BillingPlan) => void | Promise<void>;
		/** Show the Cloud / Self-Hosted toggle (and hosting tags on each card). */
		showHosting?: boolean;
		/** The plan the org's signup intents call for on each hosting tab, with why. */
		recommendation?: PlanRecommendations | null;
		/** Tab the Cloud / Self-Hosted toggle opens on (only used with showHosting). */
		initialHosting?: PlanPickerHosting;
		class?: string;
		/** If true, user is a returning customer and should not see trial offers */
		isReturningCustomer?: boolean;
		/** If true, user is currently on an active trial */
		isCurrentlyTrialing?: boolean;
		/** The org's current plan type — shown as non-selectable "Your current plan". */
		currentPlanType?: string | null;
		/**
		 * The org lapsed on `currentPlanType` (subscription ended, no paid plan
		 * chosen since), so that plan is selectable again: continuing on it is a
		 * new subscription, not a no-op.
		 */
		currentPlanLapsed?: boolean;
		/**
		 * The date the org's air-gapped key holds it to its license plan until
		 * (`air_gapped_key_current_until`). Until then every other license plan is shown but can't
		 * be chosen, with the date as the reason, the same refusal the server gives.
		 */
		airGappedLockedUntil?: string | null;
		/** Until then no plan can be picked: what a pick does depends on the org. */
		isOrgLoaded?: boolean;
	}

	// eslint-disable-next-line svelte/no-unused-props
	let {
		plans,
		billingPlanHelpers,
		featureHelpers,
		productAreaHelpers,
		integrationHelpers,
		limitHelpers,
		onPlanSelect,
		class: className = '',
		showHosting = false,
		initialHosting = 'cloud',
		isReturningCustomer = false,
		isCurrentlyTrialing = false,
		currentPlanType = null,
		currentPlanLapsed = false,
		airGappedLockedUntil = null,
		isOrgLoaded = true,
		recommendation = null
	}: Props = $props();

	function lockedReason(plan: BillingPlan): string | null {
		if (!airGappedLockedUntil) return null;
		if (!isLockedByAirGappedKey(plan, currentPlanType, airGappedLockedUntil)) return null;
		return errors_billing_air_gapped_plan_change_blocked({
			date: formatLongDate(airGappedLockedUntil)
		});
	}

	/** One line per intent behind a recommendation: the intent, and the features it needs. */
	function recommendationReasons(planType: string): string[] {
		return (recommendationFor(recommendation, planType)?.reasons ?? []).map((reason) =>
			billing_recommendationReason({
				intent: signupIntents.getName(reason.intent),
				features: joinList(
					reason.features.map((id) => featureHelpers.getName(id)),
					'conjunction'
				)
			})
		);
	}

	let loadingPlanType = $state<string | null>(null);
	let showFullComparison = $state(false);
	let comparisonTable: HTMLDivElement | undefined = $state();

	// Opening the table scrolls it into view, since it renders below the plan cards.
	async function toggleFullComparison() {
		showFullComparison = !showFullComparison;
		if (!showFullComparison) return;
		await tick();
		comparisonTable?.scrollIntoView({ behavior: 'smooth', block: 'start' });
	}

	type BillingPeriod = 'monthly' | 'yearly';
	let billingPeriod = $state<BillingPeriod>('monthly');

	const billingPeriodOptions = [
		{ value: 'monthly', label: common_monthly() },
		{ value: 'yearly', label: common_yearly(), badge: '-20%' }
	];

	// The modal content remounts on every open, so the initial tab is read once.
	let hostingFilter = $state<PlanPickerHosting>(untrack(() => initialHosting));

	const hostingOptions = [
		{ value: 'cloud', label: common_cloud(), tooltip: billing_hostingCloudTooltip() },
		{
			value: 'self_hosted',
			label: billing_selfHosted(),
			tooltip: billing_hostingSelfHostedTooltip()
		}
	];

	// Self-hosted is annual-only (the paid tiers ship yearly), so the Self-Hosted tab
	// always renders yearly rows and locks the Monthly/Yearly toggle to Yearly (disabled).
	let selfHostedActive = $derived(showHosting && hostingFilter === 'self_hosted');

	let filteredPlans = $derived.by(() => {
		let result = plans;
		if (showHosting) {
			result = result.filter((plan) => {
				const hosting = getHosting(plan);
				// Enterprise is hosting-agnostic ('Any') and tops both ladders.
				if (hostingFilter === 'cloud') return hosting === 'Cloud' || hosting === 'Any';
				return hosting === 'SelfHosted' || hosting === 'Any';
			});
		}
		const period: BillingPeriod = selfHostedActive ? 'yearly' : billingPeriod;
		result = result.filter((plan) => {
			// Free plan is always monthly (no yearly variant)
			if (billingPlanHelpers.getMetadata(plan.type)?.is_free) return true;
			if (period === 'monthly') return plan.rate === 'Month';
			if (period === 'yearly') return plan.rate === 'Year';
			return true;
		});
		// Sort Free first; everything else keeps fixture order (stable sort).
		result = [...result].sort((a, b) => {
			if (billingPlanHelpers.getMetadata(a.type)?.is_free) return -1;
			if (billingPlanHelpers.getMetadata(b.type)?.is_free) return 1;
			return 0;
		});
		return result;
	});

	function formatCents(cents: number): string {
		const dollars = cents / 100;
		return dollars % 1 === 0 ? `$${dollars}` : `$${dollars.toFixed(2)}`;
	}

	// ============================================================================
	// Full comparison data
	// ============================================================================

	function getFeatureValue(planType: string, featureKey: string): boolean | string | number | null {
		// `snapshot_retention_days` is a per-plan fixture value with a universal
		// env-var escape hatch (`SCANOPY_SNAPSHOT_RETENTION_DAYS_OVERRIDE`).
		// When the override is set on this deployment, it wins for every plan
		// — mirrors the backend's `BillingPlan::snapshot_retention_days`.
		if (featureKey === 'snapshot_retention_days') {
			const override = configQuery.data?.snapshot_retention_days_override;
			if (override != null) return override;
		}
		const metadata = billingPlanHelpers.getMetadata(planType);
		const features = metadata?.features as unknown as
			Record<string, boolean | string | number | null> | undefined;
		return features?.[featureKey] ?? null;
	}

	const isComingSoon = (featureKey: string) => isComingSoonFeature(featureHelpers, featureKey);

	const betaTag = (featureKey: string) =>
		featureBetaTag(
			featureHelpers,
			featureKey,
			configQuery.data ? isCloud(configQuery.data) : false
		);

	/** Feature categories in display order; unknown ones sort last. */
	let categoryOrder = $derived(productAreaHelpers.getIds());

	/** The category the integrations sit under, on the cards and in the comparison. */
	let discoveryCategory = $derived(featureHelpers.getCategory(DISCOVERY_INTEGRATIONS));

	const isItemizedAsIntegrations = (featureKey: string) => isItemized(featureHelpers, featureKey);

	/**
	 * Each plan lists its integrations in the Integrations page's order. A merged list sorts by the
	 * longest plan list, which holds every integration the others do.
	 */
	let integrationRank = $derived.by(() => {
		const lists = plans.map((p) => billingPlanHelpers.getMetadata(p.type)?.integrations ?? []);
		const longest = lists.reduce<string[]>((a, b) => (b.length > a.length ? b : a), []);
		return new SvelteMap(longest.map((id, i) => [id, i]));
	});

	function sortIntegrations(ids: string[]): string[] {
		const rank = (id: string) => integrationRank.get(id) ?? Number.MAX_SAFE_INTEGER;
		return [...ids].sort((a, b) => rank(a) - rank(b));
	}

	/** Every integration any shown plan includes, in the Integrations page's order. */
	let comparisonIntegrations = $derived(
		sortIntegrations([
			...new Set(
				filteredPlans.flatMap((p) => billingPlanHelpers.getMetadata(p.type)?.integrations ?? [])
			)
		])
	);

	function planHasIntegration(planType: string, integration: string): boolean {
		return (billingPlanHelpers.getMetadata(planType)?.integrations ?? []).some(
			(id) => id === integration
		);
	}

	/** Every feature in the backend's declaration order (`features.json` order). */
	let featureOrder = $derived(featureHelpers.getIds());

	let featureKeys = $derived(
		filteredPlans.length > 0
			? featureOrder.filter(
					(key) =>
						key in (billingPlanHelpers.getMetadata(filteredPlans[0].type)?.features ?? {}) &&
						!isItemizedAsIntegrations(key) &&
						isListed(key)
				)
			: []
	);

	// Group features by category for the full comparison
	let groupedFeatures = $derived.by(() => {
		const groups = new SvelteMap<string, string[]>();
		for (const featureKey of featureKeys) {
			const category = featureHelpers.getCategory(featureKey) || 'Other';
			if (!groups.has(category)) groups.set(category, []);
			groups.get(category)!.push(featureKey);
		}
		// Features keep the backend's declaration order within each category.
		// Sort categories into display order
		const sortedEntries = [...groups.entries()].sort(([a], [b]) => {
			const order: string[] = categoryOrder;
			const aIdx = order.indexOf(a);
			const bIdx = order.indexOf(b);
			if (aIdx === -1 && bIdx === -1) return a.localeCompare(b);
			if (aIdx === -1) return 1;
			if (bIdx === -1) return -1;
			return aIdx - bIdx;
		});
		return new SvelteMap(sortedEntries);
	});

	// Grid column template for full comparison
	let gridColumns = $derived.by(() => {
		const planCount = filteredPlans.length;
		if (planCount === 0) return '120px 1fr';
		return `minmax(100px, 20%) repeat(${planCount}, minmax(100px, 1fr))`;
	});

	// ============================================================================
	// Helper functions
	// ============================================================================

	// A yearly plan with a price reads annual-first ("$960/yr") with the monthly equivalent under
	// it, cloud and self-hosted alike. A $0 plan and a custom price have no yearly total to show.
	function isAnnual(plan: BillingPlan): boolean {
		const metadata = billingPlanHelpers.getMetadata(plan.type);
		return !metadata?.custom_price && plan.rate === 'Year' && plan.base_cents > 0;
	}

	/** "that's $80/mo" under a yearly total; "about" only when the yearly total doesn't divide by 12. */
	function monthlyEquivalent(plan: BillingPlan): string {
		if (!isAnnual(plan)) return '';
		const amount = formatCents(plan.base_cents / 12);
		return plan.base_cents % 12 === 0
			? billing_rateMonthlyEquivalent({ amount })
			: billing_rateMonthlyEquivalentApprox({ amount });
	}

	// Every card gets the monthly-equivalent row when any card shows a yearly total, so rows align.
	let showsAnnual = $derived(filteredPlans.some(isAnnual));

	function formatDollars(cents: number): string {
		return `$${(cents / 100).toLocaleString('en-US')}`;
	}

	function formatBasePricing(plan: BillingPlan): string {
		const metadata = billingPlanHelpers.getMetadata(plan.type);
		if (metadata?.custom_price) return metadata.custom_price;
		if (isAnnual(plan)) return formatDollars(plan.base_cents);
		return `$${plan.base_cents / 100}`;
	}

	function formatRate(plan: BillingPlan): string {
		const metadata = billingPlanHelpers.getMetadata(plan.type);
		if (metadata?.custom_price) return '';
		if (isAnnual(plan)) return billing_rateYearly();
		return billing_rateMonthly();
	}

	function formatSeatAddonPricing(plan: BillingPlan): string {
		if (plan.seat_cents) {
			const monthly = plan.rate === 'Year' ? plan.seat_cents / 12 : plan.seat_cents;
			return billing_extraSeatsMonthly({ amount: String(monthly / 100) });
		}
		return '';
	}

	function formatSiteAddonPricing(plan: BillingPlan): string {
		if (plan.site_cents) {
			const monthly = plan.rate === 'Year' ? plan.site_cents / 12 : plan.site_cents;
			return billing_extraSitesMonthly({ amount: String(monthly / 100) });
		}
		return '';
	}

	/** The included count, worded as such when more can be bought past it. */
	function formatIncludedLimit(
		included: number | null | undefined,
		unitCents: number | null | undefined,
		plan: BillingPlan
	): string {
		if (unitCents && included != null) return billing_includedCount({ count: included });
		return formatIncludedValue(included, plan);
	}

	function getHosting(plan: BillingPlan): string {
		return billingPlanHelpers.getMetadata(plan.type)?.hosting ?? '';
	}

	function hasTrial(plan: BillingPlan): boolean {
		return !isReturningCustomer && plan.trial_days > 0;
	}

	function hasCustomPrice(plan: BillingPlan): boolean {
		return billingPlanHelpers.getMetadata(plan.type)?.custom_price !== null;
	}

	async function handlePlanSelect(plan: BillingPlan) {
		loadingPlanType = plan.type;
		try {
			await onPlanSelect(plan);
		} finally {
			loadingPlanType = null;
		}
	}

	function formatIncludedValue(value: number | null | undefined, plan?: BillingPlan): string {
		if (value == null && plan && hasCustomPrice(plan)) return common_custom();
		return value == null ? common_unlimited() : String(value);
	}

	/** "30 day retention", beside the Snapshots feature. */
	function formatSnapshotRetention(planType: string): string {
		const days = snapshotRetentionDays(
			billingPlanHelpers,
			planType,
			configQuery.data?.snapshot_retention_days_override
		);
		return days != null ? billing_dayRetention({ count: days }) : '';
	}

	/**
	 * Whether a card lists snapshot retention under Track & share: a cloud plan that keeps
	 * snapshots, for a different window than the visible tier below it. A self-hosted deployment
	 * sets its own window.
	 */
	function listsSnapshotRetention(
		plan: BillingPlan,
		prevTier: string | null | undefined,
		prevTierVisible: boolean
	): boolean {
		if (getHosting(plan) === 'SelfHosted') return false;
		const days = getFeatureValue(plan.type, SNAPSHOT_RETENTION);
		if (typeof days !== 'number' || days === 0) return false;
		return !(prevTier && prevTierVisible && getFeatureValue(prevTier, SNAPSHOT_RETENTION) === days);
	}

	// A row or line that some visible card has renders on every card, invisible where it doesn't
	// apply, so the cards' rows line up across the grid.
	let anySeatAddon = $derived(filteredPlans.some((p) => p.seat_cents));
	let anySiteAddon = $derived(filteredPlans.some((p) => p.site_cents));
	let anySelfHosted = $derived(filteredPlans.some((p) => getHosting(p) === 'SelfHosted'));
	let anyEverythingIn = $derived(
		filteredPlans.some((p) => {
			const prev = billingPlanHelpers.getMetadata(p.type)?.previous_tier;
			return !!prev && filteredPlans.some((q) => q.type === prev);
		})
	);

	const isListed = (featureKey: string) => isListedFeature(featureHelpers, featureKey);

	const sortFeaturesByCategory = (keys: string[]) =>
		sortByCategory(featureHelpers, categoryOrder, keys);

	// ============================================================================
	// Mobile feature list toggle
	// ============================================================================

	let expandedFeatures = $state(new Set<string>());

	function toggleFeatures(planType: string) {
		const next = new SvelteSet(expandedFeatures);
		if (next.has(planType)) {
			next.delete(planType);
		} else {
			next.add(planType);
		}
		expandedFeatures = next;
	}
</script>

<div class="flex min-h-0 flex-1 flex-col {className}">
	<!-- Header with Toggles (fixed, does not scroll) -->
	<div class="flex shrink-0 flex-wrap items-center justify-center gap-2 px-4 py-1 lg:px-6">
		{#if showHosting}
			<ToggleGroup
				options={hostingOptions}
				selected={hostingFilter}
				onchange={(value) => (hostingFilter = value as PlanPickerHosting)}
			/>
		{/if}

		<ToggleGroup
			options={billingPeriodOptions}
			selected={selfHostedActive ? 'yearly' : billingPeriod}
			onchange={(value) => (billingPeriod = value as BillingPeriod)}
			disabled={selfHostedActive}
		/>
	</div>

	<!-- Scrollable content -->
	<div class="min-h-0 flex-1 overflow-y-auto">
		<!-- Plan Cards -->
		<div class="plan-cards-container px-4 lg:px-6">
			<div class="plan-cards-grid">
				{#each filteredPlans as plan (plan.type + plan.rate)}
					{@const IconComponent = billingPlanHelpers.getIconComponent(plan.type)}
					{@const colorHelper = billingPlanHelpers.getColorHelper(plan.type)}
					{@const description = billingPlanHelpers.getDescription(plan.type)}
					{@const trial = hasTrial(plan)}
					{@const metadata = billingPlanHelpers.getMetadata(plan.type)}
					{@const incrementalFeatures = metadata?.incremental_features ?? []}
					{@const prevTier = metadata?.previous_tier}
					{@const prevTierVisible = prevTier
						? filteredPlans.some((p) => p.type === prevTier)
						: false}
					{@const prevTierFeatures =
						prevTier && !prevTierVisible
							? (billingPlanHelpers.getMetadata(prevTier)?.incremental_features ?? [])
							: []}
					{@const displayFeatures = sortFeaturesByCategory([
						...(prevTierFeatures.length > 0
							? [...new Set([...prevTierFeatures, ...incrementalFeatures])]
							: incrementalFeatures
						).filter(
							(key) => !isItemizedAsIntegrations(key) && isListed(key) && key !== SNAPSHOT_RETENTION
						),
						...(listsSnapshotRetention(plan, prevTier, prevTierVisible) ? [SNAPSHOT_RETENTION] : [])
					])}
					{@const incrementalIntegrations = metadata?.incremental_integrations ?? []}
					{@const displayIntegrations =
						prevTier && !prevTierVisible
							? sortIntegrations([
									...new Set([
										...(billingPlanHelpers.getMetadata(prevTier)?.incremental_integrations ?? []),
										...incrementalIntegrations
									])
								])
							: incrementalIntegrations}

					<div class="plan-card card-static card">
						<!-- Plan Header -->
						<div class="flex flex-col items-center gap-2 pb-4">
							<div class="flex items-center gap-2">
								<IconComponent class="{colorHelper.icon} h-5 w-5 lg:h-6 lg:w-6" />
								<span class="text-base font-semibold text-primary lg:text-lg">
									{billingPlanHelpers.getName(plan.type)}
								</span>
								{#if recommendationFor(recommendation, plan.type)}
									<Tag label={common_recommended()} color="Blue" pill />
								{/if}
							</div>
						</div>

						<!-- Pricing -->
						<div class="flex flex-col items-center gap-1 pb-4">
							<div class="flex items-baseline gap-1">
								<span class="text-2xl font-bold text-primary lg:text-3xl">
									{formatBasePricing(plan)}
								</span>
								{#if formatRate(plan)}
									<span class="text-sm text-tertiary">{formatRate(plan)}</span>
								{/if}
							</div>
							{#if showsAnnual}
								<!-- Annual price on the card, monthly equivalent under it. The
								     invisible copy keeps card rows aligned for plans with no annual price. -->
								<div
									class={`text-center text-xs text-tertiary ${isAnnual(plan) ? 'opacity-100' : 'opacity-0'}`}
								>
									{monthlyEquivalent(plan)}
								</div>
							{/if}
							<div
								class={`text-xs font-medium text-success ${(hasTrial(plan) || (isCurrentlyTrialing && plan.trial_days > 0)) && !hasCustomPrice(plan) ? 'opacity-100' : 'opacity-0'}`}
							>
								{isCurrentlyTrialing
									? billing_trialContinues()
									: billing_dayFreeTrial({ days: plan.trial_days })}
							</div>
						</div>

						<!-- Description: always rendered, so every card keeps the same grid rows. The
						     recommendation's reasons share its row for the same reason. -->
						<div class="space-y-2 pb-4 text-center">
							<p class="text-xs leading-relaxed text-tertiary lg:text-sm">
								{description}
							</p>
							{#each recommendationReasons(plan.type) as reason, i (i)}
								<p class="text-xs leading-relaxed text-info">{reason}</p>
							{/each}
						</div>

						<!-- CTA Button -->
						<div class="py-4" style="border-color: var(--color-border)">
							{#if metadata?.purchase_flow === 'stripe' || metadata?.is_free}
								<!-- Free has purchase_flow 'none' but activates in-app like a Stripe plan -->
								{#if plan.type === currentPlanType && !currentPlanLapsed}
									<!-- Sized like the CTA buttons (border, py-2, text-sm) so every card's header is the same height. -->
									<div
										class="flex w-full items-center justify-center gap-2 rounded-md border border-blue-200 bg-blue-50 px-4 py-2 text-sm font-medium text-info dark:border-blue-600/30 dark:bg-blue-900/20"
									>
										<Info class="h-4 w-4 shrink-0" />
										{billing_yourCurrentPlan()}
									</div>
								{:else}
									{@const locked = lockedReason(plan)}
									<!-- The lock reason shows as text under the button: a tooltip never shows on
									     a touch screen. -->
									<div>
										<button
											type="button"
											onclick={() => handlePlanSelect(plan)}
											disabled={!isOrgLoaded || loadingPlanType !== null || locked != null}
											class="btn-primary w-full text-sm"
										>
											{#if loadingPlanType === plan.type}
												<Loader2 class="mx-auto h-4 w-4 animate-spin" />
											{:else if plan.type === currentPlanType}
												{billing_continueOnPlan({ plan: billingPlanHelpers.getName(plan.type) })}
											{:else if isCurrentlyTrialing}
												{billing_switchPlan()}
											{:else if !trial}
												{common_getStarted()}
											{:else}
												{billing_startDayFreeTrial({ days: plan.trial_days })}
											{/if}
										</button>
										{#if locked}
											<p class="mt-2 text-xs leading-relaxed text-secondary">{locked}</p>
										{/if}
									</div>
								{/if}
							{:else}
								<a
									href="https://github.com/scanopy/scanopy"
									target="_blank"
									rel="noopener noreferrer"
									class="btn-secondary inline-block w-full text-center text-sm"
								>
									{billing_viewOnGithub()}
								</a>
							{/if}
						</div>

						<!-- Included limits, striped so each value reads against its label. Each label explains its
						     limit and sits level with its value; extras bill at the unit price noted under the count. -->
						<div class="pb-4">
							<div class="-mx-5">
								<!-- Seats -->
								<div
									class="flex items-start justify-between gap-2 px-5 py-1.5 text-sm odd:bg-gray-100 dark:odd:bg-gray-700/25"
								>
									<span
										class="explainer text-secondary"
										data-tooltip={limitHelpers.getDescription('seats')}
										use:tooltip>{common_seats()}</span
									>
									<div class="flex flex-col items-end text-right">
										<span class="font-medium text-primary">
											{formatIncludedLimit(plan.included_seats, plan.seat_cents, plan)}
										</span>
										<!-- Invisible on a plan that sells no extras while another card does, so the rows
										     line up. -->
										{#if anySeatAddon}
											<span
												class={`text-xs text-tertiary ${plan.seat_cents ? 'opacity-100' : 'opacity-0'}`}
												aria-hidden={!plan.seat_cents}>{formatSeatAddonPricing(plan) || ' '}</span
											>
										{/if}
									</div>
								</div>

								<!-- Sites -->
								<div
									class="flex items-start justify-between gap-2 px-5 py-1.5 text-sm odd:bg-gray-100 dark:odd:bg-gray-700/25"
								>
									<span
										class="explainer text-secondary"
										data-tooltip={limitHelpers.getDescription('sites')}
										use:tooltip>{common_sites()}</span
									>
									<div class="flex flex-col items-end text-right">
										<span class="font-medium text-primary">
											{formatIncludedLimit(plan.included_sites, plan.site_cents, plan)}
										</span>
										{#if anySiteAddon}
											<span
												class={`text-xs text-tertiary ${plan.site_cents ? 'opacity-100' : 'opacity-0'}`}
												aria-hidden={!plan.site_cents}>{formatSiteAddonPricing(plan) || ' '}</span
											>
										{/if}
									</div>
								</div>

								<!-- Servers (self-hosted only: how many servers one license key covers).
								     Invisible on a cloud card beside a self-hosted one. -->
								{#if anySelfHosted}
									{@const selfHosted = getHosting(plan) === 'SelfHosted'}
									{@const production = metadata?.included_instances}
									{@const nonProduction = metadata?.included_non_production_instances}
									<div
										class="flex items-start justify-between gap-2 px-5 py-1.5 text-sm odd:bg-gray-100 dark:odd:bg-gray-700/25 {selfHosted
											? ''
											: 'invisible'}"
										aria-hidden={!selfHosted}
									>
										<span
											class="explainer text-secondary"
											data-tooltip={limitHelpers.getDescription('servers')}
											use:tooltip>{common_servers()}</span
										>
										<span class="text-right font-medium text-primary">
											{#if production == null || nonProduction == null}
												{formatIncludedValue(null, plan)}
											{:else}
												{production} +
												<span
													class="explainer"
													data-tooltip={limitHelpers.getDescription('non_production_servers')}
													use:tooltip>{billing_nonProductionCount({ count: nonProduction })}</span
												>
											{/if}
										</span>
									</div>
								{/if}
							</div>
						</div>

						<!-- Incremental Features -->
						<div class="flex-1 py-4">
							{#if anyEverythingIn}
								<!-- Invisible on a card with no visible tier below it, so feature lists start level. -->
								<p
									class="mb-2 text-xs font-medium text-secondary {prevTier && prevTierVisible
										? ''
										: 'invisible'}"
									aria-hidden={!(prevTier && prevTierVisible)}
								>
									{prevTier && prevTierVisible
										? billing_everythingInPlanPlus({
												planName: billingPlanHelpers.getName(prevTier)
											})
										: ' '}
								</p>
							{/if}

							<!-- Mobile: collapsible feature list -->
							{#if displayFeatures.length > 0 || displayIntegrations.length > 0}
								<button
									type="button"
									class="mb-2 flex items-center gap-1 text-xs font-medium text-tertiary sm:hidden"
									onclick={() => toggleFeatures(plan.type)}
								>
									{expandedFeatures.has(plan.type)
										? billing_hideFeatures()
										: billing_showFeatures()}
									{#if expandedFeatures.has(plan.type)}
										<ChevronUp class="h-3 w-3" />
									{:else}
										<ChevronDown class="h-3 w-3" />
									{/if}
								</button>
							{/if}

							<PlanFeatureList
								planType={plan.type}
								features={displayFeatures}
								integrations={displayIntegrations}
								{billingPlanHelpers}
								{featureHelpers}
								{productAreaHelpers}
								{integrationHelpers}
								class={expandedFeatures.has(plan.type) ? '' : 'hidden sm:block'}
							/>
						</div>
					</div>
				{/each}
			</div>
		</div>

		<!-- Compare All Features Toggle -->
		<div class="flex justify-center py-4">
			<button
				type="button"
				class="btn-primary flex items-center gap-2 text-sm"
				onclick={toggleFullComparison}
			>
				{showFullComparison ? common_hide() : billing_compareAllFeatures()}
				{#if showFullComparison}
					<ChevronUp class="h-4 w-4" />
				{:else}
					<ChevronDown class="h-4 w-4" />
				{/if}
			</button>
		</div>

		<!-- Full Comparison Grid (expandable) -->
		{#if showFullComparison}
			<div bind:this={comparisonTable} class="card mx-4 overflow-auto p-0 lg:mx-10">
				<!-- Plan Name Headers -->
				<div
					class="comparison-row comparison-header-row"
					style="grid-template-columns: {gridColumns}"
				>
					<div class="comparison-label-cell">
						<div class="text-xs font-medium lg:text-sm">{common_feature()}</div>
					</div>
					{#each filteredPlans as plan (plan.type)}
						<div class="comparison-value-cell">
							<span class="text-xs font-semibold text-primary lg:text-sm"
								>{billingPlanHelpers.getName(plan.type)}</span
							>
						</div>
					{/each}
				</div>

				{#each [...groupedFeatures.entries()] as [category, categoryFeatures] (category)}
					{@const CategoryIcon = productAreaHelpers.getIconComponent(category)}
					<!-- Category Header -->
					<div class="comparison-category-row">
						<span
							class="flex items-center gap-2 p-2 text-xs font-semibold tracking-wide text-secondary uppercase lg:p-3 lg:text-sm"
						>
							<CategoryIcon class="h-4 w-4 shrink-0" />
							{productAreaHelpers.getName(category)}
						</span>
					</div>

					{#each categoryFeatures as featureKey (featureKey)}
						{@const comingSoon = isComingSoon(featureKey)}
						{@const beta = betaTag(featureKey)}
						<div class="comparison-row" style="grid-template-columns: {gridColumns}">
							<div class="comparison-label-cell gap-2">
								<div
									class="explainer text-xs font-medium lg:text-sm"
									data-tooltip={featureHelpers.getDescription(featureKey)}
									use:tooltip
								>
									{featureHelpers.getName(featureKey)}
								</div>
								{#if beta}
									<Tag {...beta} />
								{/if}
							</div>
							{#each filteredPlans as plan (plan.type)}
								{@const value = getFeatureValue(plan.type, featureKey)}
								<div class="comparison-value-cell">
									{#if comingSoon && value}
										<Tag label={common_comingSoon()} color="Gray" />
									{:else if typeof value === 'boolean'}
										{#if value}
											<Check class="mx-auto h-4 w-4 text-success lg:h-5 lg:w-5" />
										{:else}
											<X class="mx-auto h-4 w-4 text-muted lg:h-5 lg:w-5" />
										{/if}
									{:else if typeof value === 'number' && value === 0}
										<X class="mx-auto h-4 w-4 text-muted lg:h-5 lg:w-5" />
									{:else if value === null}
										<span class="text-tertiary">&mdash;</span>
									{:else if featureKey === SNAPSHOT_RETENTION}
										<span class="text-xs text-secondary lg:text-sm"
											>{formatSnapshotRetention(plan.type)}</span
										>
									{:else}
										<span class="text-xs text-secondary lg:text-sm">{value}</span>
									{/if}
								</div>
							{/each}
						</div>
					{/each}

					<!-- The integrations themselves, one row each, after the category holding the
					     discovery-integrations feature they stand in for. -->
					{#if category === discoveryCategory && comparisonIntegrations.length > 0}
						<div class="comparison-category-row">
							<span class="p-2 text-xs font-medium text-tertiary lg:p-3 lg:text-sm">
								{featureHelpers.getName(DISCOVERY_INTEGRATIONS)}
							</span>
						</div>
						{#each comparisonIntegrations as integration (integration)}
							<div class="comparison-row" style="grid-template-columns: {gridColumns}">
								<div class="comparison-label-cell">
									<div class="text-xs font-medium lg:text-sm">
										{integrationHelpers.getName(integration)}
									</div>
								</div>
								{#each filteredPlans as plan (plan.type)}
									<div class="comparison-value-cell">
										{#if planHasIntegration(plan.type, integration)}
											<Check class="mx-auto h-4 w-4 text-success lg:h-5 lg:w-5" />
										{:else}
											<X class="mx-auto h-4 w-4 text-muted lg:h-5 lg:w-5" />
										{/if}
									</div>
								{/each}
							</div>
						{/each}
					{/if}
				{/each}
			</div>
		{/if}
	</div>
	<!-- end scrollable content -->
</div>

<style>
	/* Card grid layout */
	.plan-cards-grid {
		display: grid;
		gap: 1rem;
		/* Mobile: single column vertical stack */
		grid-template-columns: 1fr;
	}

	@media (min-width: 640px) {
		.plan-cards-grid {
			grid-template-columns: repeat(2, 1fr);
		}
	}

	@media (min-width: 1024px) {
		.plan-cards-grid {
			grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
			gap: 0.75rem;
		}
	}

	/* Individual plan card. Its six sections (name, price, description, action, limits, features)
	   share the grid's rows with the cards beside it, so each section starts level across them. */
	.plan-card {
		/* The surface over the opaque elevated color, so the modal behind doesn't show through
		   the dark theme's translucent surface. The light theme's surface is opaque already. */
		background:
			linear-gradient(var(--color-bg-surface), var(--color-bg-surface)), var(--color-bg-elevated);
		padding: 1.25rem;
		position: relative;
		display: grid;
		grid-template-rows: subgrid;
		grid-row: span 6;
		row-gap: 0;
	}

	/* ============================================ */
	/* Full comparison grid                         */
	/* ============================================ */

	.comparison-header-row {
		background: var(--color-bg-surface);
		position: sticky;
		top: 0;
		z-index: 11;
	}

	.comparison-category-row {
		border-bottom: 1px solid var(--color-border);
	}

	.comparison-row {
		display: grid;
		min-width: 500px;
		border-bottom: 1px solid var(--color-border);
	}

	.comparison-row:last-child {
		border-bottom: none;
	}

	.comparison-label-cell {
		padding: 0.5rem;
		color: var(--color-text-tertiary);
		text-align: left;
		display: flex;
		align-items: center;
		position: sticky;
		left: 0;
		z-index: 10;
		background: var(--color-bg-surface);
		border-right: 1px solid var(--color-border);
	}

	.comparison-value-cell {
		padding: 0.5rem;
		display: flex;
		align-items: center;
		justify-content: center;
		text-align: center;
		border-right: 1px solid var(--color-border);
	}

	.comparison-value-cell:last-child {
		border-right: none;
	}

	@media (min-width: 1024px) {
		.comparison-label-cell,
		.comparison-value-cell {
			padding: 0.75rem;
		}
	}
</style>

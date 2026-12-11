<script lang="ts">
	import { Check } from '@lucide/svelte';
	import { billing_dayRetention, common_comingSoon } from '#lib/paraglide/messages.js';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import type {
		BillingPlanMetadata,
		CredentialIntegrationMetadata,
		FeatureMetadata
	} from '#lib/shared/stores/metadata.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import type { ColorStyle } from '#lib/shared/utils/styling.ts';
	import {
		DISCOVERY_INTEGRATIONS,
		SNAPSHOT_RETENTION,
		featureBetaTag,
		isComingSoon,
		snapshotRetentionDays
	} from './plan-features';

	interface MetadataHelpers<T> {
		getMetadata: (id: string | null) => T;
		getDescription: (id: string | null) => string;
		getName: (id: string | null) => string;
		getCategory: (id: string | null) => string;
		getIconComponent: (id: string | null) => IconComponent;
		getColorHelper: (id: string | null) => ColorStyle;
	}

	interface Props {
		planType: string;
		/** The features to list, in display order. */
		features: string[];
		/** The integrations to list in the Discovery group, in display order. */
		integrations: string[];
		billingPlanHelpers: MetadataHelpers<BillingPlanMetadata>;
		featureHelpers: MetadataHelpers<FeatureMetadata> & { getIds: () => string[] };
		productAreaHelpers: Pick<MetadataHelpers<object>, 'getIconComponent' | 'getName'> & {
			getIds: () => string[];
		};
		integrationHelpers: Pick<
			MetadataHelpers<CredentialIntegrationMetadata>,
			'getIconComponent' | 'getMetadata' | 'getColorHelper' | 'getName'
		>;
		class?: string;
	}

	let {
		planType,
		features,
		integrations,
		billingPlanHelpers,
		featureHelpers,
		productAreaHelpers,
		integrationHelpers,
		class: className = ''
	}: Props = $props();

	const configQuery = useConfigQuery();

	const betaTag = (featureKey: string) =>
		featureBetaTag(
			featureHelpers,
			featureKey,
			configQuery.data ? isCloud(configQuery.data) : false
		);

	let categoryOrder = $derived(productAreaHelpers.getIds());
	let discoveryCategory = $derived(featureHelpers.getCategory(DISCOVERY_INTEGRATIONS));

	let retention = $derived.by(() => {
		const days = snapshotRetentionDays(
			billingPlanHelpers,
			planType,
			configQuery.data?.snapshot_retention_days_override
		);
		return days != null ? billing_dayRetention({ count: days }) : '';
	});

	/** The format a diagram export writes; null for any other feature, CSV export included. */
	function exportFormat(featureKey: string): string | null {
		return featureHelpers.getMetadata(featureKey)?.export_format ?? null;
	}

	/** A category's place in display order; unknown ones sort last. */
	function categoryRank(category: string): number {
		const i = categoryOrder.indexOf(category);
		return i === -1 ? Number.MAX_SAFE_INTEGER : i;
	}

	/** The feature this one nests under (`parent` in features.json); null for a top-line feature. */
	function parentOf(featureKey: string): string | null {
		return featureHelpers.getMetadata(featureKey)?.parent ?? null;
	}

	type CardEntry =
		{ type: 'feature'; key: string } | { type: 'group'; key: string; members: string[] };

	/**
	 * One category's features, in order: a feature on its own, or a parent with the features under
	 * it that the list holds, indented. A group sits where its first feature would.
	 */
	function cardEntries(categoryFeatures: string[]): CardEntry[] {
		const entries: CardEntry[] = [];
		const groups: Record<string, Extract<CardEntry, { type: 'group' }>> = {};
		const parents = new Set(categoryFeatures.map(parentOf).filter((p) => p !== null));
		for (const key of categoryFeatures) {
			const parent = parentOf(key) ?? (parents.has(key) ? key : null);
			if (!parent) {
				entries.push({ type: 'feature', key });
				continue;
			}
			if (!groups[parent]) {
				groups[parent] = { type: 'group', key: parent, members: [] };
				entries.push(groups[parent]);
			}
			if (key !== parent) groups[parent].members.push(key);
		}
		return entries;
	}

	/**
	 * The features under their category headings, in display order. The integrations sit in the
	 * Discovery group, which a list holding no other Discovery feature still gets.
	 */
	let groups = $derived.by(() => {
		const result: { category: string; features: string[] }[] = [];
		// One group per category, where its first feature falls: the headings are keyed by category.
		for (const key of features) {
			const category = featureHelpers.getCategory(key);
			const group = result.find((g) => g.category === category);
			if (group) group.features.push(key);
			else result.push({ category, features: [key] });
		}
		if (integrations.length > 0 && !result.some((g) => g.category === discoveryCategory)) {
			const at = result.findIndex(
				(g) => categoryRank(g.category) > categoryRank(discoveryCategory)
			);
			result.splice(at === -1 ? result.length : at, 0, {
				category: discoveryCategory,
				features: []
			});
		}
		return result;
	});
</script>

<!-- The integrations under the discovery-integrations feature, one row each with its logo. -->
{#snippet integrationRows()}
	<li class="flex items-start gap-2 text-sm">
		<Check class="mt-0.5 h-4 w-4 shrink-0 text-success" />
		<div class="flex flex-col gap-1">
			<span
				class="explainer self-start text-secondary"
				data-tooltip={featureHelpers.getDescription(DISCOVERY_INTEGRATIONS)}
				use:tooltip>{featureHelpers.getName(DISCOVERY_INTEGRATIONS)}</span
			>
			<ul class="space-y-1">
				{#each integrations as integration (integration)}
					{@const Logo = integrationHelpers.getIconComponent(integration)}
					<li class="flex items-center gap-2 text-xs text-tertiary">
						{#if integrationHelpers.getMetadata(integration)?.logo}
							<!-- A logo draws in its own round frame. -->
							<Logo size={20} />
						{:else}
							<!-- An integration without one gets the same frame around its icon. -->
							<span
								class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border border-gray-300 dark:border-gray-600"
								style="background: var(--color-topology-node-bg)"
							>
								<Logo class="h-3 w-3 {integrationHelpers.getColorHelper(integration).icon}" />
							</span>
						{/if}
						{integrationHelpers.getName(integration)}
					</li>
				{/each}
			</ul>
		</div>
	</li>
{/snippet}

<!-- A parent feature with the features under it, one member per row, laid out like the
     integrations. An export reads as its format, any other feature as its name. -->
{#snippet subRows(parent: string, members: string[])}
	<li class="flex items-start gap-2 text-sm">
		<Check class="mt-0.5 h-4 w-4 shrink-0 text-success" />
		<div class="flex flex-col gap-1">
			<span
				class="explainer self-start text-secondary"
				data-tooltip={featureHelpers.getDescription(parent)}
				use:tooltip>{featureHelpers.getName(parent)}</span
			>
			<ul class="space-y-1">
				{#each members as featureKey (featureKey)}
					{@const beta = betaTag(featureKey)}
					<!-- pl-7: the integration logo (20px) and its gap, so the names line up -->
					<li class="flex items-center gap-2 pl-7 text-xs text-tertiary">
						<span
							class="explainer"
							data-tooltip={featureHelpers.getDescription(featureKey)}
							use:tooltip>{exportFormat(featureKey) ?? featureHelpers.getName(featureKey)}</span
						>
						{#if isComingSoon(featureHelpers, featureKey)}
							<Tag label={common_comingSoon()} color="Gray" />
						{/if}
						{#if beta}
							<Tag {...beta} />
						{/if}
					</li>
				{/each}
			</ul>
		</div>
	</li>
{/snippet}

<!-- A feature category's heading: its icon and name. -->
{#snippet categoryHeading(category: string)}
	{@const CategoryIcon = productAreaHelpers.getIconComponent(category)}
	<div
		class="flex items-center gap-1.5 text-[10px] font-medium tracking-wider text-tertiary uppercase"
	>
		<CategoryIcon class="h-3 w-3 shrink-0" />
		{productAreaHelpers.getName(category)}
	</div>
{/snippet}

<!-- One block per category, striped so each group reads as one. The integrations sit in the
     Discovery group. -->
<ul class="-mx-5 {className}">
	{#each groups as group (group.category)}
		<li class="space-y-1.5 px-5 py-2 odd:bg-gray-100 dark:odd:bg-gray-700/25">
			{@render categoryHeading(group.category)}
			<ul class="space-y-1.5">
				{#each cardEntries(group.features) as entry (entry.key)}
					{#if entry.type === 'group'}
						{@render subRows(entry.key, entry.members)}
					{:else}
						{@const featureKey = entry.key}
						{@const comingSoon = isComingSoon(featureHelpers, featureKey)}
						{@const beta = betaTag(featureKey)}
						<li class="flex items-start gap-2 text-sm">
							<Check
								class="mt-0.5 h-4 w-4 shrink-0 {comingSoon ? 'text-gray-500' : 'text-success'}"
							/>
							<span
								class="explainer {comingSoon ? 'text-tertiary' : 'text-secondary'}"
								data-tooltip={featureHelpers.getDescription(featureKey)}
								use:tooltip>{featureHelpers.getName(featureKey)}</span
							>
							{#if featureKey === SNAPSHOT_RETENTION}
								<span class="text-tertiary">{retention}</span>
							{/if}
							{#if comingSoon}
								<Tag label={common_comingSoon()} color="Gray" />
							{/if}
							{#if beta}
								<Tag {...beta} />
							{/if}
						</li>
					{/if}
				{/each}
				{#if group.category === discoveryCategory && integrations.length > 0}
					{@render integrationRows()}
				{/if}
			</ul>
		</li>
	{/each}
</ul>

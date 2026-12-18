<script lang="ts">
	import { SvelteMap, SvelteSet } from 'svelte/reactivity';
	import { FunnelX } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import {
		topologyOptions,
		updateTopologyOptions,
		selectedTopologyId,
		useTopologiesQuery
	} from '../../../queries';
	import { hoveredEdgeType, presentFilterValues } from '../../../interactions';
	import { isDisabledEdge } from '../../../layout/edge-classification';
	import { getViewLayout } from '../../../layout/view-layout';
	import { useTopology } from '../../../context';
	import { getTopologyEditState, getOptionDisabledTooltip } from '../../../state';
	import { edgeTypes, views } from '#lib/shared/stores/metadata.ts';
	import {
		activeView,
		clearedViewHideSet,
		hiddenEdgeTypes,
		updateHiddenEdgeTypes,
		activeTagFilter,
		updateActiveTagFilter
	} from '../../../queries';
	import {
		coversSeveralEntities,
		declaredMetadataFilters,
		hiddenValuesFor,
		withFilterValues,
		type HiddenMetadataValues,
		type MetadataFilter
	} from '../../../view-filters';
	import { getViewCollectiveNoun } from '../../../labels';
	import { type Color } from '#lib/shared/utils/styling.ts';
	import { useServicesCacheQuery } from '#lib/features/services/queries.ts';
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import type { RenderableTopology } from '../../../types/base';
	import viewsJson from '#lib/data/views.json';
	import TagFilterGroup from './TagFilterGroup.svelte';
	import OptionToggle from './OptionToggle.svelte';
	import CategoryFilterGroup from './CategoryFilterGroup.svelte';
	import FilterGroup from './FilterGroup.svelte';
	import GroupingRuleEditor from './GroupingRuleEditor.svelte';
	import ElementSortSelect from './ElementSortSelect.svelte';
	import EdgeColoringSelect from './EdgeColoringSelect.svelte';
	import EntityFilterHeader from './EntityFilterHeader.svelte';
	import { useTagGroupsQuery, useTagsQuery } from '#lib/features/tags/queries.ts';
	import { compareTagsByGroup } from '#lib/features/tags/groups.ts';
	import {
		common_all,
		common_visual,
		common_dependenciesLabel,
		topology_bundleEdges,
		topology_bundleEdgesHelp,
		topology_dontFadeEdges,
		topology_dontFadeEdgesHelp,
		topology_showMinimap,
		topology_showMinimapHelp,
		topology_showContainerNames,
		topology_showContainerNamesHelp,
		common_byTag,
		common_edges,
		common_clearAll,
		topology_filtersApplyToView,
		topology_layoutHelp,
		common_layout,
		topology_displayHelp,
		topology_nFiltersApplied,
		topology_clearSectionFilters
	} from '#lib/paraglide/messages.js';
	import InspectorSection from '../inspectors/shared/InspectorSection.svelte';

	type EntityType = components['schemas']['EntityDiscriminants'];

	let {
		activeTab,
		renderableTopology
	}: {
		activeTab: 'filter' | 'visual';
		/** Enriched bundle for the active view — site- and snapshot-scoped. */
		renderableTopology: RenderableTopology | undefined;
	} = $props();

	// Get topology row for layout/edit state.
	const topologiesQuery = useTopologiesQuery();
	let topologiesData = $derived(topologiesQuery.data ?? []);
	let topology = $derived(topologiesData.find((t) => t.id === $selectedTopologyId));

	// The enriched topology (from context) carries the active view's built
	// graph; the row no longer stores nodes/edges.
	const topo = useTopology();
	const renderStore = topo.fromContext ? topo.store : null;
	let renderTopology = $derived(renderStore ? $renderStore : null);

	// Unified edit state for gating request-path options
	// Display filters (category / visibility) apply client-side via
	// `tagHiddenNodeIds`, so they work in a read-only snapshot just like the tag
	// and edge-type filters — they don't persist (`saveOptions` bails when
	// read-only) and don't need a rebuild. Read-only enforcement that matters
	// (grouping rules, which DO need a rebuild) lives in `GroupingRuleEditor`.
	let editState = $derived(getTopologyEditState(topology, false, false));

	// Live entity arrays drive tag-filter sections. Hosts query populates the
	// services cache as a side-effect; subnets fetch directly.
	// Host tags come from the topology bundle rather than a separate hosts fetch.
	//
	// This used to be `useHostsQuery({ limit: 0 })` — every host in the
	// organisation, unpaginated (~1.9MB on a 440-host estate), downloaded and
	// parsed on the critical path to interactive, to produce a set of tag ids and
	// one boolean.
	//
	// It also disagreed with the graph. That query passed neither `site_id`
	// nor `at`, so the filter offered tags from hosts on sites you were not
	// viewing, and in snapshot mode offered *live* host tags while the graph
	// showed the snapshot. The bundle is already scoped to the selected site
	// and snapshot, so reading from it makes the filter match what is on screen.
	const servicesCacheQuery = useServicesCacheQuery();
	const subnetsQuery = useSubnetsQuery();
	let hostsData = $derived(renderableTopology?.hosts ?? []);
	let servicesData = $derived(servicesCacheQuery.data ?? []);
	let subnetsData = $derived(subnetsQuery.data ?? []);

	// Tags query — always up-to-date, survives SSE topology overwrites
	const tagsQuery = useTagsQuery();
	const tagGroupsQuery = useTagGroupsQuery();
	// In group order, each group's tags in its own order, so the filter lists read the way the
	// tables and pickers do.
	let allTags = $derived(
		[...(tagsQuery.data ?? [])].sort(compareTagsByGroup(tagGroupsQuery.data ?? []))
	);

	// Derive tags that are actually used per entity type. In a view laid out by tier, a host also
	// matches the Network Tier tag naming its row (see `updateTagFilter`), so those tags are offered
	// even when no host holds one itself.
	let hostTagIds = $derived(
		new Set([
			...hostsData.flatMap((h) => h.tags),
			...(getViewLayout($activeView).algorithm === 'tiered'
				? Object.values(renderableTopology?.host_tiers ?? {}).flatMap((t) =>
						t.tag_id ? [t.tag_id] : []
					)
				: [])
		])
	);
	let serviceTagIds = $derived(new Set(servicesData.flatMap((s) => s.tags)));
	let subnetTagIds = $derived(new Set(subnetsData.flatMap((s) => s.tags)));

	// Filter tags to only those used by each entity type
	let hostTags = $derived(allTags.filter((t) => hostTagIds.has(t.id)));
	let serviceTags = $derived(allTags.filter((t) => serviceTagIds.has(t.id)));
	let subnetTags = $derived(allTags.filter((t) => subnetTagIds.has(t.id)));

	// Check if there are any untagged entities
	let hasUntaggedHosts = $derived(hostsData.some((h) => h.tags.length === 0));
	let hasUntaggedServices = $derived(servicesData.some((s) => s.tags.length === 0));
	let hasUntaggedSubnets = $derived(subnetsData.some((s) => s.tags.length === 0));

	// Derive filter visibility from element_config
	let viewMetaObj = $derived(
		views.getMetadata($activeView) as {
			element_config?: {
				container_entity: EntityType | null;
				element_entities: Array<{ entity_type: EntityType; inline_entities: EntityType[] }>;
			};
		} | null
	);
	let elementConfig = $derived(viewMetaObj?.element_config);

	// Entity types currently hidden in this view via the eye toggle.
	let hiddenEntitiesThisView = $derived(
		(($topologyOptions.request.hide_entities ?? {}) as Record<string, EntityType[]>)[$activeView] ??
			[]
	);

	interface FilterSection {
		entityType: EntityType;
		roles: { container: boolean; element: boolean; inline: boolean };
		hoverable: boolean;
		togglePresent: boolean;
		toggleDisabled: boolean;
		hidden: boolean;
	}

	// Build the ordered filter-section list from the view config + current
	// hide state. Applies the two-layer toggleability rule — see plan:
	//   static:   togglePresent iff !container-role AND (inline OR (element AND ≥2 elements))
	//   dynamic:  toggleDisabled iff would-hide-last-visible-element
	let filterSections = $derived.by((): FilterSection[] => {
		const config = elementConfig;
		if (!config) return [];
		const elementCount = config.element_entities?.length ?? 0;
		const hiddenElementCount = (config.element_entities ?? []).filter((ee) =>
			hiddenEntitiesThisView.includes(ee.entity_type)
		).length;
		const visibleElementCount = elementCount - hiddenElementCount;

		// Accumulate roles per entity type, preserving order: container first,
		// then each element, then any pure-inline entity we haven't seen yet.
		const order: EntityType[] = [];
		const byEntity = new SvelteMap<EntityType, FilterSection['roles']>();
		const push = (type: EntityType, role: keyof FilterSection['roles']) => {
			let roles = byEntity.get(type);
			if (!roles) {
				roles = { container: false, element: false, inline: false };
				byEntity.set(type, roles);
				order.push(type);
			}
			roles[role] = true;
		};
		if (config.container_entity) push(config.container_entity, 'container');
		for (const ee of config.element_entities ?? []) {
			push(ee.entity_type, 'element');
			for (const inline of ee.inline_entities) push(inline, 'inline');
		}

		return order.map((entityType) => {
			const roles = byEntity.get(entityType)!;
			const hidden = hiddenEntitiesThisView.includes(entityType);
			// Entities with any container role never get an eye — their
			// narrower use cases (e.g. "hide VMs only") are served by
			// metadata filters on that entity instead.
			const togglePresent =
				!roles.container && (roles.inline || (roles.element && elementCount >= 2));
			// Floor: can't hide the last visible element entity.
			const toggleDisabled = togglePresent && !hidden && roles.element && visibleElementCount <= 1;
			// Every rendered section is hoverable. ElementNode's hovered-
			// relationship derived decides the visual treatment per card:
			// element-role = border, inline-role = card glow, otherwise
			// no-op. Pure-inline entities (Service in L3) rely on
			// this path for their highlight affordance.
			return {
				entityType,
				roles,
				hoverable: true,
				togglePresent,
				toggleDisabled,
				hidden
			};
		});
	});

	// The active view's metadata filters. One covering a single entity renders in that entity's
	// section; one covering several renders in the view-wide section above them, headed by the
	// view's collective noun.
	let metadataFilters = $derived(declaredMetadataFilters($activeView));
	let viewWideFilters = $derived(metadataFilters.filter(coversSeveralEntities));
	let viewWideLabel = $derived.by(() => {
		const noun = getViewCollectiveNoun($activeView);
		return noun ? `${noun}s` : common_all();
	});
	function sectionFilters(entityType: EntityType): MetadataFilter[] {
		return metadataFilters.filter((f) => !coversSeveralEntities(f) && f.entities[0] === entityType);
	}

	/**
	 * Drop a filter group whose entities all share one value — every toggle
	 * would either show everything or hide everything. Undefined means the
	 * present-value scan hasn't run yet (no topology loaded), in which case the
	 * group is shown rather than flickering out.
	 *
	 * A `Server` filter is always offered, because the response is not evidence of which values
	 * exist: its hidden entities were dropped before the bundle was built. `presentFilterValues`
	 * folds the hidden values back in to compensate, but that only holds while something is
	 * hidden — clear the filter and the fold-back contributes nothing, so the group is judged on
	 * a bundle that has not been refetched yet and disappears, taking with it the only control
	 * that could put the filter back. `hide_metadata_values` reaching the server, the rebuild and
	 * the refetch are three round trips; the panel must not blink out for the length of them.
	 */
	function filterOffersAChoice(filter: MetadataFilter): boolean {
		if (filter.applies === 'Server') return true;
		const present = filter.entities.map((e) => $presentFilterValues[e]?.[filter.filter_type]);
		if (present.every((p) => p === undefined)) return true;
		return new Set(present.flatMap((p) => p ?? [])).size > 1;
	}
	let hiddenMetadataForView = $derived(
		(
			($topologyOptions.request.hide_metadata_values ?? {}) as Record<
				string,
				Record<string, Record<string, string[]>>
			>
		)[$activeView] ?? {}
	);

	function hiddenMetadataValuesFor(filter: MetadataFilter): string[] {
		return hiddenValuesFor(filter, hiddenMetadataForView);
	}

	// Map from entity type to the tag list / untagged flag for the inline body.
	let tagListByEntity = $derived.by(() => {
		const m: Record<string, { tags: typeof hostTags; hasUntagged: boolean }> = {};
		m['Host'] = { tags: hostTags, hasUntagged: hasUntaggedHosts };
		m['Service'] = { tags: serviceTags, hasUntagged: hasUntaggedServices };
		m['Subnet'] = { tags: subnetTags, hasUntagged: hasUntaggedSubnets };
		return m;
	});

	/**
	 * The Visibility group's tags, when the group applies to `entityType`. Entities holding one never
	 * reach the topology, so they are listed from the organization's tags rather than the bundle. The
	 * view's `hidden_by_tag` count says whether it would have drawn one of the type.
	 */
	function visibilityTagsFor(entityType: EntityType) {
		const group = (tagGroupsQuery.data ?? []).find((g) => g.group_type === 'Visibility');
		if (!group?.entity_types?.includes(entityType)) return [];
		// Only where a Visibility tag left something of this type out: a filter that hides nothing
		// has nothing to say.
		if (!renderTopology?.hidden_by_tag?.[entityType]) return [];
		return allTags.filter((tag) => tag.tag_group_id === group.id);
	}

	function hiddenTagIdsForEntity(entityType: EntityType): string[] {
		return $activeTagFilter.hidden_tag_ids?.[entityType] ?? [];
	}

	/** Toggle `tagId` in the active view's hidden list for `entityType`. */
	function onToggleTagForEntity(entityType: EntityType, tagId: string) {
		updateActiveTagFilter((filter) => {
			const hiddenIds = filter.hidden_tag_ids?.[entityType] ?? [];
			const next = hiddenIds.includes(tagId)
				? hiddenIds.filter((id) => id !== tagId)
				: [...hiddenIds, tagId];
			return { hidden_tag_ids: { ...(filter.hidden_tag_ids ?? {}), [entityType]: next } };
		});
	}

	/** Hidden values across `filters`, each filter counted once however many entities it covers. */
	function countHiddenMetadataValues(filters: MetadataFilter[]): number {
		return filters.reduce((sum, f) => sum + hiddenMetadataValuesFor(f).length, 0);
	}

	/**
	 * `hidden` with every filter in `filters` set to an explicit empty list across the entities it
	 * covers. Empty lists rather than removed keys: an absent key is "no opinion", which the server
	 * refills from the view's defaults (see `clearedHideSetFor`).
	 */
	function withFiltersCleared(
		hidden: HiddenMetadataValues | undefined,
		filters: MetadataFilter[]
	): HiddenMetadataValues {
		return filters.reduce((acc, f) => withFilterValues(f, acc, []), hidden ?? {});
	}

	/**
	 * Hidden values counted for the badge, defaults included.
	 *
	 * A product default is a filter in force, and the badge is where a user finds out one is —
	 * without it the count reads 0 on a view that is hiding 103 ports, and Clear all (gated on
	 * this) never renders, so there is nothing to press.
	 */
	function userFilterCountFor(entityType: EntityType): number {
		return (
			hiddenTagIdsForEntity(entityType).length +
			countHiddenMetadataValues(sectionFilters(entityType))
		);
	}

	let viewWideFilterCount = $derived(countHiddenMetadataValues(viewWideFilters));
	let userFilterTotal = $derived(
		filterSections.reduce((sum, s) => sum + userFilterCountFor(s.entityType), 0) +
			viewWideFilterCount
	);

	function clearFiltersForEntity(entityType: EntityType) {
		const view = $activeView;
		updateTopologyOptions((opts) => {
			const hideMeta = {
				...((opts.request.hide_metadata_values ?? {}) as Record<
					string,
					Record<string, Record<string, string[]>>
				>)
			};
			// The filters this section renders. A filter it shares with other entities lives in
			// the view-wide section and is cleared there, so the two never disagree.
			if (hideMeta[view]) {
				hideMeta[view] = withFiltersCleared(hideMeta[view], sectionFilters(entityType));
			}

			return {
				...opts,
				local: {
					...opts.local,
					tag_filter: {
						...opts.local.tag_filter,
						[view]: {
							hidden_tag_ids: {
								...(opts.local.tag_filter[view]?.hidden_tag_ids ?? {}),
								[entityType]: []
							}
						}
					}
				},
				request: {
					...opts.request,
					hide_metadata_values: hideMeta
				}
			};
		});
	}

	function clearViewWideFilters() {
		const view = $activeView;
		updateTopologyOptions((opts) => {
			const hideMeta = {
				...((opts.request.hide_metadata_values ?? {}) as Record<string, HiddenMetadataValues>)
			};
			hideMeta[view] = withFiltersCleared(hideMeta[view], viewWideFilters);
			return { ...opts, request: { ...opts.request, hide_metadata_values: hideMeta } };
		});
	}

	function clearAllFiltersForView() {
		const view = $activeView;
		updateTopologyOptions((opts) => {
			const hideMeta = {
				...((opts.request.hide_metadata_values ?? {}) as Record<
					string,
					Record<string, Record<string, string[]>>
				>)
			};
			hideMeta[view] = clearedViewHideSet(view, hideMeta[view]);

			return {
				...opts,
				local: {
					...opts.local,
					tag_filter: { ...opts.local.tag_filter, [view]: { hidden_tag_ids: {} } }
				},
				request: {
					...opts.request,
					hide_metadata_values: hideMeta
				}
			};
		});
	}

	function toggleHiddenEntity(entityType: EntityType) {
		clearFiltersForEntity(entityType);
		const view = $activeView;
		updateTopologyOptions((opts) => {
			const map = (opts.request.hide_entities ?? {}) as Record<string, EntityType[]>;
			const current = map[view] ?? [];
			const next = current.includes(entityType)
				? current.filter((e) => e !== entityType)
				: [...current, entityType];
			return {
				...opts,
				request: {
					...opts.request,
					hide_entities: { ...map, [view]: next }
				}
			};
		});
	}

	/**
	 * Toggle a single value of `filter`, written under every entity it covers.
	 * Path: request.hide_metadata_values[view][entityType][filterType].
	 */
	function toggleMetadataFilterValue(filter: MetadataFilter, valueId: string) {
		const view = $activeView;
		updateTopologyOptions((opts) => {
			const map = (opts.request.hide_metadata_values ?? {}) as Record<string, HiddenMetadataValues>;
			const current = hiddenValuesFor(filter, map[view]);
			const next = current.includes(valueId)
				? current.filter((v) => v !== valueId)
				: [...current, valueId];
			return {
				...opts,
				request: {
					...opts.request,
					hide_metadata_values: { ...map, [view]: withFilterValues(filter, map[view], next) }
				}
			};
		});
	}

	function toggleEdgeType(edgeType: string) {
		updateHiddenEdgeTypes((hidden) => {
			if (edgeType === DEPENDENCIES_GROUP) {
				// Toggle all dependency edge types together
				const allHidden = dependencyEdgeTypeIds.every((id) =>
					hidden.includes(id as (typeof hidden)[number])
				);
				return allHidden
					? hidden.filter((e) => !dependencyEdgeTypeIds.includes(e))
					: [
							...hidden.filter((e) => !dependencyEdgeTypeIds.includes(e)),
							...(dependencyEdgeTypeIds as (typeof hidden)[number][])
						];
			}

			const idx = hidden.indexOf(edgeType as (typeof hidden)[number]);
			return idx === -1
				? [...hidden, edgeType as (typeof hidden)[number]]
				: hidden.filter((e) => e !== edgeType);
		});
	}

	function handleEdgeTypeHoverStart(value: string, color: Color) {
		const types = value === DEPENDENCIES_GROUP ? dependencyEdgeTypeIds : [value];
		hoveredEdgeType.set({ edgeTypes: types, color: color as string });
	}

	function handleEdgeTypeHoverEnd() {
		hoveredEdgeType.set(null);
	}

	let viewMeta = $derived(viewsJson.find((p) => p.id === $activeView));

	// Sentinel value for the unified dependency toggle
	const DEPENDENCIES_GROUP = 'Dependencies';

	// Edges for the active view, read from the enriched topology's built graph
	// (already the active view's flat slice).
	let activeViewEdges = $derived(renderTopology?.edges ?? []);

	// Determine which edge types are dependency edges from metadata
	let dependencyEdgeTypeIds = $derived.by(() => {
		const seen = new SvelteSet<string>();
		const depTypes: string[] = [];
		for (const edge of activeViewEdges) {
			const et = edge.edge_type;
			if (et && !seen.has(et) && !isDisabledEdge(edge)) {
				seen.add(et);
				const meta = edgeTypes.getMetadata(et);
				if (meta?.is_dependency_edge) depTypes.push(et);
			}
		}
		return depTypes;
	});

	// Build edge types with colors from edges present in the topology
	// Dependency edges are collapsed into a single "Dependencies" toggle
	let edgeTypesWithColors = $derived.by(() => {
		const seen: Record<string, boolean> = {};
		const result: { value: string; label: string; color: Color }[] = [];
		let addedDepGroup = false;
		for (const edge of activeViewEdges) {
			const edgeType = edge.edge_type;
			if (edgeType && !seen[edgeType] && !isDisabledEdge(edge)) {
				seen[edgeType] = true;
				const meta = edgeTypes.getMetadata(edgeType);
				if (meta?.is_dependency_edge) {
					if (!addedDepGroup) {
						addedDepGroup = true;
						const colorHelper = edgeTypes.getColorHelper(edgeType);
						result.push({
							value: DEPENDENCIES_GROUP,
							label: common_dependenciesLabel(),
							color: colorHelper.color
						});
					}
				} else {
					const colorHelper = edgeTypes.getColorHelper(edgeType);
					result.push({
						value: edgeType,
						label: edgeTypes.getName(edgeType) || edgeType,
						color: colorHelper.color
					});
				}
			}
		}
		return result.sort((a, b) => a.label.localeCompare(b.label));
	});

	// Map hide_edge_types to filter-group selected values, replacing individual
	// dependency type IDs with the unified DEPENDENCIES_GROUP sentinel
	let edgeFilterSelectedValues = $derived.by(() => {
		const hidden = $hiddenEdgeTypes;
		const nonDep = hidden.filter((e) => !dependencyEdgeTypeIds.includes(e));
		const allDepHidden =
			dependencyEdgeTypeIds.length > 0 &&
			dependencyEdgeTypeIds.every((id) => hidden.includes(id as (typeof hidden)[number]));
		return allDepHidden ? [...nonDep, DEPENDENCIES_GROUP] : nonDep;
	});

	interface TopologyFieldDef {
		id: string;
		label: () => string;
		type: 'boolean' | 'string';
		path: 'local' | 'request';
		key: string;
		helpText: () => string;
		section: () => string;
		placeholder?: () => string;
	}

	const fieldDefs: TopologyFieldDef[] = [
		// Visual section
		{
			id: 'bundle_edges',
			label: () => topology_bundleEdges(),
			type: 'boolean',
			path: 'local',
			key: 'bundle_edges',
			helpText: () => topology_bundleEdgesHelp(),
			section: () => common_visual()
		},
		{
			id: 'no_fade_edges',
			label: () => topology_dontFadeEdges(),
			type: 'boolean',
			path: 'local',
			key: 'no_fade_edges',
			helpText: () => topology_dontFadeEdgesHelp(),
			section: () => common_visual()
		},
		{
			id: 'show_minimap',
			label: () => topology_showMinimap(),
			type: 'boolean',
			path: 'local',
			key: 'show_minimap',
			helpText: () => topology_showMinimapHelp(),
			section: () => common_visual()
		},
		{
			id: 'show_container_names',
			label: () => topology_showContainerNames(),
			type: 'boolean',
			path: 'local',
			key: 'show_container_names',
			helpText: () => topology_showContainerNamesHelp(),
			section: () => common_visual()
		}
	];

	// Get unique section names in order
	let sectionNames = $derived([...new Set(fieldDefs.map((d) => d.section()))]);

	// Group fields by section
	let sections = $derived(
		sectionNames.map((name) => ({
			name,
			fields: fieldDefs.filter((d) => d.section() === name)
		}))
	);

	// Create form values initialized from topologyOptions
	let values = $state<Record<string, boolean | string | string[]>>({});

	// Initialize values from topologyOptions
	$effect(() => {
		const opts = $topologyOptions;
		const newValues: Record<string, boolean | string | string[]> = {};
		for (const def of fieldDefs) {
			const value =
				def.path === 'local'
					? opts.local[def.key as keyof typeof opts.local]
					: opts.request[def.key as keyof typeof opts.request];
			newValues[def.id] = value as boolean | string | string[];
		}
		values = newValues;
	});

	// Update a field value and sync to topologyOptions
	function updateValue(def: TopologyFieldDef, newValue: boolean | string | string[]) {
		values = { ...values, [def.id]: newValue };

		updateTopologyOptions((opts) =>
			def.path === 'local'
				? { ...opts, local: { ...opts.local, [def.key]: newValue } }
				: { ...opts, request: { ...opts.request, [def.key]: newValue } }
		);
	}
</script>

{#if activeTab === 'filter'}
	<!-- Filters -->
	<div class="space-y-3">
		<div class="flex items-center justify-between gap-2">
			<p class="text-xs font-medium text-secondary">
				{#if userFilterTotal > 0}
					{topology_nFiltersApplied({
						count: userFilterTotal,
						viewName: viewMeta?.name ?? $activeView
					})}
				{:else}
					{topology_filtersApplyToView({ viewName: viewMeta?.name ?? $activeView })}
				{/if}
			</p>
			{#if userFilterTotal > 0}
				<button
					type="button"
					class="btn-secondary shrink-0 gap-1 rounded-sm px-1.5 py-0 text-xs font-medium"
					onclick={clearAllFiltersForView}
				>
					<FunnelX class="h-3 w-3" />
					{common_clearAll()}
				</button>
			{/if}
		</div>

		<div class="space-y-1.5">
			<div class="text-xs font-semibold tracking-wide text-secondary uppercase">
				{common_edges()}
			</div>
			<FilterGroup
				items={edgeTypesWithColors}
				selectedValues={edgeFilterSelectedValues}
				mode="exclude"
				onToggle={toggleEdgeType}
				onHoverStart={handleEdgeTypeHoverStart}
				onHoverEnd={handleEdgeTypeHoverEnd}
			/>
		</div>

		{#snippet metadataFilterGroups(filters: MetadataFilter[])}
			{#each filters.filter(filterOffersAChoice) as filter (filter.filter_type)}
				<CategoryFilterGroup
					entityTypes={filter.entities}
					filterType={filter.filter_type}
					categories={filter.values
						.map((v) => ({
							value: v.id,
							label: v.label,
							color: v.color as Color
						}))
						.sort((a, b) => a.label.localeCompare(b.label))}
					hiddenCategories={hiddenMetadataValuesFor(filter)}
					onToggle={(valueId) => toggleMetadataFilterValue(filter, valueId)}
					disabled={!editState.isEditable}
					label={filter.label}
				/>
			{/each}
		{/snippet}

		{#if viewWideFilters.some(filterOffersAChoice)}
			<div class="filter-section space-y-1.5 border-t border-gray-300 pt-2 dark:border-gray-700">
				<div class="flex items-center gap-1.5 select-none">
					<span class="text-xs font-semibold tracking-wide text-secondary uppercase">
						{viewWideLabel}
					</span>
					{#if viewWideFilterCount > 0}
						<button
							type="button"
							class="btn-secondary gap-1 rounded-sm px-1.5 py-0 text-xs font-medium"
							title={topology_clearSectionFilters({ entity: viewWideLabel })}
							onclick={clearViewWideFilters}
						>
							<FunnelX class="h-3 w-3" />
							{viewWideFilterCount}
						</button>
					{/if}
				</div>
				{@render metadataFilterGroups(viewWideFilters)}
			</div>
		{/if}

		{#each filterSections as section (section.entityType)}
			{@const tagBundle = tagListByEntity[section.entityType]}
			{@const visibilityTags = visibilityTagsFor(section.entityType)}
			{@const metadataFilters = sectionFilters(section.entityType)}
			{@const hasTagBody =
				(!!tagBundle && (tagBundle.tags.length > 0 || tagBundle.hasUntagged)) ||
				visibilityTags.length > 0}
			{@const hasContent = hasTagBody || metadataFilters.length > 0 || section.togglePresent}
			{#if hasContent}
				{@const sectionFilterCount = userFilterCountFor(section.entityType)}
				<div class="filter-section space-y-1.5 border-t border-gray-300 pt-2 dark:border-gray-700">
					<EntityFilterHeader
						entityType={section.entityType}
						hoverable={section.hoverable}
						togglePresent={section.togglePresent}
						toggleDisabled={section.toggleDisabled}
						hidden={section.hidden}
						activeFilterCount={sectionFilterCount}
						onToggle={toggleHiddenEntity}
						onClearSection={clearFiltersForEntity}
					/>
					{#if !section.hidden}
						{#if hasTagBody}
							<TagFilterGroup
								label={metadataFilters.length > 0 ? common_byTag() : undefined}
								tags={tagBundle?.tags ?? []}
								groups={tagGroupsQuery.data ?? []}
								{visibilityTags}
								hiddenTagIds={hiddenTagIdsForEntity(section.entityType)}
								onToggle={(id) => onToggleTagForEntity(section.entityType, id)}
								entityType={section.entityType}
								hasUntagged={tagBundle?.hasUntagged ?? false}
								applicationGroupId={renderableTopology?.application_group_id ?? null}
							/>
						{/if}
						{@render metadataFilterGroups(metadataFilters)}
					{/if}
				</div>
			{/if}
		{/each}
	</div>
{:else if activeTab === 'visual'}
	<!-- How the map draws: the display options, then its layout (sort and group) in its own section -->
	<div class="space-y-3">
		<p class="text-xs text-tertiary">{topology_displayHelp()}</p>
		<EdgeColoringSelect />
		{#each sections as section (section.name)}
			{#each section.fields as def (def.id)}
				{#if def.type === 'boolean'}
					<OptionToggle
						label={def.label()}
						helpText={def.helpText()}
						path={def.path}
						optionKey={def.key}
						disabled={def.path === 'request' && !editState.isEditable}
						disabledReason={def.path === 'request' && !editState.isEditable
							? getOptionDisabledTooltip()
							: ''}
					/>
				{:else if def.type === 'string'}
					<div>
						<label for={def.id} class="mb-1 block text-sm font-medium text-secondary">
							{def.label()}
						</label>
						<input
							type="text"
							id={def.id}
							class="input-field w-full"
							placeholder={def.placeholder?.() ?? ''}
							value={values[def.id] ?? ''}
							oninput={(e) => updateValue(def, e.currentTarget.value)}
						/>
						{#if def.helpText}
							<p class="mt-1 text-xs text-tertiary">{def.helpText()}</p>
						{/if}
					</div>
				{/if}
			{/each}
		{/each}
		<InspectorSection
			id="options:layout"
			title={common_layout()}
			description={topology_layoutHelp()}
		>
			<div class="space-y-3">
				<ElementSortSelect
					disabled={!editState.isEditable}
					disabledReason={editState.isEditable ? '' : getOptionDisabledTooltip()}
				/>
				<GroupingRuleEditor />
			</div>
		</InspectorSection>
	</div>
{/if}

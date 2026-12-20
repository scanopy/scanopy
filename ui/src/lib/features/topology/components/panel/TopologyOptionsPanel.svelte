<script lang="ts">
	import {
		optionsPanelExpanded,
		previewEdges,
		topologyOptions,
		editingDependencyId,
		OPTIONS_PANEL_WIDTH_PX,
		MINIMAP_HEIGHT_PX,
		updateTopologyOptions,
		activeView
	} from '../../queries';
	import { effectiveEdgeColoring, useShareEdgeColoring } from '../../edge-speed';
	import LinkSpeedLegend from '../visualization/LinkSpeedLegend.svelte';
	import type { RenderableTopology, TopologyNode } from '../../types/base';
	import { get } from 'svelte/store';
	import { untrack } from 'svelte';
	import {
		ChevronLeft,
		ChevronRight,
		Filter,
		Eye,
		Gauge,
		Map as MapIcon,
		Search
	} from '@lucide/svelte';
	import OptionsContent from './options/OptionsContent.svelte';
	import InspectorNode from './inspectors/InspectorNode.svelte';
	import InspectorEdge from './inspectors/InspectorEdge.svelte';
	import InspectorMultiSelect from './inspectors/InspectorMultiSelect.svelte';
	import { useSvelteFlow } from '@xyflow/svelte';
	import {
		canGoBack,
		clearSelection,
		goBack,
		selectionTrail,
		useSelectionStores
	} from '../../selection';
	import InspectorSection from './inspectors/shared/InspectorSection.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import TopologySearch from '../visualization/TopologySearch.svelte';
	import InspectorHeader from './inspectors/shared/InspectorHeader.svelte';
	import TopologyMinimap from '../visualization/TopologyMinimap.svelte';
	import { searchOpen, isExporting, openSearch, SEARCH_PANE_FADE } from '../../interactions';
	import { scrollFade } from '#lib/shared/utils/scrollFade.ts';
	import {
		topology_collapsePanel,
		topology_expandPanel,
		common_filters,
		common_search,
		common_display,
		topology_tutorialPanelHint,
		topology_showMinimapHelp,
		topology_linkSpeedLegendTitle,
		topology_backTo
	} from '#lib/paraglide/messages.js';
	import { nodeName } from '../../resolvers';

	type OptionsTab = 'search' | 'filter' | 'visual';

	const ALL_TABS: { id: OptionsTab; label: string; icon: typeof Filter }[] = [
		{ id: 'filter', label: common_filters(), icon: Filter },
		{ id: 'search', label: common_search(), icon: Search },
		{ id: 'visual', label: common_display(), icon: Eye }
	];

	let {
		topology,
		tutorialTopology,
		isReadOnly = false,
		onClearSelection,
		onGroupCreated,
		onDependencyTypeChange,
		shownTabs = ['filter', 'search', 'visual'],
		showMinimap = true,
		statusSlot = $bindable(null)
	}: {
		topology: RenderableTopology | undefined;
		tutorialTopology?: RenderableTopology;
		isReadOnly?: boolean;
		onClearSelection?: () => void;
		onGroupCreated?: (groupId: string) => void;
		onDependencyTypeChange?: (type: string) => void;
		/** The tabs to offer: all three in the app, Search alone in a share viewer, which has no options. */
		shownTabs?: OptionsTab[];
		/** A share can turn its minimap off. */
		showMinimap?: boolean;
		/**
		 * Where the viewer moves the load in progress. Null while the pane is collapsed, and the
		 * viewer floats it on the canvas.
		 */
		statusSlot?: HTMLElement | null;
	} = $props();

	const selectionStores = useSelectionStores();
	const { selectedNode, selectedEdge, selectedNodes } = selectionStores;
	const flow = useSvelteFlow();
	// Back, after a Go to, while its target is still the selection.
	const trail = selectionTrail(selectionStores);
	let backShown = $derived(
		canGoBack($trail, { node: $selectedNode, edge: $selectedEdge, nodes: $selectedNodes })
	);
	// Back names the node it returns to. A link or a multi-selection keeps the plain label.
	let backLabel = $derived.by(() => {
		const to = $trail.at(-1)?.node;
		return to && effectiveTopology
			? topology_backTo({ name: nodeName(to.data as TopologyNode, effectiveTopology) })
			: undefined;
	});
	let tabs = $derived(ALL_TABS.filter((tab) => shownTabs.includes(tab.id)));
	let activeTab = $state<OptionsTab>(untrack(() => shownTabs[0]));

	let isTutorial = $derived(!!tutorialTopology);
	let effectiveTopology = $derived(tutorialTopology ?? topology);

	let multiSelectedNodes = $state(get(selectedNodes));
	selectedNodes.subscribe((value) => {
		multiSelectedNodes = value;
	});

	// Drawn while expanded and through a collapse, which unmounts it (and ends a search) on finishing.
	let contentShown = $state(get(optionsPanelExpanded));
	$effect(() => {
		if ($optionsPanelExpanded) contentShown = true;
	});

	// Auto-expand panel when something is selected
	$effect(() => {
		if ($selectedNode || $selectedEdge || multiSelectedNodes.length >= 2) {
			optionsPanelExpanded.set(true);
		}
	});

	// Clear preview edges when multi-selection drops below 2
	$effect(() => {
		if (multiSelectedNodes.length < 2) {
			previewEdges.set([]);
		}
	});

	// The search shortcut, the canvas search button and the Search tab open the pane on that tab.
	$effect(() => {
		if (!$searchOpen) return;
		optionsPanelExpanded.set(true);
		activeTab = 'search';
	});

	/**
	 * The Search tab opens the search and puts the cursor in it; another tab shows itself. Either one
	 * leaves an inspector shown on its own (a canvas selection, or a result opened in the inspector),
	 * so a new search starts with nothing picked.
	 */
	/** A tab click closes an open inspector and shows the tab: Search keeps a running search and
	 * returns to its results; another tab ends the search with the selection. */
	function selectTab(id: OptionsTab) {
		if (id === 'search') {
			if (!showingOptions) closeInspector();
			openSearch();
			return;
		}
		if (!showingOptions) endSelection();
		activeTab = id;
	}

	/** End the selection, and the search with it. */
	function endSelection() {
		clearSelection(selectionStores);
		onClearSelection?.();
	}

	/** Whether `id`'s content is what the pane shows. */
	function tabShown(id: OptionsTab): boolean {
		return activeTab === id && (showingOptions || (id === 'search' && showingSearch));
	}

	let showingOptions = $derived(!$selectedNode && !$selectedEdge && multiSelectedNodes.length < 2);

	// The search stays mounted above an inspector its own result opened, and goes once a selection
	// elsewhere has ended it.
	let showingSearch = $derived(
		activeTab === 'search' && !isTutorial && (showingOptions || $searchOpen)
	);
	// A search pick's inspector opened to full height. The search runs on behind it, hidden, so
	// closing the inspector brings back its results.
	let pickMaximized = $state(false);
	$effect(() => {
		if (!showingSearch || showingOptions) pickMaximized = false;
	});
	let pickUnderSearch = $derived(showingSearch && !showingOptions && !pickMaximized);

	// The inspector is one view at two sizes: partial under a search, for the result it picked, and full
	// on its own, for any other selection. Either size heads it with its close button.
	let inspectorShown = $derived(!isTutorial && (!showingOptions || !!$editingDependencyId));

	/** Close the inspector: from a search pick, at either size, back to the results; on its own, end
	 * the selection, back to the tab. */
	function closeInspector() {
		if (showingSearch) {
			selectedNode.set(null);
			selectedEdge.set(null);
			return;
		}
		endSelection();
	}

	/** The minimap fills the pane's width inside its section's padding (12px a side). */
	const MINIMAP_PANEL_WIDTH_PX = OPTIONS_PANEL_WIDTH_PX - 24;

	let minimapShown = $derived($topologyOptions.local.show_minimap);

	function setMinimapShown(shown: boolean) {
		updateTopologyOptions((opts) => ({ ...opts, local: { ...opts.local, show_minimap: shown } }));
	}

	// The key to links coloured by speed, while the view colours them by speed.
	const shareEdgeColoring = useShareEdgeColoring();
	let legendShown = $derived(
		effectiveEdgeColoring($topologyOptions.local, $activeView, shareEdgeColoring) === 'Speed'
	);
</script>

<!-- The options pane, docked at the canvas's left edge and styled as part of the app frame, like the
     sidebar beside it. Its width animates the way the sidebar's does; its content stays drawn until
     a collapse finishes. ph-sensitive: the inspector shows the selected node's names and addresses. -->
<aside
	class="topology-options ph-sensitive relative z-20 flex min-h-0 shrink-0 flex-col border-(--color-border) bg-(--color-bg-sidebar) transition-all duration-300 {$optionsPanelExpanded
		? 'border-r'
		: ''}"
	style="width: {$optionsPanelExpanded ? OPTIONS_PANEL_WIDTH_PX : 0}px"
	ontransitionend={(e) => {
		if (e.target === e.currentTarget && !$optionsPanelExpanded) contentShown = false;
	}}
>
	{#if !isTutorial && !$optionsPanelExpanded}
		<!-- Collapsed, the expand control is a tab off the pane's edge, on the canvas. Expanded, it is
		     the last button of the tab row. -->
		<button
			class="absolute top-0 left-full flex h-[38px] w-5 items-center justify-center border-r border-b-2 border-r-(--color-border) border-b-gray-300 bg-(--color-bg-sidebar) text-secondary hover:text-primary dark:border-b-gray-700"
			onclick={() => optionsPanelExpanded.set(true)}
			aria-label={topology_expandPanel()}
			aria-expanded={false}
			data-tooltip={topology_expandPanel()}
			use:tooltip
		>
			<ChevronRight class="h-3.5 w-3.5" />
		</button>
	{/if}
	{#if contentShown}
		<!-- The clip follows the pane's animated width, so a collapse slides the content away under
		     the pane's edge; inside it the content keeps the full width, so it doesn't rewrap. -->
		<div class="flex min-h-0 w-full flex-1 overflow-hidden">
			<div class="flex min-h-0 shrink-0 flex-col" style="width: {OPTIONS_PANEL_WIDTH_PX - 1}px">
				<!-- The tabs, then the collapse button on the same rule. A tab is marked only while its
			     content shows: an inspector covers the options, and a tab click leaves it. -->
				{#if !isTutorial}
					<div class="flex shrink-0">
						{#each tabs as tab (tab.id)}
							<button
								class="flex h-[38px] min-w-0 flex-1 items-center justify-center gap-1 border-b-2 text-xs font-medium transition-colors {tabShown(
									tab.id
								)
									? 'border-blue-500 text-blue-400'
									: 'border-gray-300 text-secondary hover:text-primary dark:border-gray-700'}"
								onclick={() => selectTab(tab.id)}
							>
								<tab.icon class="h-3.5 w-3.5 shrink-0" />
								{tab.label}
							</button>
						{/each}
						<button
							class="flex h-[38px] w-7 shrink-0 items-center justify-center border-b-2 border-gray-300 text-secondary hover:text-primary dark:border-gray-700"
							onclick={() => optionsPanelExpanded.set(false)}
							aria-label={topology_collapsePanel()}
							aria-expanded={true}
							data-tooltip={topology_collapsePanel()}
							use:tooltip
						>
							<ChevronLeft class="h-3.5 w-3.5" />
						</button>
					</div>
				{/if}

				<!-- The search and the inspector share the space between the tabs and the minimap, so the
				     inspector's sizes never reach the minimap. -->
				<div class="flex min-h-0 flex-1 flex-col">
					{#if showingSearch}
						<!-- Mounted while its tab is open, and kept above the inspector a picked result opens, so the
			     list stays beside it. Leaving the tab ends the search. -->
						<!-- Behind a maximized pick it stays laid out, squeezed to nothing as the sheet grows over
					     it, and out of reach of the keyboard. -->
						<div
							class="flex min-h-0 flex-1 flex-col overflow-hidden px-3 {pickMaximized
								? 'invisible'
								: 'pt-3'} {pickMaximized ? '' : pickUnderSearch ? 'pb-2' : 'pb-3'}"
							inert={pickMaximized}
						>
							<TopologySearch />
						</div>
					{/if}

					<!-- Content area: the tab's options, or the inspector. The inspector is one raised sheet at
				     either size, sliding up over what is beneath it as a window of its own: at part of the
				     pane's height under a search's results, at full height otherwise, where it overlaps the tabs' bottom 16px, short of their labels. Its title bar holds its own buttons. It grows between the two, over the results. Its scroller fades
				     at an edge with more past it. -->
					<div
						class="min-h-0 flex-col {inspectorShown
							? `animate-slide-over relative z-10 flex shrink-0 grow-0 overflow-hidden rounded-t-xl border-t border-(--color-border) bg-(--color-topology-bg) shadow-[0_-10px_28px_-4px_rgba(15,23,42,0.3)] transition-[flex-basis,margin] duration-200 ease-out dark:shadow-[0_-10px_28px_-4px_rgba(0,0,0,0.85)] ${pickUnderSearch ? 'basis-[45%]' : '-mt-4 basis-[calc(100%+1rem)]'}`
							: showingSearch
								? 'hidden'
								: 'flex flex-1'}"
					>
						{#if inspectorShown}
							<InspectorHeader
								onBack={backShown ? () => goBack(flow, selectionStores) : undefined}
								{backLabel}
								onMaximize={pickUnderSearch ? () => (pickMaximized = true) : undefined}
								onMinimize={pickMaximized
									? () => {
											pickMaximized = false;
											openSearch();
										}
									: undefined}
								onClose={closeInspector}
							/>
						{/if}
						<div
							class="min-h-0 flex-1 overflow-y-auto {inspectorShown ? 'px-3 pt-2 pb-3' : 'p-3'}"
							use:scrollFade={SEARCH_PANE_FADE}
						>
							{#if multiSelectedNodes.length >= 2 || $editingDependencyId}
								{@const editingDep = $editingDependencyId
									? (effectiveTopology?.dependencies.find((d) => d.id === $editingDependencyId) ??
										null)
									: null}
								<RegionBoundary region="inspector:multi">
									<InspectorMultiSelect
										topology={effectiveTopology}
										{isReadOnly}
										{isTutorial}
										onClearSelection={onClearSelection ?? (() => selectedNodes.set([]))}
										{onGroupCreated}
										{onDependencyTypeChange}
										editingDependency={editingDep}
										onDone={() => {
											editingDependencyId.set(null);
											selectedNodes.set([]);
										}}
									/>
								</RegionBoundary>
							{:else if isTutorial}
								<div class="py-4 text-center text-sm text-secondary">
									{topology_tutorialPanelHint()}
								</div>
							{:else if $selectedNode}
								<!-- Inside the key, so selecting another node clears a failed inspector. -->
								{#key $selectedNode.id}
									<RegionBoundary region="inspector:node">
										<InspectorNode node={$selectedNode} />
									</RegionBoundary>
								{/key}
							{:else if $selectedEdge}
								{#key $selectedEdge.id}
									<RegionBoundary region="inspector:edge">
										<InspectorEdge edge={$selectedEdge} />
									</RegionBoundary>
								{/key}
							{:else if activeTab !== 'search'}
								<RegionBoundary region="topology:options">
									<OptionsContent {activeTab} renderableTopology={effectiveTopology} />
								</RegionBoundary>
							{/if}
						</div>
					</div>
				</div>

				{#if legendShown && !isTutorial}
					<!-- Directly above the minimap. Its collapse is
					     the section's own saved key: no Display option stands behind it. -->
					<div class="shrink-0 border-t border-(--color-border) px-3 py-4">
						<InspectorSection
							id="linkSpeedLegend"
							icon={Gauge}
							title={topology_linkSpeedLegendTitle()}
							guide={false}
						>
							<LinkSpeedLegend floating={false} />
						</InspectorSection>
					</div>
				{/if}

				{#if showMinimap && !isTutorial && !$isExporting}
					<!-- The minimap, below everything else in the pane behind its own rule. Collapsing it writes
			     the saved show_minimap option, which simplified detail's zoom in also opens. The heading keeps the pane's color;
			     below it, the section is the canvas's color edge to edge, the same as the minimap. The heading's
			     16px padding around its 16px icon makes it 48px, so collapsed, its rule lines up with the rule
			     over the sidebar's bottom icons. -->
					<div
						class="shrink-0 border-t border-(--color-border) px-3 {minimapShown ? 'pt-4' : 'py-4'}"
					>
						<InspectorSection
							id="minimap"
							icon={MapIcon}
							description={topology_showMinimapHelp()}
							collapsed={!minimapShown}
							onToggle={() => setMinimapShown(!minimapShown)}
							guide={false}
						>
							<div class="-mx-3 flex justify-center bg-(--color-topology-bg) py-3">
								<TopologyMinimap width={MINIMAP_PANEL_WIDTH_PX} height={MINIMAP_HEIGHT_PX} inline />
							</div>
						</InspectorSection>
					</div>
				{/if}

				<!-- The load in progress, last in the pane under the minimap: out of the way, and only
				     while a load runs. -->
				<div
					bind:this={statusSlot}
					class="shrink-0 border-t border-(--color-border) px-3 py-2 empty:hidden"
				></div>
			</div>
		</div>
	{/if}
</aside>

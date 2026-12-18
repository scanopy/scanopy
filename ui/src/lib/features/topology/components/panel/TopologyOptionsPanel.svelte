<script lang="ts">
	import {
		optionsPanelExpanded,
		selectedNode,
		selectedEdge,
		selectedNodes,
		previewEdges,
		topologyOptions,
		editingDependencyId,
		OPTIONS_PANEL_WIDTH_PX,
		MINIMAP_HEIGHT_PX,
		updateTopologyOptions
	} from '../../queries';
	import type { RenderableTopology } from '../../types/base';
	import { get } from 'svelte/store';
	import {
		ChevronLeft,
		ChevronRight,
		Filter,
		LayoutGrid,
		Eye,
		Map as MapIcon,
		Search
	} from '@lucide/svelte';
	import OptionsContent from './options/OptionsContent.svelte';
	import InspectorNode from './inspectors/InspectorNode.svelte';
	import InspectorEdge from './inspectors/InspectorEdge.svelte';
	import InspectorMultiSelect from './inspectors/InspectorMultiSelect.svelte';
	import FocusActions from './inspectors/shared/FocusActions.svelte';
	import InspectorSection from './inspectors/shared/InspectorSection.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import TopologySearch from '../visualization/TopologySearch.svelte';
	import TopologyMinimap from '../visualization/TopologyMinimap.svelte';
	import { searchOpen, isExporting, openSearch } from '../../interactions';
	import {
		topology_collapsePanel,
		topology_expandPanel,
		common_filters,
		common_search,
		common_layout,
		common_display,
		topology_tutorialPanelHint,
		topology_showMinimapHelp
	} from '#lib/paraglide/messages.js';

	type OptionsTab = 'search' | 'filter' | 'layout' | 'visual';
	let activeTab = $state<OptionsTab>('filter');

	const tabs: { id: OptionsTab; label: string; icon: typeof Filter }[] = [
		{ id: 'search', label: common_search(), icon: Search },
		{ id: 'filter', label: common_filters(), icon: Filter },
		{ id: 'layout', label: common_layout(), icon: LayoutGrid },
		{ id: 'visual', label: common_display(), icon: Eye }
	];

	let {
		topology,
		tutorialTopology,
		isReadOnly = false,
		onClearSelection,
		onGroupCreated,
		onDependencyTypeChange
	}: {
		topology: RenderableTopology | undefined;
		tutorialTopology?: RenderableTopology;
		isReadOnly?: boolean;
		onClearSelection?: () => void;
		onGroupCreated?: (groupId: string) => void;
		onDependencyTypeChange?: (type: string) => void;
	} = $props();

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

	/** The Search tab opens the search and puts the cursor in it; another tab just shows itself. */
	function selectTab(id: OptionsTab) {
		if (id === 'search') openSearch();
		else activeTab = id;
	}

	let showingOptions = $derived(!$selectedNode && !$selectedEdge && multiSelectedNodes.length < 2);

	// The search stays mounted above an inspector its own result opened, and goes once a selection
	// elsewhere has ended it.
	let showingSearch = $derived(
		activeTab === 'search' && !isTutorial && (showingOptions || $searchOpen)
	);

	/** The minimap fills the pane's width inside its section's padding (12px a side). */
	const MINIMAP_PANEL_WIDTH_PX = OPTIONS_PANEL_WIDTH_PX - 24;

	let minimapShown = $derived($topologyOptions.local.show_minimap);

	function setMinimapShown(shown: boolean) {
		updateTopologyOptions((opts) => ({ ...opts, local: { ...opts.local, show_minimap: shown } }));
	}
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
	{#if !isTutorial}
		<!-- Collapse and expand: a tab off the pane's top-right corner in the pane's own color and
		     border, open toward it, so it reads as part of the pane and leaves the tab row its width.
		     Collapsed, it stays on the canvas's edge. -->
		<button
			class="absolute top-0 left-full flex h-[38px] w-5 items-center justify-center border-r border-b-2 border-r-(--color-border) border-b-gray-300 bg-(--color-bg-sidebar) text-secondary hover:text-primary dark:border-b-gray-700"
			onclick={() => optionsPanelExpanded.set(!$optionsPanelExpanded)}
			aria-label={$optionsPanelExpanded ? topology_collapsePanel() : topology_expandPanel()}
			aria-expanded={$optionsPanelExpanded}
			data-tooltip={$optionsPanelExpanded ? topology_collapsePanel() : topology_expandPanel()}
			use:tooltip
		>
			{#if $optionsPanelExpanded}
				<ChevronLeft class="h-3.5 w-3.5" />
			{:else}
				<ChevronRight class="h-3.5 w-3.5" />
			{/if}
		</button>
	{/if}
	{#if contentShown}
		<!-- Laid out at the pane's full width, so the content doesn't rewrap while the width animates -->
		<div
			class="flex min-h-0 flex-1 flex-col overflow-hidden"
			style="width: {OPTIONS_PANEL_WIDTH_PX}px"
		>
			<!-- The tabs, or the inspector's focus controls. A search keeps the tabs: its picked result
		     carries its own Focus button. -->
			<div class="flex shrink-0 items-end">
				{#if (showingOptions || showingSearch) && !isTutorial}
					<div class="flex flex-1">
						{#each tabs as tab (tab.id)}
							<button
								class="flex h-[38px] flex-1 items-center justify-center gap-1.5 border-b-2 text-xs font-medium transition-colors {activeTab ===
								tab.id
									? 'border-blue-500 text-blue-400'
									: 'border-gray-300 text-secondary hover:text-primary dark:border-gray-700'}"
								onclick={() => selectTab(tab.id)}
							>
								<tab.icon class="h-3.5 w-3.5" />
								{tab.label}
							</button>
						{/each}
					</div>
				{:else if !isTutorial}
					<!-- The inspector's focus controls sit where the option tabs do. No rule under them: it is
				     there for the tabs to sit on. -->
					<div class="flex h-[38px] flex-1 items-center justify-end pr-3">
						{#if multiSelectedNodes.length < 2 && !$editingDependencyId}
							<FocusActions node={$selectedNode} edge={$selectedNode ? null : $selectedEdge} />
						{/if}
					</div>
				{/if}
			</div>

			{#if showingSearch}
				<!-- Mounted while its tab is open, and kept above the inspector a picked result opens, so the
			     list stays beside it. Leaving the tab ends the search. -->
				<div class="shrink-0 px-3 pt-3">
					<TopologySearch placement="panel" />
				</div>
			{/if}

			<!-- Content area. Under a search, a rule sets the picked result's inspector apart from the list. -->
			<div
				class="min-h-0 flex-1 overflow-y-auto p-3 {showingSearch && !showingOptions
					? 'mt-3 border-t border-(--color-border)'
					: ''}"
			>
				{#if multiSelectedNodes.length >= 2 || $editingDependencyId}
					{@const editingDep = $editingDependencyId
						? (effectiveTopology?.dependencies.find((d) => d.id === $editingDependencyId) ?? null)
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

			{#if !isTutorial && !$isExporting}
				<!-- The minimap, below everything else in the pane behind its own rule. Collapsing it writes
			     the same option as the Display tab's minimap toggle. The heading keeps the pane's color;
			     below it, the section is the canvas's color edge to edge, the same as the minimap. -->
				<div
					class="shrink-0 border-t border-(--color-border) px-3 {minimapShown ? 'pt-2' : 'py-2'}"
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
		</div>
	{/if}
</aside>

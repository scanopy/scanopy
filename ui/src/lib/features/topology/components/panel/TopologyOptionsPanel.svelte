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
		Map as MapIcon
	} from '@lucide/svelte';
	import OptionsContent from './options/OptionsContent.svelte';
	import InspectorNode from './inspectors/InspectorNode.svelte';
	import InspectorEdge from './inspectors/InspectorEdge.svelte';
	import InspectorMultiSelect from './inspectors/InspectorMultiSelect.svelte';
	import FocusActions from './inspectors/shared/FocusActions.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import TopologySearch from '../visualization/TopologySearch.svelte';
	import TopologyMinimap from '../visualization/TopologyMinimap.svelte';
	import { searchOpen, isExporting } from '../../interactions';
	import {
		topology_collapsePanel,
		topology_expandPanel,
		common_filters,
		common_layout,
		common_display,
		topology_tutorialPanelHint,
		common_minimap,
		topology_minimizeMinimap,
		topology_expandMinimap
	} from '#lib/paraglide/messages.js';

	type OptionsTab = 'filter' | 'layout' | 'visual';
	let activeTab = $state<OptionsTab>('filter');

	const tabs: { id: OptionsTab; label: string; icon: typeof Filter }[] = [
		{ id: 'filter', label: common_filters(), icon: Filter },
		{ id: 'layout', label: common_layout(), icon: LayoutGrid },
		{ id: 'visual', label: common_display(), icon: Eye }
	];

	let {
		topology,
		tutorialTopology,
		isReadOnly = false,
		raised = false,
		onClearSelection,
		onGroupCreated,
		onDependencyTypeChange
	}: {
		topology: RenderableTopology | undefined;
		tutorialTopology?: RenderableTopology;
		isReadOnly?: boolean;
		/**
		 * Lift the panel above a `TopologyOverlay`'s shroud, which otherwise covers it and
		 * swallows every click. Set it whenever the panel is what the user needs to act on while
		 * an overlay is up — the empty states, whose filters live in here.
		 */
		raised?: boolean;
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

	// The search shortcut and the canvas search button open the pane to reach the search.
	$effect(() => {
		if ($searchOpen) optionsPanelExpanded.set(true);
	});

	let showingOptions = $derived(!$selectedNode && !$selectedEdge && multiSelectedNodes.length < 2);

	/** The minimap fills the pane's width inside its padding. */
	const MINIMAP_PANEL_WIDTH_PX = OPTIONS_PANEL_WIDTH_PX - 24;

	let minimapShown = $derived($topologyOptions.local.show_minimap);

	function setMinimapShown(shown: boolean) {
		updateTopologyOptions((opts) => ({ ...opts, local: { ...opts.local, show_minimap: shown } }));
	}
</script>

<!-- Floating Panel. ph-sensitive: the inspector shows the selected node's names and addresses. -->
<div
	class="topology-options ph-sensitive absolute top-4 left-4 duration-300 {isTutorial || raised
		? 'z-30'
		: 'z-10'} {$optionsPanelExpanded ? '' : 'w-auto'}"
	style={$optionsPanelExpanded ? `width: ${OPTIONS_PANEL_WIDTH_PX}px` : ''}
>
	<!-- A column: the search and tabs, the content that scrolls, then the minimap. Its height leaves
	     room for the page header and the canvas's bottom bar. -->
	<div
		class="card-static card flex flex-col p-0 shadow-lg"
		style={$optionsPanelExpanded
			? `max-height: calc(100dvh - var(--app-banner-height, 0px) - ${isTutorial ? 180 : 198}px);`
			: ''}
	>
		{#if $optionsPanelExpanded}
			{#if !isTutorial}
				<!-- The collapse caret, then the search. Above the tabs and the inspector, so a picked result
				     stays listed beside the inspector it opened. -->
				<div class="flex shrink-0 items-start">
					<button
						class="btn-icon shrink-0 rounded-xl p-3"
						onclick={() => optionsPanelExpanded.set(false)}
						aria-label={topology_collapsePanel()}
					>
						<ChevronLeft class="h-5 w-5 text-secondary" />
					</button>
					<div class="min-w-0 flex-1 py-1.5 pr-3">
						<TopologySearch placement="panel" />
					</div>
				</div>
			{/if}
			<!-- Tabs, or the inspector's focus controls -->
			<div class="flex shrink-0 items-end">
				{#if showingOptions && !isTutorial}
					<div class="flex flex-1">
						{#each tabs as tab (tab.id)}
							<button
								class="flex flex-1 items-center justify-center gap-1.5 border-b-2 pt-2.5 pb-2 text-xs font-medium transition-colors {activeTab ===
								tab.id
									? 'border-blue-500 text-blue-400'
									: 'border-gray-300 text-secondary hover:text-primary dark:border-gray-700'}"
								onclick={() => (activeTab = tab.id)}
							>
								<tab.icon class="h-3.5 w-3.5" />
								{tab.label}
							</button>
						{/each}
					</div>
				{:else if !isTutorial}
					<!-- The inspector's focus controls sit where the option tabs do. No rule under them: it is
					     there for the tabs to sit on. -->
					<div class="flex flex-1 items-center justify-end self-stretch px-3 pt-1">
						{#if multiSelectedNodes.length < 2 && !$editingDependencyId}
							<FocusActions node={$selectedNode} edge={$selectedNode ? null : $selectedEdge} />
						{/if}
					</div>
				{/if}
			</div>

			<!-- Content area -->
			<div class="min-h-0 flex-1 overflow-y-auto p-3">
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
				{:else}
					<RegionBoundary region="topology:options">
						<OptionsContent {activeTab} renderableTopology={effectiveTopology} />
					</RegionBoundary>
				{/if}
			</div>

			{#if !isTutorial && !$isExporting}
				<!-- The minimap, below everything else in the pane behind its own rule. Collapsing it writes
				     the same option as the Display tab's minimap toggle. -->
				<div class="shrink-0 border-t border-gray-300 px-3 py-2 dark:border-gray-700">
					<button
						type="button"
						class="flex w-full items-center gap-1.5 text-left text-sm font-medium text-secondary hover:text-primary"
						aria-expanded={minimapShown}
						aria-label={minimapShown ? topology_minimizeMinimap() : topology_expandMinimap()}
						onclick={() => setMinimapShown(!minimapShown)}
					>
						<ChevronRight
							class="h-4 w-4 shrink-0 text-tertiary transition-transform {minimapShown
								? 'rotate-90'
								: ''}"
						/>
						<MapIcon class="h-4 w-4 shrink-0 text-tertiary" />
						{common_minimap()}
					</button>
					{#if minimapShown}
						<div class="pt-2">
							<TopologyMinimap width={MINIMAP_PANEL_WIDTH_PX} height={MINIMAP_HEIGHT_PX} inline />
						</div>
					{/if}
				</div>
			{/if}
		{:else if !isTutorial}
			<!-- Collapsed toggle button - just the chevron -->
			<button
				class="btn-icon rounded-2xl p-3"
				onclick={() => optionsPanelExpanded.set(true)}
				aria-label={topology_expandPanel()}
			>
				<ChevronRight class="h-5 w-5 text-secondary" />
			</button>
		{/if}
	</div>
</div>

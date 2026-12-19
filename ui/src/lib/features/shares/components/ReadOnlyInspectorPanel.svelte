<script lang="ts">
	import { getContext, setContext } from 'svelte';
	import type { Writable } from 'svelte/store';
	import type { Node, Edge } from '@xyflow/svelte';
	import { ChevronLeft, ChevronRight } from '@lucide/svelte';
	import InspectorNode from '#lib/features/topology/components/panel/inspectors/InspectorNode.svelte';
	import InspectorEdge from '#lib/features/topology/components/panel/inspectors/InspectorEdge.svelte';
	import TopologySearch from '#lib/features/topology/components/visualization/TopologySearch.svelte';
	import OpenInInspectorButton from '#lib/features/topology/components/panel/inspectors/shared/OpenInInspectorButton.svelte';
	import { searchOpen, SEARCH_PANE_FADE } from '#lib/features/topology/interactions.ts';
	import { scrollFade } from '#lib/shared/utils/scrollFade.ts';
	import {
		optionsPanelExpanded,
		MINIMAP_FITVIEW_BOTTOM_PX
	} from '#lib/features/topology/queries.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { topology_collapsePanel, topology_expandPanel } from '#lib/paraglide/messages.js';

	interface Props {
		showMinimap?: boolean;
	}
	let { showMinimap = false }: Props = $props();

	setContext('staticTags', true);

	// Get selected node/edge from context (set by ReadOnlyTopologyViewer)
	const selectedNode = getContext<Writable<Node | null>>('selectedNode');
	const selectedEdge = getContext<Writable<Edge | null>>('selectedEdge');

	let expanded = $state(false);

	function setExpanded(value: boolean) {
		expanded = value;
		// Sync to global store so BaseTopologyViewer auto-fits viewport
		optionsPanelExpanded.set(value);
	}

	// A selection, or the search shortcut, opens the panel.
	$effect(() => {
		if ($selectedNode || $selectedEdge || $searchOpen) setExpanded(true);
	});

	let inspecting = $derived(!!($selectedNode || $selectedEdge));
	// As in the app's Search tab: the search shows with nothing selected, and above the inspector of
	// a result it picked. A selection on the canvas, or the search's open-in-inspector button, ends
	// the search and leaves the inspector on its own.
	let showingSearch = $derived(!inspecting || $searchOpen);
	// Under the search, the picked result's inspector takes part of the height, leaving the list room;
	// its open-in-inspector button gives it the whole panel.
</script>

<!-- The share's panel, floating over its canvas: the search, as the app's Search tab draws it, and
     the inspector of what is selected. -->
<div
	class="topology-options absolute top-4 left-4 z-10 duration-300 {expanded ? 'w-80' : 'w-auto'}"
>
	<div class="card p-0 shadow-lg">
		{#if expanded}
			<div class="flex items-start gap-1 p-3 {showingSearch ? '' : 'pb-0'}">
				<!-- The list fills up to half the window, leaving room for a picked result's inspector. -->
				<div class="flex max-h-[50vh] min-w-0 flex-1 flex-col">
					{#if showingSearch}
						<TopologySearch />
					{/if}
				</div>
				<button
					class="btn-icon h-[38px] shrink-0 px-1"
					onclick={() => setExpanded(false)}
					aria-label={topology_collapsePanel()}
					data-tooltip={topology_collapsePanel()}
					use:tooltip
				>
					<ChevronLeft class="h-4 w-4 text-secondary" />
				</button>
			</div>

			{#if inspecting}
				<div
					class="flex flex-col rounded-b-xl {showingSearch
						? 'border-t border-(--color-border) bg-(--color-topology-bg)'
						: ''}"
					style="max-height: {showingSearch
						? '45vh'
						: `calc(100vh - ${showMinimap ? MINIMAP_FITVIEW_BOTTOM_PX + 20 : 180}px)`};"
				>
					{#if showingSearch}
						<div class="shrink-0 px-3 pt-3"><OpenInInspectorButton /></div>
					{/if}
					<div class="min-h-0 flex-1 overflow-y-auto p-3 pt-0" use:scrollFade={SEARCH_PANE_FADE}>
						{#if $selectedNode}
							{#key $selectedNode.id}
								<InspectorNode node={$selectedNode} />
							{/key}
						{:else if $selectedEdge}
							{#key $selectedEdge.id}
								<InspectorEdge edge={$selectedEdge} />
							{/key}
						{/if}
					</div>
				</div>
			{/if}
		{:else}
			<button
				class="btn-icon rounded-2xl p-3"
				onclick={() => setExpanded(true)}
				aria-label={topology_expandPanel()}
				data-tooltip={topology_expandPanel()}
				use:tooltip
			>
				<ChevronRight class="h-5 w-5 text-secondary" />
			</button>
		{/if}
	</div>
</div>

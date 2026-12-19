<script lang="ts">
	import { SvelteFlowProvider, type Node, type Edge } from '@xyflow/svelte';
	import BaseTopologyViewer from '#lib/features/topology/components/visualization/BaseTopologyViewer.svelte';
	import ShortcutsHelpOverlay from '#lib/features/topology/components/visualization/ShortcutsHelpOverlay.svelte';
	import TopologyBar from '#lib/features/topology/components/TopologyBar.svelte';
	import TopologyOptionsPanel from '#lib/features/topology/components/panel/TopologyOptionsPanel.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { setContext, onMount } from 'svelte';
	import { writable } from 'svelte/store';
	import ExportButton from '#lib/features/topology/components/ExportButton.svelte';
	import ExportModal from '#lib/features/topology/components/ExportModal.svelte';
	import { Share2, ExternalLink } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { shares_openInFullView } from '#lib/paraglide/messages.js';
	import { resolve } from '$app/paths';
	import type { ExportFeatures } from '../types/base';
	import {
		hydrateStoresFromTopology,
		activeView,
		optionsPanelExpanded,
		topologyReadOnly,
		type TopologyView
	} from '#lib/features/topology/queries.ts';
	import { openSearch } from '#lib/features/topology/interactions.ts';
	import { provideTopologySearcher } from '#lib/features/topology/search.ts';
	import { shareTopologySearcher } from '../queries';
	import { createTopologyKeydownHandler } from '#lib/features/topology/keyboard.ts';
	import { views } from '#lib/shared/stores/metadata.ts';
	import type { SimpleOption } from '#lib/shared/components/forms/selection/display/SimpleOptionDisplay.ts';
	import {
		provideShareEdgeColoring,
		type EdgeColoring
	} from '#lib/features/topology/edge-speed.ts';

	export let shareId: string | undefined = undefined;
	export let topology: RenderableTopology;
	export let showControls: boolean = true;
	export let showInspectPanel: boolean = true;
	export let showExport: boolean = false;
	export let isEmbed: boolean = false;
	export let shareName: string = '';
	export let showMinimap: boolean = false;
	/** The share's own link colouring, ahead of the topology's stored choice. */
	export let edgeColoring: EdgeColoring | null = null;
	export let exportFeatures: ExportFeatures | undefined = undefined;
	export let enabledViews: string[] = [];
	export let currentView: string = 'L3Logical';
	export let onViewChange: (view: string) => void = () => {};
	export let viewLoading: boolean = false;

	let isExportModalOpen = false;
	let shortcutsHelpOpen = false;
	let baseViewer: BaseTopologyViewer | null = null;
	let controlsSlot: HTMLElement | null = null;

	// The app's top bar, with what a share offers: its enabled views (a picker only for more than
	// one), its name, the canvas controls it turns on, and export or, in an embed, the full view.
	$: viewOptions =
		enabledViews.length > 1
			? enabledViews.map((viewId): SimpleOption => ({
					value: viewId,
					label: views.getName(viewId) ?? viewId,
					icon: views.getIconComponent(viewId),
					description: views.getDescription(viewId) ?? undefined
				}))
			: [];
	$: hasActions = showExport || (isEmbed && !!shareId);
	$: showBar = !!shareName || viewOptions.length > 0 || showControls || hasActions;

	// The pane, docked as in the app, starts open with its search: localStorage state from the app
	// doesn't carry into a share or an embed.
	optionsPanelExpanded.set(showInspectPanel);

	// Drive the active view from the explicit `currentView` prop (ShareView owns
	// it and refetches per view) — the view is no longer persisted on the row.
	// Set it before hydrating so local options are keyed to the right view.
	activeView.set(currentView as TopologyView);
	hydrateStoresFromTopology(topology, true, true);

	// Shares/embeds are view-only — drive the single read-only signal so the
	// shared inspectors (descriptions/tags) and multi-select are gated the same
	// way snapshots are. Reset on unmount so navigating back to the app is clean.
	onMount(() => {
		topologyReadOnly.set(true);
		return () => topologyReadOnly.set(false);
	});

	// Create a context store for the topology so child components (inspectors) can access it
	const topologyContext = writable<RenderableTopology>(topology);
	setContext('topology', topologyContext);
	// Tags in the inspectors are shown, not edited.
	setContext('staticTags', true);
	provideShareEdgeColoring(edgeColoring);
	if (shareId) provideTopologySearcher(shareTopologySearcher(shareId, isEmbed));

	// Create local stores for selected node/edge (instead of using global store).
	// BaseTopologyViewer and the pane resolve these via getContext as their selection source.
	const selectedNodeStore = writable<Node | null>(null);
	const selectedEdgeStore = writable<Edge | null>(null);
	const selectedNodesStore = writable<Node[]>([]);
	setContext('selectedNode', selectedNodeStore);
	setContext('selectedEdge', selectedEdgeStore);
	setContext('selectedNodes', selectedNodesStore);

	// Keep context in sync with prop and re-hydrate on topology change (view switch)
	$: {
		activeView.set(currentView as TopologyView);
		topologyContext.set(topology);
		hydrateStoresFromTopology(topology, true, true);
	}

	// Keyboard shortcuts — same shared handler, no edit-only callbacks
	const handleKeydown = createTopologyKeydownHandler({
		canSearch: () => showInspectPanel,
		getBaseViewer: () => baseViewer,
		getShortcutsHelpOpen: () => shortcutsHelpOpen,
		setShortcutsHelpOpen: (open) => (shortcutsHelpOpen = open),
		selectionStores: {
			selectedNode: selectedNodeStore,
			selectedEdge: selectedEdgeStore,
			selectedNodes: selectedNodesStore
		}
	});
</script>

<svelte:window on:keydown={handleKeydown} />

<!-- The app's topology frame: its top bar, its options pane docked at the canvas's left edge (with
     only the Search tab, and only when the share shows its inspector), and the canvas filling the
     rest, without a card. -->
<SvelteFlowProvider>
	<div class="flex h-full w-full flex-col">
		{#if showBar}
			<TopologyBar
				{viewOptions}
				selectedView={currentView}
				{onViewChange}
				viewDisabled={viewLoading}
				bind:controlsSlot
				actions={hasActions ? shareActions : undefined}
			>
				{#snippet pickers()}
					{#if shareName}
						<div class="flex h-[38px] min-w-0 items-center gap-2">
							<Share2 class="h-5 w-5 shrink-0 text-info" />
							<h1 class="truncate font-semibold text-primary">{shareName}</h1>
						</div>
						<div class="card-divider-v h-[38px]"></div>
					{/if}
				{/snippet}
			</TopologyBar>
		{/if}

		{#snippet shareActions()}
			{#if showExport}
				<ExportButton onclick={() => (isExportModalOpen = true)} />
			{/if}
			{#if isEmbed && shareId}
				<a
					href={resolve('/share/[id]', { id: shareId })}
					target="_blank"
					rel="noopener noreferrer"
					class="btn-secondary toolbar-control"
					aria-label={shares_openInFullView()}
					use:tooltip
					data-tooltip={shares_openInFullView()}
				>
					<ExternalLink class="h-5 w-5" />
				</a>
			{/if}
		{/snippet}

		<div class="flex min-h-0 flex-1">
			{#if showInspectPanel}
				<TopologyOptionsPanel {topology} isReadOnly shownTabs={['search']} {showMinimap} />
			{/if}

			<div class="relative min-h-0 min-w-0 flex-1">
				<a
					href="https://scanopy.net?utm_source={isEmbed
						? 'embed'
						: 'share'}&utm_medium=referral&utm_campaign=created_with"
					target="_blank"
					rel="noopener noreferrer"
					class="branding-badge"
				>
					<img src="/logos/scanopy-logo.png" alt="Scanopy" class="h-4 w-4" />
					<span>Powered by Scanopy</span>
				</a>

				<!-- Without the pane, the minimap floats on the canvas, as it has nowhere else to go. -->
				<BaseTopologyViewer
					bind:this={baseViewer}
					{topology}
					readonly={true}
					{showControls}
					{isEmbed}
					docked
					hideAttribution={true}
					showBranding={false}
					showMinimap={showMinimap && !showInspectPanel}
					sidebarCollapsed={true}
					controlsTarget={showBar ? controlsSlot : null}
					onOpenShortcuts={() => (shortcutsHelpOpen = true)}
					onOpenSearch={showInspectPanel ? openSearch : null}
				/>
				<ShortcutsHelpOverlay bind:isOpen={shortcutsHelpOpen} readonly={true} />
			</div>
		</div>
	</div>

	{#if showExport}
		<ExportModal
			topologyId={topology.id}
			{topology}
			topologyName={topology.name}
			bind:isOpen={isExportModalOpen}
			isShareView={true}
			{exportFeatures}
		/>
	{/if}
</SvelteFlowProvider>

<style>
	.branding-badge {
		position: absolute;
		right: 10px;
		bottom: 10px;
		z-index: 5;
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--color-text-muted);
		font-size: 12px;
		text-decoration: none;
		transition: color 0.2s;
	}

	.branding-badge:hover {
		color: var(--color-text-secondary);
	}
</style>

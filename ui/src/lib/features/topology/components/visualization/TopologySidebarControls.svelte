<script lang="ts">
	import { Panel, useSvelteFlow } from '@xyflow/svelte';
	import {
		Keyboard,
		Expand,
		Shrink,
		Pencil,
		ZoomIn,
		ZoomOut,
		Maximize,
		Search
	} from '@lucide/svelte';
	import {
		topology_shortcutsTitle,
		topology_editModeTooltip,
		topology_viewModeTooltip,
		topology_zoomIn,
		topology_zoomOut,
		topology_shortcutFitView,
		topology_shortcutSearch,
		common_collapse,
		common_edit,
		common_expand,
		common_search,
		common_shortcuts
	} from '#lib/paraglide/messages.js';
	import TopologySidebarButton from './TopologySidebarButton.svelte';
	import { shortcutLabel } from '#lib/shared/utils/shortcuts.ts';
	import KbdKey from '#lib/shared/components/feedback/KbdKey.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';

	let {
		editMode = false,
		onToggleEditMode = null,
		onOpenShortcuts = null,
		onOpenSearch = null,
		sidebarCollapsed = false,
		onStepExpand,
		onStepCollapse,
		onFitView,
		expandDisabled,
		collapseDisabled,
		collapseLevel,
		collapseLevelTooltipExpand,
		collapseLevelTooltipCollapse,
		target = null
	}: {
		editMode?: boolean;
		onToggleEditMode?: (() => void) | null;
		onOpenShortcuts?: (() => void) | null;
		onOpenSearch?: (() => void) | null;
		sidebarCollapsed?: boolean;
		onStepExpand: () => void;
		onStepCollapse: () => void;
		onFitView: () => void;
		expandDisabled: boolean;
		collapseDisabled: boolean;
		collapseLevel: number;
		collapseLevelTooltipExpand: string;
		collapseLevelTooltipCollapse: string;
		/** The app's top bar: the controls render there as a row instead of on the canvas. */
		target?: HTMLElement | null;
	} = $props();

	const { zoomIn, zoomOut } = useSvelteFlow();
	const findShortcut = shortcutLabel('F');

	/** Moves the row into the top bar's slot, and out again when the viewer goes. */
	function moveInto(node: HTMLElement, slot: HTMLElement) {
		slot.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

{#snippet barButton(
	onclick: () => void,
	title: string,
	Icon: typeof Expand,
	shortcut?: string,
	disabled = false
)}
	<button
		type="button"
		class="btn-secondary toolbar-control gap-1.5 px-2.5"
		{onclick}
		{disabled}
		aria-label={title}
		data-tooltip={shortcut ? `${title} (${shortcut})` : title}
		use:tooltip
	>
		<Icon class="h-4 w-4 shrink-0" />
		{#if shortcut}
			<!-- The key shows on a wide bar; on a narrow one it is in the tooltip. -->
			<KbdKey key={shortcut} size="sm" class="shrink-0 shadow-none! max-2xl:hidden" />
		{/if}
	</button>
{/snippet}

{#if target}
	<!-- In the app's top bar (`target`): one row of toolbar buttons, the label in each tooltip. The
	     Search button stays out: the options pane's Search tab sits right below it. -->
	<div class="flex items-center gap-3" use:moveInto={target}>
		{#if onToggleEditMode}
			{@render barButton(
				onToggleEditMode,
				editMode ? topology_editModeTooltip() : topology_viewModeTooltip(),
				Pencil,
				'E'
			)}
		{/if}
		<div class="flex items-center gap-1.5">
			{@render barButton(onStepExpand, collapseLevelTooltipExpand, Expand, ']', expandDisabled)}
			<span class="w-4 text-center text-xs font-semibold text-tertiary tabular-nums">
				{collapseLevel}
			</span>
			{@render barButton(
				onStepCollapse,
				collapseLevelTooltipCollapse,
				Shrink,
				'[',
				collapseDisabled
			)}
		</div>
		{#if onOpenShortcuts}
			{@render barButton(onOpenShortcuts, topology_shortcutsTitle(), Keyboard, '?')}
		{/if}
		<div class="flex items-center gap-1.5">
			{@render barButton(onFitView, topology_shortcutFitView(), Maximize, 'F')}
			{@render barButton(() => zoomIn(), topology_zoomIn(), ZoomIn)}
			{@render barButton(() => zoomOut(), topology_zoomOut(), ZoomOut)}
		</div>
	</div>
{:else}
	<Panel position="top-right" class="m-[10px]! flex! flex-col! items-end! gap-2! p-0!">
		{#if onToggleEditMode}
			<TopologySidebarButton
				onclick={onToggleEditMode}
				title={editMode ? topology_editModeTooltip() : topology_viewModeTooltip()}
				label={common_edit()}
				shortcut="E"
				active={editMode}
				collapsed={sidebarCollapsed}
			>
				{#snippet icon()}
					<Pencil class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		{/if}

		<!-- Collapse/Expand group -->
		<div class="flex flex-col shadow-lg!">
			<TopologySidebarButton
				onclick={onStepExpand}
				title={collapseLevelTooltipExpand}
				label={common_expand()}
				shortcut="]"
				disabled={expandDisabled}
				collapsed={sidebarCollapsed}
				grouped="top"
			>
				{#snippet icon()}
					<Expand class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
			<div
				class="flex items-center justify-center border-x border-gray-300 bg-gray-50 text-xs font-semibold text-gray-500 dark:border-gray-600 dark:bg-gray-700 dark:text-gray-400"
				style="padding: 2px 0; width: 58px;"
			>
				{collapseLevel}
			</div>
			<TopologySidebarButton
				onclick={onStepCollapse}
				title={collapseLevelTooltipCollapse}
				label={common_collapse()}
				shortcut="["
				disabled={collapseDisabled}
				collapsed={sidebarCollapsed}
				grouped="bottom"
			>
				{#snippet icon()}
					<Shrink class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		</div>

		{#if onOpenShortcuts}
			<TopologySidebarButton
				onclick={onOpenShortcuts}
				title={topology_shortcutsTitle()}
				label={common_shortcuts()}
				shortcut="?"
				collapsed={sidebarCollapsed}
			>
				{#snippet icon()}
					<Keyboard class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		{/if}

		{#if onOpenSearch}
			<TopologySidebarButton
				onclick={onOpenSearch}
				title={topology_shortcutSearch()}
				label={common_search()}
				shortcut={findShortcut}
				collapsed={sidebarCollapsed}
			>
				{#snippet icon()}
					<Search class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		{/if}

		<!-- Fit view + Zoom group -->
		<div class="flex flex-col shadow-lg!">
			<TopologySidebarButton
				onclick={onFitView}
				title={topology_shortcutFitView()}
				label={topology_shortcutFitView()}
				shortcut="F"
				collapsed={sidebarCollapsed}
				grouped="top"
			>
				{#snippet icon()}
					<Maximize class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
			<TopologySidebarButton
				onclick={() => zoomIn()}
				title={topology_zoomIn()}
				label={topology_zoomIn()}
				reserveShortcutWidth={true}
				collapsed={sidebarCollapsed}
				grouped="middle"
			>
				{#snippet icon()}
					<ZoomIn class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
			<TopologySidebarButton
				onclick={() => zoomOut()}
				title={topology_zoomOut()}
				label={topology_zoomOut()}
				reserveShortcutWidth={true}
				collapsed={sidebarCollapsed}
				grouped="bottom"
			>
				{#snippet icon()}
					<ZoomOut class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		</div>
	</Panel>
{/if}

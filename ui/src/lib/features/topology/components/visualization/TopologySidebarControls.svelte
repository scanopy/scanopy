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
		Search,
		SearchAlert
	} from '@lucide/svelte';
	import {
		topology_shortcutsTitle,
		topology_editModeTooltip,
		topology_viewModeTooltip,
		topology_zoomIn,
		topology_zoomOut,
		topology_shortcutFitView,
		topology_shortcutSearch,
		topology_detailSimplified,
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
	import { moveInto } from '#lib/shared/actions/move-into.ts';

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
		onZoomToDetail = null,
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
		/** Shown while detail is simplified: zoom in until it shows. */
		onZoomToDetail?: (() => void) | null;
		/** The app's top bar: the controls render there as a row instead of on the canvas. */
		target?: HTMLElement | null;
	} = $props();

	const { zoomIn, zoomOut } = useSvelteFlow();
	const findShortcut = shortcutLabel('F');
</script>

{#snippet barButton(
	onclick: () => void,
	title: string,
	Icon: typeof Expand,
	shortcut?: string,
	disabled = false,
	join = ''
)}
	<button
		type="button"
		class="btn-secondary toolbar-control shrink-0 gap-1.5 px-2.5 {join}"
		{onclick}
		{disabled}
		aria-label={title}
		data-tooltip={shortcut ? `${title} (${shortcut})` : title}
		use:tooltip
	>
		<Icon class="h-4 w-4 shrink-0" />
		{#if shortcut}
			<KbdKey key={shortcut} size="sm" class="shrink-0 shadow-none!" />
		{/if}
	</button>
{/snippet}

{#if target}
	<!-- In the app's top bar (`target`): one row of toolbar buttons with their keys, the label in each
	     tooltip. Search stays out (the pane's Search tab sits below it), and so does zoom, which has
	     no key and which the wheel and trackpad do. While detail is simplified, a zoom to detail
	     leads the row. -->
	<div class="flex items-center gap-3" use:moveInto={target}>
		{#if onZoomToDetail}
			{@render barButton(onZoomToDetail, topology_detailSimplified(), SearchAlert)}
		{/if}
		{#if onToggleEditMode}
			{@render barButton(
				onToggleEditMode,
				editMode ? topology_editModeTooltip() : topology_viewModeTooltip(),
				Pencil,
				'E'
			)}
		{/if}
		<!-- One segmented control: expand, the level it steps, collapse. The border is the group's, so a
		     disabled end fades its icon, not the outline. -->
		<div
			class="flex items-stretch overflow-hidden rounded-md border border-gray-300 dark:border-gray-700"
		>
			{@render barButton(
				onStepExpand,
				collapseLevelTooltipExpand,
				Expand,
				']',
				expandDisabled,
				'h-[36px] rounded-none border-0'
			)}
			<span
				class="flex min-w-8 items-center justify-center border-x border-gray-300 px-2 text-xs font-semibold text-secondary tabular-nums dark:border-gray-700"
			>
				{collapseLevel}
			</span>
			{@render barButton(
				onStepCollapse,
				collapseLevelTooltipCollapse,
				Shrink,
				'[',
				collapseDisabled,
				'h-[36px] rounded-none border-0'
			)}
		</div>
		{#if onOpenShortcuts}
			{@render barButton(onOpenShortcuts, topology_shortcutsTitle(), Keyboard, '?')}
		{/if}
		{@render barButton(onFitView, topology_shortcutFitView(), Maximize, 'F')}
	</div>
{:else}
	<Panel position="top-right" class="m-[10px]! flex! flex-col! items-end! gap-2! p-0!">
		{#if onZoomToDetail}
			<TopologySidebarButton
				onclick={onZoomToDetail}
				title={topology_detailSimplified()}
				label={topology_zoomIn()}
				collapsed={sidebarCollapsed}
			>
				{#snippet icon()}
					<SearchAlert class="h-4 w-4" />
				{/snippet}
			</TopologySidebarButton>
		{/if}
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

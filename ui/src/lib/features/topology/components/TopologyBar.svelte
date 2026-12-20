<!--
	The topology's top bar, the same in the app and the share viewer. On the sidebar's rhythm: its
	38px controls sit 16px down, level with the sidebar's logo row, and it ends where the sidebar's
	search begins, so the pane's tabs below line up with the search box. Over the pane, as wide as it:
	the view, which the pane applies to. Over the canvas: what is drawn (`pickers`: the app's site and
	snapshot, then a running scan and what asks for a click), the viewer's own such notices
	(`noticesSlot`), the canvas controls centered in the space left (the viewer moves them into
	`controlsSlot`), then the topology's actions (`actions`: a share's name heads its own) at the
	right end. One rule runs under the
	whole bar and none between its halves, so the view picker reads as part of the bar.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import {
		SimpleOptionDisplay,
		type SimpleOption
	} from '#lib/shared/components/forms/selection/display/SimpleOptionDisplay.ts';
	import { OPTIONS_PANEL_WIDTH_PX } from '../queries';
	import { views } from '#lib/shared/stores/metadata.ts';

	let {
		viewIds,
		selectedView,
		onViewChange,
		viewDisabled = false,
		viewSwitcherEl = $bindable(),
		controlsSlot = $bindable(null),
		noticesSlot = $bindable(null),
		lead,
		pickers,
		actions
	}: {
		/** The views to pick from: the app's, or a share's enabled ones. None hides the picker. */
		viewIds: string[];
		selectedView: string;
		onViewChange: (view: string) => void;
		viewDisabled?: boolean;
		viewSwitcherEl?: HTMLElement | null;
		controlsSlot?: HTMLElement | null;
		/** Where the viewer puts what asks for a click (simplified detail), after the pickers. */
		noticesSlot?: HTMLElement | null;
		/** The first picker, over the pane (the app's site); the view picker then follows it. */
		lead?: Snippet;
		pickers?: Snippet;
		actions?: Snippet;
	} = $props();

	// One set of options for the app and a share: name, description, icon and its color.
	let viewOptions = $derived(
		viewIds.map((id): SimpleOption => ({
			value: id,
			label: views.getName(id) ?? id,
			description: views.getDescription(id) ?? undefined,
			icon: views.getIconComponent(id),
			iconColor: views.getColorHelper(id).icon
		}))
	);
	let showViewPicker = $derived(viewOptions.length > 0);
</script>

<div class="flex h-[70px] shrink-0 border-b border-(--color-border) bg-(--color-bg-sidebar)">
	{#snippet viewPicker()}
		<div bind:this={viewSwitcherEl} class="min-w-0 flex-1">
			<RichSelect
				label=""
				toolbar
				selectedValue={selectedView}
				displayComponent={SimpleOptionDisplay}
				onSelect={onViewChange}
				options={viewOptions}
				disabled={viewDisabled}
				minWidth="14rem"
			/>
		</div>
	{/snippet}

	<!-- A share with no site picker: the view over the pane, as wide as it. The app's site and view
	     pickers sit side by side at the start of the row below, each as wide as its options. -->
	{#if !lead && showViewPicker}
		<div class="flex shrink-0 items-start px-3 pt-4" style="width: {OPTIONS_PANEL_WIDTH_PX}px">
			{@render viewPicker()}
		</div>
	{/if}

	<!-- Over the canvas, three groups: what is drawn, the canvas controls centered in the space
	     between, and the topology's actions. Space alone sets them apart. Next to the view picker, it adds no inset of its own, so the gap between
	     the view picker and the next control is the bar's 12px, like every other gap. -->
	<div
		class="flex min-w-0 flex-1 items-start gap-3 pt-4 {!lead && showViewPicker ? 'pr-3' : 'px-3'}"
	>
		{#if lead}
			<div class="flex shrink-0">{@render lead()}</div>
			{#if showViewPicker}
				<div class="flex w-56 shrink-0">{@render viewPicker()}</div>
			{/if}
		{/if}
		{#if pickers}
			{@render pickers()}
		{/if}
		<div bind:this={noticesSlot} class="flex shrink-0 gap-3 empty:hidden"></div>
		<!-- The canvas controls: expand and collapse, shortcuts, fit -->
		<div class="flex min-w-0 flex-1 justify-center">
			<div bind:this={controlsSlot} class="flex shrink-0"></div>
		</div>
		{#if actions}
			{@render actions()}
		{/if}
	</div>
</div>

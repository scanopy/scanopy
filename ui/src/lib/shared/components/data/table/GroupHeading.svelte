<script lang="ts">
	import { ChevronDown, ChevronRight } from '@lucide/svelte';
	import Tag from '../Tag.svelte';
	import EntityTag from '../EntityTag.svelte';
	import type { CardFieldItem, GroupSlice } from '../types';
	import { common_groupTotalShowing } from '#lib/paraglide/messages.js';

	/**
	 * A group's heading: a button that collapses or expands the group, with its name and its row
	 * count, or the slice of a paged group's total this page shows. A group whose value the column
	 * draws as a chip shows that chip in place of the name, so the heading reads as its rows do.
	 */
	let {
		name,
		tag = null,
		count,
		range = null,
		collapsed,
		onToggle
	}: {
		name: string;
		tag?: CardFieldItem | null;
		/** Rows in the group, shown when there is no `range`. */
		count: number;
		range?: GroupSlice | null;
		collapsed: boolean;
		onToggle: () => void;
	} = $props();
</script>

<button
	type="button"
	onclick={onToggle}
	aria-expanded={!collapsed}
	class="pin-content flex w-max items-center gap-2 text-sm font-semibold text-primary"
>
	{#if collapsed}
		<ChevronRight class="h-4 w-4" aria-hidden="true" />
	{:else}
		<ChevronDown class="h-4 w-4" aria-hidden="true" />
	{/if}
	{#if tag?.entityRef}
		<!-- The entity's chip, with its tooltip. The heading's click collapses the group, so the chip
		     doesn't navigate. -->
		<EntityTag
			entityRef={tag.entityRef}
			icon={tag.icon}
			color={tag.color}
			label={tag.label}
			disableNavigate
		/>
	{:else if tag}
		<Tag icon={tag.icon} color={tag.color} label={tag.label} title={tag.title} />
	{:else}
		<span>{name}</span>
	{/if}
	<span class="text-xs font-normal text-tertiary">
		{#if range}
			{common_groupTotalShowing({
				total: range.total,
				start: range.start,
				end: range.end
			})}
		{:else}
			({count})
		{/if}
	</span>
</button>

<script lang="ts">
	import { ChevronDown, ChevronRight } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	/** A title with a caret that shows and hides what follows it, without a card. */
	let {
		title,
		expanded = $bindable(false),
		children
	}: { title: string; expanded?: boolean; children: Snippet } = $props();
</script>

<div>
	<button
		type="button"
		class="flex items-center gap-1 text-left text-xs font-medium text-secondary hover:text-primary phone:min-h-11"
		onclick={() => (expanded = !expanded)}
		aria-expanded={expanded}
	>
		{#if expanded}
			<ChevronDown class="h-3.5 w-3.5 shrink-0" />
		{:else}
			<ChevronRight class="h-3.5 w-3.5 shrink-0" />
		{/if}
		{title}
	</button>

	{#if expanded}
		<div class="mt-2 space-y-3">
			{@render children()}
		</div>
	{/if}
</div>

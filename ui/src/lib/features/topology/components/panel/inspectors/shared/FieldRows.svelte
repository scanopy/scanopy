<script lang="ts">
	import type { Snippet } from 'svelte';

	/**
	 * Label/value rows (`InfoRow`) about the entity drawn above them: a line down the left joins
	 * them to it, and the rows alternate color. Every group of field rows in the inspector is one.
	 */
	let { children }: { children: Snippet } = $props();
</script>

<div class="ml-1 border-l border-(--color-border) pl-3.5">
	<div class="striped-rows [&>*]:py-1">
		{@render children()}
	</div>
</div>

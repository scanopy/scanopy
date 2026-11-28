<script lang="ts">
	import type { Snippet } from 'svelte';
	import { getContext } from 'svelte';
	import { UNDER_ENTITY_ICON } from './selection-layout';

	/**
	 * Label/value rows (`InfoRow`) about the entity drawn above them: a line down the left joins
	 * them to it, and the rows alternate color. Every group of field rows in the inspector is one.
	 * Under an entity's row (inside `SelectionBlock`) the line drops from the centre of its icon and
	 * the labels line up with its name.
	 */
	let { children }: { children: Snippet } = $props();

	const underIcon = getContext<boolean>(UNDER_ENTITY_ICON) ?? false;
</script>

<div
	class="border-l border-(--color-border) {underIcon ? 'ml-[13.5px] pl-[25.5px]' : 'ml-1 pl-3.5'}"
>
	<div class="striped-rows [&>*]:py-1">
		{@render children()}
	</div>
</div>

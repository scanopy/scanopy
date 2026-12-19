<!--
	Heads the inspector, in the app's pane and the share viewer's panel. The inspector is one view at
	two sizes: under a search, at part of the height, for the result the search picked (`partial`);
	on its own, at full height, for a selection on the canvas or a result opened from the search.
	Partial, it carries the button that opens it on its own, which ends the search. Both sizes carry
	the close button (`onClose`).
-->
<script lang="ts">
	import { Maximize2, X } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { clearSearch } from '../../../../interactions';
	import { common_close, topology_openInInspector } from '#lib/paraglide/messages.js';

	let { partial, onClose }: { partial: boolean; onClose: () => void } = $props();
</script>

<div class="-mt-1 mb-1 flex justify-end gap-0.5">
	{#if partial}
		<button
			class="btn-icon p-0.5"
			onclick={clearSearch}
			aria-label={topology_openInInspector()}
			data-tooltip={topology_openInInspector()}
			use:tooltip
		>
			<Maximize2 class="h-4 w-4" />
		</button>
	{/if}
	<button
		class="btn-icon p-0.5"
		onclick={onClose}
		aria-label={common_close()}
		data-tooltip={common_close()}
		use:tooltip
	>
		<X class="h-4 w-4" />
	</button>
</div>

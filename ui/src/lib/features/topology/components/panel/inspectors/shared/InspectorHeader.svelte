<!--
	Heads the inspector, in the app's pane and the share viewer's panel. The inspector is one view at
	two sizes: under a search, at part of the height, for the result the search picked;
	on its own, at full height, for a selection on the canvas or a result opened from the search.
	Partial, it carries the button that opens it to full height (`onMaximize`), with the search kept
	behind it; opened that way, the button that brings the results back beside it (`onMinimize`). Both sizes carry the close button (`onClose`).
-->
<script lang="ts">
	import { Maximize2, Minimize2, X } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import {
		common_close,
		topology_openInInspector,
		topology_showWithResults
	} from '#lib/paraglide/messages.js';

	let {
		onMaximize,
		onMinimize,
		onClose
	}: { onMaximize?: () => void; onMinimize?: () => void; onClose: () => void } = $props();
</script>

<!-- A title bar: the panel's own controls, smaller than an entity's and set apart from the
     content by its own surface and rule; the content scrolls off at its lower edge. The close
     icon sits 7px from the top and from the right. -->
<div
	class="flex h-7 shrink-0 items-center justify-end gap-0.5 border-b border-(--color-border) bg-(--color-bg-sidebar) px-[5px]"
>
	{#if onMaximize}
		<button
			class="btn-icon p-0.5"
			onclick={onMaximize}
			aria-label={topology_openInInspector()}
			data-tooltip={topology_openInInspector()}
			use:tooltip
		>
			<Maximize2 class="h-3.5 w-3.5" />
		</button>
	{/if}
	{#if onMinimize}
		<button
			class="btn-icon p-0.5"
			onclick={onMinimize}
			aria-label={topology_showWithResults()}
			data-tooltip={topology_showWithResults()}
			use:tooltip
		>
			<Minimize2 class="h-3.5 w-3.5" />
		</button>
	{/if}
	<button
		class="btn-icon p-0.5"
		onclick={onClose}
		aria-label={common_close()}
		data-tooltip={common_close()}
		use:tooltip
	>
		<X class="h-3.5 w-3.5" />
	</button>
</div>

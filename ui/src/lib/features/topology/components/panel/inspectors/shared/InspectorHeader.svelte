<!--
	Heads the inspector, in the app's pane and the share viewer's panel. The inspector is one view at
	two sizes: under a search, at part of the height, for the result the search picked;
	on its own, at full height, for a selection on the canvas or a result opened from the search.
	Partial, it carries the button that opens it to full height (`onMaximize`), with the search kept
	behind it; opened that way, the button that brings the results back beside it (`onMinimize`). Both sizes carry the close button (`onClose`), and after a
	Go to, Back at the left (`onBack`), to what it showed before.
-->
<script lang="ts">
	import { ArrowLeft, Maximize2, Minimize2, X } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import {
		common_back,
		common_close,
		common_maximize,
		topology_showSearchResults
	} from '#lib/paraglide/messages.js';

	let {
		onBack,
		onMaximize,
		onMinimize,
		onClose
	}: {
		onBack?: () => void;
		onMaximize?: () => void;
		onMinimize?: () => void;
		onClose: () => void;
	} = $props();
</script>

<!-- A title bar: the panel's own controls, smaller than an entity's and set apart from the
     content by a faint rule, on the sheet's own surface; the content scrolls off at its lower edge. The close
     icon sits 7px from the top and from the right. -->
<div class="flex h-7 shrink-0 items-center gap-0.5 border-b border-(--color-border)/40 px-[5px]">
	{#if onBack}
		<button
			class="btn-icon p-0.5"
			onclick={onBack}
			aria-label={common_back()}
			data-tooltip={common_back()}
			use:tooltip
		>
			<ArrowLeft class="h-3.5 w-3.5" />
		</button>
	{/if}
	<span class="flex-1"></span>
	{#if onMaximize}
		<button
			class="btn-icon p-0.5"
			onclick={onMaximize}
			aria-label={common_maximize()}
			data-tooltip={common_maximize()}
			use:tooltip
		>
			<Maximize2 class="h-3.5 w-3.5" />
		</button>
	{/if}
	{#if onMinimize}
		<button
			class="btn-icon p-0.5"
			onclick={onMinimize}
			aria-label={topology_showSearchResults()}
			data-tooltip={topology_showSearchResults()}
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

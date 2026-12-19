<!--
	Heads the inspector a search result opens under the search's list, in the app's Search tab and the
	share viewer's panel: it ends the search and leaves the inspector on its own, as a selection on
	the canvas shows it.
-->
<script lang="ts">
	import { Maximize2 } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { clearSearch } from '../../../../interactions';
	import { topology_openInInspector } from '#lib/paraglide/messages.js';
</script>

<div class="-mt-1 mb-1 flex justify-end">
	<button
		class="btn-icon p-0.5"
		onclick={clearSearch}
		aria-label={topology_openInInspector()}
		data-tooltip={topology_openInInspector()}
		use:tooltip
	>
		<Maximize2 class="h-4 w-4" />
	</button>
</div>

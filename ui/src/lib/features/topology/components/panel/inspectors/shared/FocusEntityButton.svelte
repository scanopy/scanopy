<script lang="ts">
	import { useSvelteFlow } from '@xyflow/svelte';
	import { Crosshair } from '@lucide/svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { goToNodes, useSelectionStores } from '#lib/features/topology/selection.ts';
	import { entityNodeIds } from '#lib/features/topology/interactions.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { topology_goTo } from '#lib/paraglide/messages.js';

	/**
	 * Beside an entity the inspector names (a neighbor port, the root bridge, a service's host): a
	 * click moves the view onto the nodes standing for it in the view on screen, rings them and
	 * selects the first, so the inspector shows it and the map dims around it. The inspector's Back
	 * returns to what it showed before. Drawn only when the view draws the entity somewhere.
	 */
	let {
		entityId,
		name,
		topology
	}: { entityId: string; name: string; topology: RenderableTopology } = $props();

	const flow = useSvelteFlow();
	const selectionStores = useSelectionStores();

	let nodeIds = $derived(entityNodeIds(topology, entityId));
</script>

{#if nodeIds.length > 0}
	<button
		type="button"
		class="btn-icon p-1"
		onclick={() => goToNodes(flow, nodeIds, selectionStores)}
		aria-label={topology_goTo({ name })}
		data-tooltip={topology_goTo({ name })}
		use:tooltip
	>
		<Crosshair class="h-3.5 w-3.5" />
	</button>
{:else}
	<!-- Nothing drawn to go to: the button's space stays, so the tags beside it line up with those that
	     have one. -->
	<span class="p-1" aria-hidden="true"><span class="block h-3.5 w-3.5"></span></span>
{/if}

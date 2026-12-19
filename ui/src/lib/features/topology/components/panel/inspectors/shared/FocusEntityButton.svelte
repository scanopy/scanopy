<script lang="ts">
	import { useSvelteFlow } from '@xyflow/svelte';
	import { Crosshair } from '@lucide/svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { focusNodes } from '#lib/features/topology/viewport-fit.ts';
	import { entityFocusNodeIds } from '#lib/features/topology/interactions.ts';
	import { activeView } from '#lib/features/topology/queries.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { topology_goTo } from '#lib/paraglide/messages.js';

	/**
	 * Beside an entity the inspector names (a neighbor port, the root bridge, a service's host): a
	 * click moves the view onto the nodes standing for it in the view on screen and rings them, as
	 * the inspected entity's own Focus button does. The inspector stays on what it shows. Drawn only
	 * when the view draws the entity somewhere.
	 */
	let {
		entityType,
		entityId,
		name,
		topology
	}: { entityType: string; entityId: string; name: string; topology: RenderableTopology } =
		$props();

	const flow = useSvelteFlow();

	let nodeIds = $derived(entityFocusNodeIds(topology, $activeView, entityType, entityId));
</script>

{#if nodeIds.length > 0}
	<button
		type="button"
		class="btn-icon p-1"
		onclick={() => focusNodes(flow, nodeIds)}
		aria-label={topology_goTo({ name })}
		data-tooltip={topology_goTo({ name })}
		use:tooltip
	>
		<Crosshair class="h-3.5 w-3.5" />
	</button>
{/if}

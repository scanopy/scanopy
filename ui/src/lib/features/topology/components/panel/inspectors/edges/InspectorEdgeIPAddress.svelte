<script lang="ts">
	import type { Edge } from '@xyflow/svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { inspectorEditState } from '../shared/inspector-scope';
	import EdgeEnds from '../shared/EdgeEnds.svelte';

	/**
	 * Two addresses on one host. Its ends share their owner, so `EdgeEnds` draws the host once as a
	 * chip with both addresses branching from it, read-only: the edge is the selection.
	 */
	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
	let { edge, hostId }: { edge: Edge; hostId: string } = $props();
	/* eslint-enable @typescript-eslint/no-unused-vars */

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	const editStateOf = inspectorEditState();
	let editState = $derived(editStateOf());
</script>

{#if topology}
	<EdgeEnds {edge} {topology} {editState} />
{/if}

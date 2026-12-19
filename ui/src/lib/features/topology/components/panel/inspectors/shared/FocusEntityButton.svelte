<script lang="ts">
	import { useSvelteFlow } from '@xyflow/svelte';
	import { Crosshair } from '@lucide/svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { focusNodes } from '#lib/features/topology/viewport-fit.ts';
	import { selectNode, useSelectionStores } from '#lib/features/topology/selection.ts';
	import { topology_focusHost } from '#lib/paraglide/messages.js';

	/**
	 * A host named in the inspector as a button: a click moves the view to the host's card and
	 * selects it, as opening a search match does.
	 */
	let { hostId, name, topology }: { hostId: string; name: string; topology: RenderableTopology } =
		$props();

	const flow = useSvelteFlow();
	const stores = useSelectionStores();

	let nodeId = $derived(
		topology.nodes.find((n) => n.node_type === 'Container' && n.entity_id === hostId)?.id
	);

	// A host inside a collapsed container opens it first; the selection follows once it is drawn.
	function go() {
		const id = nodeId;
		if (!id) return;
		focusNodes(flow, [id], () => {
			const node = flow.getNode(id);
			if (node) selectNode(node, stores);
		});
	}
</script>

<button
	type="button"
	class="btn-secondary gap-1 rounded-sm px-1.5 py-0 text-xs font-medium"
	disabled={!nodeId}
	onclick={go}
	title={topology_focusHost({ host: name })}
>
	<Crosshair class="h-3 w-3" />
	{name}
</button>

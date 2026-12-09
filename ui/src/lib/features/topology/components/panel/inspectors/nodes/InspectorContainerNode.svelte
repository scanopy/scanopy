<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import { activeView, topologyReadOnly } from '#lib/features/topology/queries.ts';
	import type { TopologyNode, RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { resolveContainerNode } from '#lib/features/topology/resolvers.ts';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
	import { getInspectorConfig, getSectionComponent } from '../view-config';
	import { provideInspectorEditState } from '../shared/inspector-scope';
	import { selectionOf } from '../shared/entity-row';

	let { node }: { node: Node } = $props();

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let isReadonly = $derived(topo.isReadonly || $topologyReadOnly);
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	// The selected node's entity is the only one its sections let you edit.
	let editState = $derived({
		...getTopologyEditState(topology, false, isReadonly),
		selection: selectionOf(node, topology)
	});
	provideInspectorEditState(() => editState);

	// `node` turns null when the selection clears, before the panel unmounts this inspector.
	let containerCtx = $derived(
		topology && node ? resolveContainerNode(node.id, node.data as TopologyNode, topology) : null
	);

	// View-driven section config
	let config = $derived(getInspectorConfig($activeView));
	let sections = $derived(config.container_sections);
</script>

{#if topology && containerCtx}
	<div class="space-y-4">
		<!-- stripe-exempt: the panel sections -->
		{#each sections as section (section)}
			{@const SectionComponent = getSectionComponent(section)}
			<SectionComponent {node} {topology} {editState} containerContext={containerCtx} />
		{/each}
	</div>
{/if}

<script lang="ts">
	import type { Edge } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import HostRefChip from '../shared/HostRefChip.svelte';
	import BranchLines from '../shared/BranchLines.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';

	import type { components } from '#lib/api/schema';
	type TopologyView = components['schemas']['TopologyView'];

	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
	let {
		edge,
		hostId,
		view = 'L3Logical'
	}: {
		edge: Edge;
		hostId: string;
		view?: TopologyView;
	} = $props();
	/* eslint-enable @typescript-eslint/no-unused-vars */

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let isReadonly = $derived(topo.isReadonly || $topologyReadOnly);
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	// The edge is the selection; the host and its addresses are shown, not edited.
	let editState = $derived({
		...getTopologyEditState(topology, false, isReadonly),
		isEditable: false
	});

	let chipEl = $state<HTMLDivElement>();
	let chipGlyph = $derived(chipEl?.querySelector('svg') ?? chipEl ?? null);

	function row(
		type: EntityDiscriminants,
		entity: { id: string } & Record<string, unknown>,
		subject = false
	) {
		return entityRowContext(editState, topology, rowEntity(type, entity, topology), { subject });
	}

	let host = $derived(topology ? topology.hosts.find((h) => h.id == hostId) : null);

	let sourceInterface = $derived(topology?.ip_addresses.find((i) => i.id == edge.source));
	let targetInterface = $derived(topology?.ip_addresses.find((i) => i.id == edge.target));

	// Context for interface displays
	let interfaceContext = $derived({ subnets: topology?.subnets ?? [], compact: true });
</script>

<!-- Two addresses on one host: the host as a chip, each address branching from it. Nothing here is
     the selection (the edge is), so no row carries edit or tag controls. -->
{#if host}
	<div class="space-y-1.5">
		<div bind:this={chipEl}>
			<HostRefChip {host} />
		</div>
		<BranchLines anchor={chipGlyph}>
			{#if sourceInterface}
				<EntityDisplayWrapper
					context={{ ...interfaceContext, ...row('IPAddress', sourceInterface) }}
					item={sourceInterface}
					displayComponent={IPAddressDisplay}
				/>
			{/if}
			{#if targetInterface}
				<EntityDisplayWrapper
					context={{ ...interfaceContext, ...row('IPAddress', targetInterface) }}
					item={targetInterface}
					displayComponent={IPAddressDisplay}
				/>
			{/if}
		</BranchLines>
	</div>
{/if}

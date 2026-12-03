<script lang="ts">
	import type { Edge } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { inspectorEditState } from '../shared/inspector-scope';
	import EdgeEnds from '../shared/EdgeEnds.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import {
		hosts_virtualization_virtualMachines,
		hosts_virtualization_noVmsYet
	} from '#lib/paraglide/messages.js';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';

	let { edge, hypervisorServiceId }: { edge: Edge; hypervisorServiceId: string } = $props();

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

	function row(
		type: EntityDiscriminants,
		entity: { id: string } & Record<string, unknown>,
		subject = false
	) {
		return entityRowContext(editState, topology, rowEntity(type, entity, topology), { subject });
	}

	let managedVms = $derived(
		topology
			? topology.hosts.filter((h) => h.virtualization_service_id === hypervisorServiceId)
			: []
	);
</script>

<div class="space-y-4">
	{#if edge && topology}
		<!-- The hypervisor service and the guest it runs, read-only: the edge is the selection. -->
		<EdgeEnds {edge} {topology} {editState} />
	{/if}

	<InspectorSection
		id="edge:Hypervisor:guests"
		title={hosts_virtualization_virtualMachines()}
		icon={entities.getIconComponent('Host')}
		iconClass={entities.getColorHelper('Host').icon}
		description={null}
		count={managedVms.length}
	>
		{#if managedVms.length === 0}
			<p class="text-sm text-secondary">{hosts_virtualization_noVmsYet()}</p>
		{:else}
			<div class="striped-rows">
				{#each managedVms as vmHost (vmHost.id)}
					<div class="py-1.5">
						<EntityDisplayWrapper
							context={{
								services: topology?.services.filter((s) => s.host_id == vmHost.id) ?? [],
								...row('Host', vmHost)
							}}
							item={vmHost}
							displayComponent={HostDisplay}
						/>
					</div>
				{/each}
			</div>
		{/if}
	</InspectorSection>
</div>

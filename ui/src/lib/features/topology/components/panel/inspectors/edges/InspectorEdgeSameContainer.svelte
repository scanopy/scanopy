<script lang="ts">
	import type { Edge } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
	import { SubnetDisplay } from '#lib/shared/components/forms/selection/display/SubnetDisplay.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { inspectorEditState } from '../shared/inspector-scope';
	import EdgeEnds from '../shared/EdgeEnds.svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import type { Subnet } from '#lib/features/subnets/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { entities, subnetTypes } from '#lib/shared/stores/metadata.ts';
	import {
		common_containerizedService,
		topology_containerBridgeSubnets
	} from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';

	let { edge, serviceId }: { edge: Edge; serviceId: string } = $props();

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

	let container = $derived(topology ? topology.services.find((s) => s.id == serviceId) : null);

	// Every container-bridge subnet this one container is reachable at — the relation the edge
	// represents.
	let bridgeSubnets = $derived.by(() => {
		const subnets = new SvelteMap<string, Subnet>();
		if (!topology || !container) return [];

		for (const binding of container.bindings) {
			const ipAddressId =
				binding.type === 'IPAddress' ? binding.ip_address_id : (binding.ip_address_id ?? null);
			if (!ipAddressId) continue;

			const ipAddress = topology.ip_addresses.find((i) => i.id === ipAddressId);
			if (!ipAddress?.subnet_id) continue;

			const subnet = topology.subnets.find((s) => s.id === ipAddress.subnet_id);
			if (subnet && subnetTypes.getMetadata(subnet.subnet_type).is_container_bridge) {
				subnets.set(subnet.id, subnet);
			}
		}

		return Array.from(subnets.values());
	});
</script>

<div class="space-y-4">
	{#if edge && topology}
		<!-- The two addresses the container is reached at, read-only: the edge is the selection. -->
		<EdgeEnds {edge} {topology} {editState} />
	{/if}

	{#if container}
		<InspectorSection
			id="edge:SameContainer:service"
			title={common_containerizedService()}
			icon={entities.getIconComponent('Service')}
			iconClass={entities.getColorHelper('Service').icon}
			description={null}
		>
			<EntityDisplayWrapper
				context={{
					ipAddressId: null,
					ports: topology?.ports ?? [],
					...row('Service', container)
				}}
				item={container}
				displayComponent={ServiceDisplay}
			/>
		</InspectorSection>
	{/if}

	{#if bridgeSubnets.length > 0}
		<InspectorSection
			id="edge:SameContainer:subnets"
			title={topology_containerBridgeSubnets()}
			icon={entities.getIconComponent('Subnet')}
			iconClass={entities.getColorHelper('Subnet').icon}
			description={null}
			count={bridgeSubnets.length}
		>
			<div class="striped-rows">
				{#each bridgeSubnets as subnet (subnet.id)}
					<div class="py-1.5">
						<EntityDisplayWrapper
							context={{ ...row('Subnet', subnet) }}
							item={subnet}
							displayComponent={SubnetDisplay}
						/>
					</div>
				{/each}
			</div>
		</InspectorSection>
	{/if}
</div>

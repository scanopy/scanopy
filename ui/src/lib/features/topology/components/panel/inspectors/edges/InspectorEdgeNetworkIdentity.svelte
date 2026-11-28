<script lang="ts">
	import { hostIcon } from '#lib/features/hosts/host-icon.ts';
	import type { Edge } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import {
		HostDisplay,
		type HostDisplayContext,
		type HostTagRole
	} from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import { InterfaceDisplay } from '#lib/shared/components/forms/selection/display/InterfaceDisplay.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { inspectorEditState } from '../shared/inspector-scope';
	import EdgeEnds from '../shared/EdgeEnds.svelte';
	import type { RenderableTopology, TopologyEdge } from '#lib/features/topology/types/base.ts';
	import { identityHostsOfEdge } from '#lib/features/topology/resolvers.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import { entities, hostVirtualizations } from '#lib/shared/stores/metadata.ts';
	import { common_interface } from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';

	let { edge, identitiesServiceId }: { edge: Edge; identitiesServiceId: string } = $props();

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

	// The edge runs from the guest's address to the identity's address on the same subnet.
	let identityHosts = $derived(
		topology && edge.data ? identityHostsOfEdge(topology, edge.data as TopologyEdge) : []
	);
	let identityInterface = $derived.by(() => {
		if (identityHosts.length !== 1) return null;
		const interfaceId = identityHosts[0].virtualization_interface_id;
		if (!interfaceId) return null;
		return topology?.interfaces.find((i) => i.id === interfaceId) ?? null;
	});

	function hostContext(
		host: Host,
		hideTags: HostTagRole[] = [],
		subject = false
	): HostDisplayContext {
		return {
			services: topology?.services.filter((s) => s.host_id === host.id) ?? [],
			...row('Host', host, subject),
			hideTags
		};
	}
</script>

<div class="space-y-4">
	{#if edge && topology}
		<!-- The identities service (its guest as the chip above it) and the identity it presents,
		     read-only: the edge is the selection. -->
		<EdgeEnds {edge} {topology} {editState} />
	{/if}

	{#if identityHosts.length > 0}
		<InspectorSection
			id="edge:NetworkIdentity:identities"
			title={hostVirtualizations.getName('NetworkIdentity')}
			icon={entities.getIconComponent('Host')}
			iconClass={entities.getColorHelper('Host').icon}
			description={hostVirtualizations.getDescription('NetworkIdentity') || null}
			count={identityHosts.length}
		>
			<div class="striped-rows">
				{#each identityHosts as identityHost (identityHost.id)}
					<div class="py-1.5">
						<EntityDisplayWrapper
							context={hostContext(identityHost, ['guest'])}
							item={identityHost}
							displayComponent={HostDisplay}
						/>
					</div>
				{/each}
			</div>
		</InspectorSection>
	{/if}

	{#if identityInterface}
		<InspectorSection
			id="edge:NetworkIdentity:interface"
			title={common_interface()}
			icon={entities.getIconComponent('Interface')}
			iconClass={entities.getColorHelper('Interface').icon}
			description={null}
		>
			<EntityDisplayWrapper
				context={{ ...row('Interface', identityInterface, true) }}
				item={identityInterface}
				displayComponent={InterfaceDisplay}
			/>
		</InspectorSection>
	{/if}
</div>

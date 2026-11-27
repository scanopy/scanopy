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
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import type { RenderableTopology, TopologyEdge } from '#lib/features/topology/types/base.ts';
	import { identityHostsOfEdge } from '#lib/features/topology/resolvers.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import { entities, hostVirtualizations } from '#lib/shared/stores/metadata.ts';
	import { common_interface, common_presentedBy } from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { entityEditor, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';

	let { edge, identitiesServiceId }: { edge: Edge; identitiesServiceId: string } = $props();

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let isReadonly = $derived(topo.isReadonly || $topologyReadOnly);
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	let editState = $derived(getTopologyEditState(topology, false, isReadonly));

	function row(
		type: EntityDiscriminants,
		entity: { id: string } & Record<string, unknown>,
		subject = false
	) {
		return entityRowContext(editState, topology, entityEditor(type, entity, topology), { subject });
	}

	// The guest presenting the identity: the host of its Network Identities service.
	let identitiesService = $derived(
		topology?.services.find((s) => s.id === identitiesServiceId) ?? null
	);
	let guestHost = $derived(
		identitiesService
			? (topology?.hosts.find((h) => h.id === identitiesService.host_id) ?? null)
			: null
	);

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
	{#if guestHost}
		<InspectorSection
			id="edge:NetworkIdentity:presentedBy"
			title={common_presentedBy()}
			icon={hostIcon(guestHost)}
			iconClass={entities.getColorHelper('Host').icon}
			description={null}
		>
			<EntityDisplayWrapper
				context={hostContext(guestHost, [], true)}
				item={guestHost}
				displayComponent={HostDisplay}
			/>
		</InspectorSection>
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
			<div class="divide-y divide-(--color-border)">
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

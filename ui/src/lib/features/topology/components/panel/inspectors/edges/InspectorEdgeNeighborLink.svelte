<script lang="ts">
	import { hostIcon } from '#lib/features/hosts/host-icon.ts';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import {
		common_link,
		common_protocol,
		common_source,
		common_target,
		topology_neighborLinkPortsUnknown
	} from '#lib/paraglide/messages.js';
	import { discoveryProtocols, edgeTypes, entities } from '#lib/shared/stores/metadata.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import type { TopologyEdge } from '#lib/features/topology/types/base.ts';
	import type { components } from '#lib/api/schema';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import FieldRows from '../shared/FieldRows.svelte';
	import HostLinkTrace from '../shared/HostLinkTrace.svelte';
	import type { Edge } from '@xyflow/svelte';

	let {
		edge,
		sourceHostId,
		targetHostId,
		targetInterfaceId,
		protocol,
		description
	}: {
		edge?: Edge;
		sourceHostId?: string;
		targetHostId?: string;
		/** The target's port, for an edge that names the port rather than the host. */
		targetInterfaceId?: string;
		protocol?: components['schemas']['DiscoveryProtocol'];
		/** What the edge stands for, in place of the protocol's own description. */
		description?: string;
	} = $props();

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	let isReadonly = $derived(topo.isReadonly || $topologyReadOnly);
	let editState = $derived(getTopologyEditState(topology, false, isReadonly));

	function row(
		type: EntityDiscriminants,
		entity: { id: string } & Record<string, unknown>,
		subject = false
	) {
		return entityRowContext(editState, topology, rowEntity(type, entity, topology), { subject });
	}

	let sourceHost = $derived(topology?.hosts.find((h) => h.id === sourceHostId));
	let resolvedTargetHostId = $derived(
		targetHostId ?? topology?.interfaces.find((i) => i.id === targetInterfaceId)?.host_id
	);
	let targetHost = $derived(topology?.hosts.find((h) => h.id === resolvedTargetHostId));

	let edgeType = $derived((edge?.data as TopologyEdge | undefined)?.edge_type ?? 'NeighborLink');
	// A forwarding-table link says what that evidence is; an LLDP/CDP one that the ports are unknown.
	let linkDescription = $derived(
		description ??
			(protocol === 'ForwardingTable' || protocol === 'Manual'
				? discoveryProtocols.getDescription(protocol)
				: topology_neighborLinkPortsUnknown())
	);
</script>

<div class="space-y-4">
	<InspectorSection
		id="edge:NeighborLink:link"
		title={common_link()}
		icon={edgeTypes.getIconComponent(edgeType)}
		iconClass={edgeTypes.getColorHelper(edgeType).icon}
		description={linkDescription || null}
	>
		{#if protocol}
			<FieldRows>
				<InfoRow label={common_protocol()}>
					<Tag {...discoveryProtocols.getTag(protocol)} />
				</InfoRow>
			</FieldRows>
		{/if}
	</InspectorSection>

	{#if sourceHost}
		<InspectorSection
			id="edge:NeighborLink:source"
			title={common_source()}
			icon={hostIcon(sourceHost)}
			iconClass={entities.getColorHelper('Host').icon}
			description={null}
		>
			<div class="space-y-2">
				<EntityDisplayWrapper
					context={{
						services: topology?.services.filter((s) => s.host_id === sourceHost.id) ?? [],
						hideTags: ['guest'],
						...row('Host', sourceHost, true)
					}}
					item={sourceHost}
					displayComponent={HostDisplay}
				/>
				{#if edge && topology}
					<HostLinkTrace
						{edge}
						hostId={sourceHost.id}
						{topology}
						sectionId="edge:NeighborLink:source:links"
					/>
				{/if}
			</div>
		</InspectorSection>
	{/if}

	{#if targetHost}
		<InspectorSection
			id="edge:NeighborLink:target"
			title={common_target()}
			icon={hostIcon(targetHost)}
			iconClass={entities.getColorHelper('Host').icon}
			description={null}
		>
			<div class="space-y-2">
				<EntityDisplayWrapper
					context={{
						services: topology?.services.filter((s) => s.host_id === targetHost.id) ?? [],
						hideTags: ['guest'],
						...row('Host', targetHost, true)
					}}
					item={targetHost}
					displayComponent={HostDisplay}
				/>
				{#if edge && topology}
					<HostLinkTrace
						{edge}
						hostId={targetHost.id}
						{topology}
						sectionId="edge:NeighborLink:target:links"
					/>
				{/if}
			</div>
		</InspectorSection>
	{/if}
</div>

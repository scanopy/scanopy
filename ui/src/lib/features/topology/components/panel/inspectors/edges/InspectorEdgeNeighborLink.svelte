<script lang="ts">
	import { hostIcon } from '#lib/features/hosts/host-icon.ts';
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
	import SelectionBlock from '../shared/SelectionBlock.svelte';
	import EntityDetailRows from '../shared/EntityDetailRows.svelte';
	import type { Host } from '#lib/features/hosts/types/base.ts';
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

<!-- One end of the link, drawn as a selected host is, then its other links. -->
{#snippet end(id: string, title: string, host: Host)}
	<InspectorSection
		{id}
		{title}
		icon={hostIcon(host)}
		iconClass={entities.getColorHelper('Host').icon}
		description={null}
	>
		<div class="space-y-2">
			{#if topology}
				<SelectionBlock
					{topology}
					{editState}
					entityType="Host"
					entity={host}
					displayComponent={HostDisplay}
					context={{
						services: topology.services.filter((s) => s.host_id === host.id),
						hideTags: ['guest']
					}}
				>
					<EntityDetailRows subject={{ entityType: 'Host', entity: host }} {topology} />
				</SelectionBlock>
				{#if edge}
					<HostLinkTrace {edge} hostId={host.id} {topology} sectionId={`${id}:links`} />
				{/if}
			{/if}
		</div>
	</InspectorSection>
{/snippet}

<div class="space-y-4">
	{#if protocol}
		<InspectorSection
			id="edge:NeighborLink:link"
			title={common_link()}
			icon={edgeTypes.getIconComponent(edgeType)}
			iconClass={edgeTypes.getColorHelper(edgeType).icon}
			description={linkDescription || null}
		>
			<FieldRows>
				<InfoRow label={common_protocol()}>
					<Tag {...discoveryProtocols.getTag(protocol)} />
				</InfoRow>
			</FieldRows>
		</InspectorSection>
	{/if}

	{#if sourceHost}
		{@render end('edge:NeighborLink:source', common_source(), sourceHost)}
	{/if}
	{#if targetHost}
		{@render end('edge:NeighborLink:target', common_target(), targetHost)}
	{/if}
</div>

<script lang="ts">
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import {
		common_link,
		common_protocol,
		topology_neighborLinkPortsUnknown
	} from '#lib/paraglide/messages.js';
	import { discoveryProtocols, edgeTypes } from '#lib/shared/stores/metadata.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import type { TopologyEdge } from '#lib/features/topology/types/base.ts';
	import type { components } from '#lib/api/schema';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import EdgeEnds from '../shared/EdgeEnds.svelte';
	import FieldRows from '../shared/FieldRows.svelte';
	import HostLinkTrace from '../shared/HostLinkTrace.svelte';
	import { inspectorEditState } from '../shared/inspector-scope';
	import type { Edge } from '@xyflow/svelte';

	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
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

	{#if edge && topology}
		<!-- Each end as a selected device is drawn, read-only, then its other links. -->
		<EdgeEnds {edge} {topology} {editState}>
			{#snippet end(e)}
				<HostLinkTrace
					{edge}
					hostId={(e.owner ?? e).entity.id}
					{topology}
					sectionId={`edge:end:${e.side}:links`}
				/>
			{/snippet}
		</EdgeEnds>
	{/if}
</div>

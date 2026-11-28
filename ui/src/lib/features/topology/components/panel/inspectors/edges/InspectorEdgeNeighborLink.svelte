<script lang="ts">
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
	import { discoveryProtocols, edgeTypes } from '#lib/shared/stores/metadata.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import type { TopologyEdge } from '#lib/features/topology/types/base.ts';
	import type { components } from '#lib/api/schema';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import HostRefChip from '../shared/HostRefChip.svelte';
	import BranchLines from '../shared/BranchLines.svelte';
	import EntityDetailRows from '../shared/EntityDetailRows.svelte';
	import type { Host } from '#lib/features/hosts/types/base.ts';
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
	<!-- One end: the host on the heading line, as on a physical link (the link is the selection, so
	     the host is a reference), its fields, then its other links branching from it. -->
	<InspectorSection {id} {title} description={null}>
		{#snippet inline()}
			<HostRefChip {host} />
		{/snippet}
		{#if topology}
			<div class="space-y-2">
				<EntityDetailRows subject={{ entityType: 'Host', entity: host }} {topology} />
				{#if edge}
					<BranchLines>
						<HostLinkTrace {edge} hostId={host.id} {topology} sectionId={`${id}:links`} />
					</BranchLines>
				{/if}
			</div>
		{/if}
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

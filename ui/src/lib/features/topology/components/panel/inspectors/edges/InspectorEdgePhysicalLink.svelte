<script lang="ts">
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import { hostIcon } from '#lib/features/hosts/host-icon.ts';
	import { interfaceDisplayName } from '#lib/features/hosts/interface-display-name.ts';
	import FieldRows from '../shared/FieldRows.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import {
		common_interface,
		common_link,
		common_macAddress,
		common_protocol,
		common_source,
		common_speed,
		common_target,
		topology_neighborEvidence,
		topology_speedMismatchNote
	} from '#lib/paraglide/messages.js';
	import { discoveryProtocols, edgeTypes, entities } from '#lib/shared/stores/metadata.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import type { TopologyEdge, TopologyInterface } from '#lib/features/topology/types/base.ts';
	import type { components } from '#lib/api/schema';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import HostLinkTrace from '../shared/HostLinkTrace.svelte';
	import type { Edge } from '@xyflow/svelte';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { neighborEvidenceTag } from '#lib/shared/utils/freshness.ts';
	import { formatBitsPerSecond, formatRelativeTime } from '#lib/shared/utils/formatting.ts';

	let {
		edge,
		sourceEntityId,
		targetEntityId,
		protocol,
		description
	}: {
		edge?: Edge;
		sourceEntityId?: string;
		targetEntityId?: string;
		protocol?: components['schemas']['DiscoveryProtocol'];
		/** What the edge stands for, for a link no protocol describes. */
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

	// Derive Interface and Host data
	let sourceInterface = $derived(topology?.interfaces.find((e) => e.id === sourceEntityId));
	let targetInterface = $derived(topology?.interfaces.find((e) => e.id === targetEntityId));
	let sourceHost = $derived(
		sourceInterface ? topology?.hosts.find((h) => h.id === sourceInterface.host_id) : null
	);
	let targetHost = $derived(
		targetInterface ? topology?.hosts.find((h) => h.id === targetInterface.host_id) : null
	);
	// Each end's reported speed, formatted. Shown as one when the ends agree or only one reports.
	let sourceSpeed = $derived(
		sourceInterface?.speed_bps ? formatBitsPerSecond(sourceInterface.speed_bps) : null
	);
	let targetSpeed = $derived(
		targetInterface?.speed_bps ? formatBitsPerSecond(targetInterface.speed_bps) : null
	);

	// When the adjacency itself was last reported, as opposed to when its ports were last observed
	// — the two diverge the moment a neighbour record stops arriving, and the ports go on being
	// seen every scan. Labelled "Neighbor report" rather than "Last seen" for exactly that reason:
	// on a link, "last seen" reads as a claim about the port, which is the confusion this row
	// exists to end. Shown whether or not it is stale, so the timestamp is reachable here even
	// where the edge label (and its chip) was stripped.
	//
	// GH #701: `neighbor_seen_at` moved off `Interface` onto the per-adjacency `InterfaceNeighborRow`
	// — a port can resolve to several neighbours now, so "the row for this edge" is the one naming
	// the *other* endpoint specifically, not a generic per-interface value. Checked from both
	// directions since a link is recorded on one side and either endpoint's row could be it.
	const sitesQuery = useSitesQuery();
	let evidenceRow = $derived(
		(topology?.neighbours ?? [])
			.filter(
				(n) =>
					((n.interface_id === sourceEntityId && n.neighbor.id === targetEntityId) ||
						(n.interface_id === targetEntityId && n.neighbor.id === sourceEntityId)) &&
					n.neighbor.type === 'Interface'
			)
			.filter((n) => n.neighbor_seen_at)
			.sort((a, b) => (a.neighbor_seen_at! < b.neighbor_seen_at! ? -1 : 1))[0]
	);
	let evidenceInterface = $derived(
		evidenceRow ? topology?.interfaces.find((i) => i.id === evidenceRow!.interface_id) : undefined
	);
	let evidenceSite = $derived(
		(sitesQuery.data ?? []).find((n) => n.id === evidenceInterface?.site_id)
	);
	let evidenceTag = $derived(evidenceRow ? neighborEvidenceTag(evidenceRow, evidenceSite) : null);

	let edgeType = $derived((edge?.data as TopologyEdge | undefined)?.edge_type ?? 'PhysicalLink');
	let hasLinkFacts = $derived(
		!!protocol || !!description || !!evidenceRow?.neighbor_seen_at || !!sourceSpeed || !!targetSpeed
	);
</script>

<!-- One end of the link: the host, then the port on it that the link joins, as its fields. -->
{#snippet end(
	id: string,
	title: string,
	iface: TopologyInterface | undefined,
	host: Host | null | undefined
)}
	<InspectorSection
		{id}
		{title}
		icon={host ? hostIcon(host) : entities.getIconComponent('Interface')}
		iconClass={entities.getColorHelper(host ? 'Host' : 'Interface').icon}
		description={null}
	>
		<div class="space-y-2">
			{#if host}
				<EntityDisplayWrapper
					context={{
						services: topology?.services.filter((s) => s.host_id === host.id) ?? [],
						// The link is about which port meets which; the guest type is noise.
						hideTags: ['guest'],
						...row('Host', host, true)
					}}
					item={host}
					displayComponent={HostDisplay}
				/>
			{/if}
			{#if iface}
				<FieldRows>
					<InfoRow label={common_interface()}>
						<span class="text-sm text-primary">{interfaceDisplayName(iface)}</span>
					</InfoRow>
					{#if iface.mac_address}
						<InfoRow label={common_macAddress()}>
							<CopyableValue value={iface.mac_address} variant="inline" />
						</InfoRow>
					{/if}
				</FieldRows>
			{/if}
			{#if edge && topology && host}
				<HostLinkTrace {edge} hostId={host.id} {topology} sectionId={`${id}:links`} />
			{/if}
		</div>
	</InspectorSection>
{/snippet}

<div class="space-y-4">
	{#if hasLinkFacts}
		<InspectorSection
			id="edge:PhysicalLink:link"
			title={common_link()}
			icon={edgeTypes.getIconComponent(edgeType)}
			iconClass={edgeTypes.getColorHelper(edgeType).icon}
			description={description ?? null}
		>
			<FieldRows>
				{#if protocol}
					<InfoRow label={common_protocol()}>
						<Tag {...discoveryProtocols.getTag(protocol)} />
					</InfoRow>
				{/if}
				{#if evidenceRow?.neighbor_seen_at}
					<InfoRow label={topology_neighborEvidence()}>
						<span class="inline-flex items-center gap-1.5 text-sm text-primary">
							{formatRelativeTime(evidenceRow.neighbor_seen_at)}
							{#if evidenceTag}
								<Tag {...evidenceTag} pill />
							{/if}
						</span>
					</InfoRow>
				{/if}
				{#if sourceSpeed || targetSpeed}
					<InfoRow label={common_speed()}>
						<span class="text-sm text-primary">
							{sourceSpeed && targetSpeed && sourceSpeed !== targetSpeed
								? topology_speedMismatchNote({ source: sourceSpeed, target: targetSpeed })
								: (sourceSpeed ?? targetSpeed)}
						</span>
					</InfoRow>
				{/if}
			</FieldRows>
		</InspectorSection>
	{/if}

	{#if sourceHost || sourceInterface}
		{@render end('edge:PhysicalLink:source', common_source(), sourceInterface, sourceHost)}
	{/if}

	{#if targetHost || targetInterface}
		{@render end('edge:PhysicalLink:target', common_target(), targetInterface, targetHost)}
	{/if}
</div>

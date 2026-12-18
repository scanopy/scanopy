<script lang="ts">
	import EdgeEnds from '../shared/EdgeEnds.svelte';
	import EntityDetailRows from '../shared/EntityDetailRows.svelte';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { common_link } from '#lib/paraglide/messages.js';
	import { edgeTypes } from '#lib/shared/stores/metadata.ts';
	import type { TopologyEdge } from '#lib/features/topology/types/base.ts';
	import type { components } from '#lib/api/schema';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { inspectorEditState } from '../shared/inspector-scope';
	import HostLinkTrace from '../shared/HostLinkTrace.svelte';
	import type { Edge } from '@xyflow/svelte';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';

	let {
		edge,
		sourceEntityId,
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

	const editStateOf = inspectorEditState();
	let editState = $derived(editStateOf());

	// The link's ends share a site, whose staleness window says how fresh its neighbor report is.
	const sitesQuery = useSitesQuery();
	let siteId = $derived(topology?.interfaces.find((i) => i.id === sourceEntityId)?.site_id);
	let site = $derived((sitesQuery.data ?? []).find((s) => s.id === siteId));

	let data = $derived(
		(edge?.data ?? {}) as TopologyEdge & {
			speed_bps?: number[];
			neighbor_seen_at?: string | null;
		}
	);
	let edgeType = $derived(data.edge_type ?? 'PhysicalLink');
	let hasLinkFacts = $derived(
		!!protocol || !!data.neighbor_seen_at || (data.speed_bps?.length ?? 0) > 0
	);
</script>

<div class="space-y-4">
	{#if hasLinkFacts && edge && topology}
		<InspectorSection
			id="edge:PhysicalLink:link"
			title={common_link()}
			icon={edgeTypes.getIconComponent(edgeType)}
			iconClass={edgeTypes.getColorHelper(edgeType).icon}
			description={description ?? null}
		>
			<EntityDetailRows edge={{ edgeType, data, site }} {topology} />
		</InspectorSection>
	{/if}

	{#if edge && topology}
		<!-- Each end as a selected port is drawn, read-only, then its device's other links. -->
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

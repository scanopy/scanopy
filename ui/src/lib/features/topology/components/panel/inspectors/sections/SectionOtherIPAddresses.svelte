<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import {
		nodeEntity,
		ownerOf,
		type ElementRenderContext
	} from '#lib/features/topology/resolvers.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import { rowEntity, entityRowContext } from '../shared/entity-row';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { common_ipAddresses } from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';

	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
	let {
		node,
		topology,
		editState,
		elementContext
	}: {
		node: Node;
		topology: RenderableTopology;
		editState: TopologyEditState;
		elementContext?: ElementRenderContext;
	} = $props();
	/* eslint-enable @typescript-eslint/no-unused-vars */

	// The addresses the selection owns (a host's). An address or service shows its owner as the chip
	// above it, and the owner's other addresses are reached from the owner.
	// `node` turns null when the selection clears, before the panel unmounts this section.
	let subject = $derived(node ? nodeEntity(node.data as TopologyNode, topology) : null);
	let otherInterfaces = $derived(
		subject
			? topology.ip_addresses.filter(
					(i) => ownerOf('IPAddress', i, topology)?.entity.id === subject!.entity.id
				)
			: []
	);

	const sitesQuery = useSitesQuery();
	let interfaceContext = $derived({
		subnets: topology.subnets,
		sites: sitesQuery.data ?? [],
		services: topology.services,
		compact: true
	});
</script>

{#if otherInterfaces.length > 0}
	<InspectorSection
		id="OtherInterfaces"
		section="OtherInterfaces"
		title={common_ipAddresses()}
		count={otherInterfaces.length}
	>
		<div class="striped-rows">
			{#each otherInterfaces as iface (iface.id)}
				<div class="py-1.5">
					<EntityDisplayWrapper
						context={{
							...interfaceContext,
							...entityRowContext(editState, topology, rowEntity('IPAddress', iface, topology))
						}}
						item={iface}
						displayComponent={IPAddressDisplay}
					/>
				</div>
			{/each}
		</div>
	</InspectorSection>
{/if}

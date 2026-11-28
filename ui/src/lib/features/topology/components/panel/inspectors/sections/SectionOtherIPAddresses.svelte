<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { ElementRenderContext } from '#lib/features/topology/resolvers.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { common_ipAddresses } from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';

	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
	let {
		node,
		topology,
		elementContext
	}: {
		node: Node;
		topology: RenderableTopology;
		elementContext?: ElementRenderContext;
	} = $props();
	/* eslint-enable @typescript-eslint/no-unused-vars */

	// The host's own addresses, for a selected host. An address or service on a host shows the host
	// as the line above it, and the host's other addresses are reached from the host.
	let otherInterfaces = $derived(
		elementContext?.elementType === 'Host'
			? topology.ip_addresses.filter((i) => i.host_id === elementContext.hostId)
			: []
	);

	const sitesQuery = useSitesQuery();
	let interfaceContext = $derived({
		subnets: topology.subnets,
		sites: sitesQuery.data ?? [],
		compact: true
	});
</script>

// The host's own addresses, for a selected host. An address or service on the host shows the //
host as its parent line; its other addresses are the host's, reached from the host. let
otherInterfaces = $derived( elementContext?.elementType === 'Host' ?
topology.ip_addresses.filter((i) => i.host_id === elementContext.hostId) : [] );{#if otherInterfaces.length > 0}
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
						context={interfaceContext}
						item={iface}
						displayComponent={IPAddressDisplay}
					/>
				</div>
			{/each}
		</div>
	</InspectorSection>
{/if}

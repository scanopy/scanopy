<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { ElementRenderContext } from '#lib/features/topology/resolvers.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import {
		common_ipAddresses,
		inspector_otherIPAddress,
		inspector_otherIPAddresses
	} from '#lib/paraglide/messages.js';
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

	let isIPAddressElement = $derived(!!elementContext?.ipAddressId);

	let otherInterfaces = $derived(
		topology.ip_addresses.filter(
			(i) =>
				i.host_id === elementContext?.hostId &&
				(!isIPAddressElement || i.id !== elementContext?.ipAddressId)
		)
	);

	const sitesQuery = useSitesQuery();
	let interfaceContext = $derived({
		subnets: topology.subnets,
		sites: sitesQuery.data ?? [],
		compact: true
	});
</script>

{#if otherInterfaces.length > 0}
	<InspectorSection
		id="OtherInterfaces"
		section="OtherInterfaces"
		title={isIPAddressElement
			? otherInterfaces.length > 1
				? inspector_otherIPAddresses()
				: inspector_otherIPAddress()
			: common_ipAddresses()}
		count={otherInterfaces.length}
	>
		<div class="divide-y divide-(--color-border)">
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

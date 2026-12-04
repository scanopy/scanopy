<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { tierRows } from './tier-rows';

	let {
		node,
		topology
	}: {
		node: Node;
		topology: RenderableTopology;
	} = $props();

	// An L2 card is one host's container; its entity is the host.
	let hostId = $derived((node.data as Record<string, unknown>).entity_id as string | undefined);
	let rows = $derived(hostId ? tierRows(hostId, topology) : []);
</script>

{#if rows.length > 0}
	<InspectorSection id="Tier" section="Tier">
		<div class="striped-rows space-y-1 text-sm">
			{#each rows as row (row.label)}
				<div class="flex justify-between gap-2" title={row.title}>
					<span class="text-secondary">{row.label}</span>
					<span class="text-right text-primary">{row.value}</span>
				</div>
			{/each}
		</div>
	</InspectorSection>
{/if}

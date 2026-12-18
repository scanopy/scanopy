<script lang="ts" module>
	import type { NodeEntity as EndEntity } from '#lib/features/topology/resolvers.ts';
	import type { EntityType as EndType } from '#lib/shared/entity-fields/index.ts';

	/** One end of an edge: its entity, and the entity that one belongs to. */
	export interface EdgeEnd {
		side: 'source' | 'target';
		/** The node the edge is drawn to at this end. */
		nodeId: string;
		entityType: EndType;
		entity: EndEntity;
		owner: { entityType: EndType; entity: EndEntity } | null;
	}
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Edge } from '@xyflow/svelte';
	import { useSvelteFlow } from '@xyflow/svelte';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import { nodeEntity, ownerOf } from '#lib/features/topology/resolvers.ts';
	import { common_source, common_target } from '#lib/paraglide/messages.js';
	import InspectorSection from './InspectorSection.svelte';
	import SelectionBlock from './SelectionBlock.svelte';
	import EntityDetailRows from './EntityDetailRows.svelte';
	import EntityRefChip from './EntityRefChip.svelte';
	import BranchLines from './BranchLines.svelte';
	import { ALL_FIELDS_TYPES } from './selection-layout';
	import { focusNodes } from '#lib/features/topology/viewport-fit.ts';

	/**
	 * The two entities an edge joins, each drawn as a selected entity is (its owner as a chip, its
	 * row, its fields), read-only: the edge is the selection, not its ends. Ends that share an owner
	 * (two addresses on one host) branch from one chip; otherwise each end is a Source or Target
	 * section with its owner on the heading line. `end` adds what belongs beside an end, such as a
	 * port's other links.
	 */
	let {
		edge,
		topology,
		editState,
		end
	}: {
		edge: Edge;
		topology: RenderableTopology;
		editState: TopologyEditState;
		end?: Snippet<[EdgeEnd]>;
	} = $props();

	const flow = useSvelteFlow();

	function resolve(side: 'source' | 'target'): EdgeEnd | null {
		const nodeId = side === 'source' ? edge.source : edge.target;
		const node = flow.getNode(nodeId);
		const subject = node ? nodeEntity(node.data as TopologyNode, topology) : null;
		if (!subject) return null;
		return {
			side,
			nodeId,
			...subject,
			owner: ownerOf(subject.entityType, subject.entity, topology)
		};
	}

	let ends = $derived([resolve('source'), resolve('target')].filter((e): e is EdgeEnd => !!e));
	let sharedOwner = $derived(
		ends.length === 2 && ends[0].owner && ends[0].owner.entity.id === ends[1].owner?.entity.id
			? ends[0].owner
			: null
	);

	let chipEl = $state<HTMLDivElement>();
	let chipGlyph = $derived(chipEl?.querySelector('svg') ?? chipEl ?? null);
</script>

{#snippet block(e: EdgeEnd)}
	<SelectionBlock
		{topology}
		{editState}
		entityType={e.entityType}
		entity={e.entity}
		showOwner={false}
		onFocus={() => focusNodes(flow, [e.nodeId])}
	>
		<EntityDetailRows
			subject={{ entityType: e.entityType, entity: e.entity }}
			{topology}
			allFields={ALL_FIELDS_TYPES.has(e.entityType)}
		/>
	</SelectionBlock>
{/snippet}

{#if sharedOwner}
	<div class="space-y-1.5">
		<div bind:this={chipEl}>
			<EntityRefChip entityType={sharedOwner.entityType} entity={sharedOwner.entity} />
		</div>
		<BranchLines anchor={chipGlyph}>
			<!-- stripe-exempt: the edge's two ends, each a block of its own -->
			{#each ends as e (e.side)}
				<div class="space-y-2">
					{@render block(e)}
					{@render end?.(e)}
				</div>
			{/each}
		</BranchLines>
	</div>
{:else}
	<!-- stripe-exempt: the edge's two ends, each a section of its own -->
	{#each ends as e (e.side)}
		<InspectorSection
			id={`edge:end:${e.side}`}
			title={e.side === 'source' ? common_source() : common_target()}
			description={null}
		>
			{#snippet inline()}
				{#if e.owner}
					<EntityRefChip entityType={e.owner.entityType} entity={e.owner.entity} />
				{/if}
			{/snippet}
			<!-- The end and what sits beside it each branch off the section line. -->
			<BranchLines>
				{@render block(e)}
				{@render end?.(e)}
			</BranchLines>
		</InspectorSection>
	{/each}
{/if}

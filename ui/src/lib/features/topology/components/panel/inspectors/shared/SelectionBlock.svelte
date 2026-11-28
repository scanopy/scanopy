<script lang="ts">
	import type { Snippet } from 'svelte';
	import { setContext } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { FIELD_LABELS, UNDER_ENTITY_ICON } from './selection-layout';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import { ownerOf } from '#lib/features/topology/resolvers.ts';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { entityUIConfig } from '#lib/shared/entity-ui-config.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import HostUnconfirmedNotice from '#lib/features/hosts/components/HostUnconfirmedNotice.svelte';
	import EntityRefChip from './EntityRefChip.svelte';
	import BranchLines from './BranchLines.svelte';
	import { rowEntity, entityRowContext, isSelection } from './entity-row';

	/**
	 * One entity drawn in full, the same in every view: the entity it belongs to (its owner, from
	 * the field registry) as a chip with a line down to it, then its own row, then its fields. It is
	 * the inspector's selection, or one end of a selected edge; only the selection carries edit and
	 * tag controls (`TopologyEditState.selection`), so an edge's ends draw the same way, read-only.
	 */
	let {
		topology,
		editState,
		entityType,
		entity,
		displayComponent,
		context = {},
		showOwner = true,
		children
	}: {
		topology: RenderableTopology;
		editState: TopologyEditState;
		entityType: EntityDiscriminants;
		entity: { id: string } & object;
		/** Defaults to the entity type's own display (`entityUIConfig`). */
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		displayComponent?: EntityDisplayComponent<any, any>;
		/** What the display needs beyond the topology's collections, such as the address a service
		 *  is reached on. */
		context?: Record<string, unknown>;
		/** False where the owner is drawn elsewhere: a link end names its host on the heading line. */
		showOwner?: boolean;
		/** The entity's field rows. */
		children?: Snippet;
	} = $props();

	const sitesQuery = useSitesQuery();

	setContext(UNDER_ENTITY_ICON, true);

	// What the field rows below show; the row drops a tag that repeats one.
	const fieldLabels = new SvelteSet<string>();
	setContext(FIELD_LABELS, fieldLabels);

	let display = $derived(displayComponent ?? entityUIConfig[entityType]?.displayComponent ?? null);
	let owner = $derived(showOwner ? ownerOf(entityType, entity, topology) : null);
	let row = $derived(
		rowEntity(entityType, entity as { id: string } & Record<string, unknown>, topology)
	);
	let selected = $derived(isSelection(editState, row));

	// What every display reads from (each takes what it needs and filters by its own entity), then
	// the caller's additions, then the row's controls.
	let selectionContext = $derived({
		subnets: topology.subnets,
		sites: sitesQuery.data ?? [],
		services: topology.services,
		ports: topology.ports,
		...context,
		hideTagLabels: fieldLabels,
		...entityRowContext(editState, topology, row, { nameOnly: true, role: 'selection' })
	});

	// The chip's glyph, which the line to the entity drops from.
	let chipEl = $state<HTMLDivElement>();
	let chipGlyph = $derived(chipEl?.querySelector('svg') ?? chipEl ?? null);
</script>

{#snippet body()}
	{#if display}
		<EntityDisplayWrapper context={selectionContext} item={entity} displayComponent={display} />
	{/if}
	<!-- Resolving an unconfirmed host edits it, so only the selection offers it. -->
	{#if selected && entityType === 'Host'}
		<HostUnconfirmedNotice host={entity as unknown as Host} editable={editState.isEditable} />
	{/if}
	{@render children?.()}
{/snippet}

{#if owner}
	<div class="space-y-1.5">
		<div bind:this={chipEl}>
			<EntityRefChip entityType={owner.entityType} entity={owner.entity} />
		</div>
		<BranchLines anchor={chipGlyph}>
			<div class="space-y-2">
				{@render body()}
			</div>
		</BranchLines>
	</div>
{:else}
	<div class="space-y-2">
		{@render body()}
	</div>
{/if}

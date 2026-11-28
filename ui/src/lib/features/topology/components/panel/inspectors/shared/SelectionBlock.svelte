<script lang="ts" generics="T">
	import type { Snippet } from 'svelte';
	import { setContext } from 'svelte';
	import { UNDER_ENTITY_ICON, elbowGeometry } from './selection-layout';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import {
		HostDisplay,
		type HostDisplayContext
	} from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import HostUnconfirmedNotice from '#lib/features/hosts/components/HostUnconfirmedNotice.svelte';
	import { rowEntity, entityRowContext } from './entity-row';

	/**
	 * One entity as the inspector shows it, the same in every view and at each end of a link: its
	 * host as a small line above it (for an entity that sits on a host), then its own row, then its
	 * fields. An unconfirmed host's notice sits under that host's row.
	 */
	let {
		topology,
		editState,
		parent = null,
		entityType,
		entity,
		displayComponent,
		context = {},
		children
	}: {
		topology: RenderableTopology;
		editState: TopologyEditState;
		/** The host the entity sits on; none for a host or subnet. */
		parent?: Host | null;
		entityType: EntityDiscriminants;
		entity: T;
		// eslint-disable-next-line @typescript-eslint/no-explicit-any
		displayComponent: EntityDisplayComponent<T, any>;
		/** What the display component needs besides the row's affordances. */
		context?: Record<string, unknown>;
		/** The entity's field rows. */
		children?: Snippet;
	} = $props();

	let parentContext: HostDisplayContext | null = $derived(
		parent
			? {
					...entityRowContext(editState, topology, rowEntity('Host', parent, topology), {
						nameOnly: true,
						role: 'parent'
					}),
					services: topology.services.filter((s) => s.host_id === parent.id),
					hideTags: ['guest']
				}
			: null
	);

	let selectionContext = $derived({
		...context,
		...entityRowContext(
			editState,
			topology,
			rowEntity(
				entityType,
				entity as unknown as { id: string } & Record<string, unknown>,
				topology
			),
			{ nameOnly: true, role: 'selection' }
		)
	});

	let selectionIsHost = $derived(entityType === 'Host');

	setContext(UNDER_ENTITY_ICON, true);

	// The host line's height, which grows when its tags wrap under it; the elbow reaches its glyph.
	let parentHeight = $state(0);
	// `space-y-1.5` between the host line and the entity's block.
	let elbow = $derived(elbowGeometry(parentHeight, 6));
</script>

{#snippet selection()}
	<EntityDisplayWrapper context={selectionContext} item={entity} {displayComponent} />
	{#if selectionIsHost}
		<HostUnconfirmedNotice host={entity as unknown as Host} editable={editState.isEditable} />
	{/if}
	{@render children?.()}
{/snippet}

{#if parent && parentContext}
	<!-- The host first, then the entity on it, indented under it: an elbow runs from the host's
	     glyph to the entity's, so the two read as one path rather than as two neighbors. -->
	<div class="space-y-1.5">
		<HostUnconfirmedNotice host={parent} editable={editState.isEditable} />
		<div bind:clientHeight={parentHeight}>
			<EntityDisplayWrapper context={parentContext} item={parent} displayComponent={HostDisplay} />
		</div>
		<div class="relative space-y-2 pl-6">
			<span
				aria-hidden="true"
				class="pointer-events-none absolute left-[9.5px] w-3 rounded-bl border-b border-l border-(--color-border)"
				style:top="{elbow.top}px"
				style:height="{elbow.height}px"
			></span>
			{@render selection()}
		</div>
	</div>
{:else}
	<div class="space-y-2">
		{@render selection()}
	</div>
{/if}

<script lang="ts" generics="T">
	import type { Snippet } from 'svelte';
	import { setContext } from 'svelte';
	import { UNDER_ENTITY_ICON } from './selection-layout';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import HostUnconfirmedNotice from '#lib/features/hosts/components/HostUnconfirmedNotice.svelte';
	import { rowEntity, entityRowContext } from './entity-row';

	/**
	 * One entity as the inspector shows it, the same in every view and at each end of a link: the
	 * host it sits on as a reference chip above it, then its own row, then its fields. Only the
	 * entity itself carries tag and edit controls; the host is reached through its chip.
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
</script>

{#snippet selection()}
	<EntityDisplayWrapper context={selectionContext} item={entity} {displayComponent} />
	{#if selectionIsHost}
		<HostUnconfirmedNotice host={entity as unknown as Host} editable={editState.isEditable} />
	{/if}
	{@render children?.()}
{/snippet}

{#if parent}
	<!-- The host first, as a chip, then the entity on it, indented under it: an elbow runs from the
	     chip's glyph to the entity's, so the two read as one path rather than as two neighbors. -->
	<div class="space-y-1.5">
		<div>
			<EntityTag
				entityRef={entityRef('Host', parent.id, parent)}
				label={entityDisplayText('Host', parent)}
				color={entities.getColorHelper('Host').color}
			/>
		</div>
		<div class="relative space-y-2 pl-6">
			<!-- From under the chip's glyph (its 8px padding plus half its 16px icon) to the centre of
			     the entity's 28px glyph slot; 6px is the `space-y-1.5` gap above this block. -->
			<span
				aria-hidden="true"
				class="pointer-events-none absolute -top-1.5 left-[15.5px] h-5 w-2 rounded-bl border-b border-l border-(--color-border)"
			></span>
			{@render selection()}
		</div>
	</div>
{:else}
	<div class="space-y-2">
		{@render selection()}
	</div>
{/if}

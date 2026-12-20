<script lang="ts">
	import type { Snippet } from 'svelte';
	import { tick } from 'svelte';
	import { moveInto } from '#lib/shared/actions/move-into.ts';
	import type { Node } from '@xyflow/svelte';
	import { GripVertical } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import { nodeEntity, topologyLookup } from '#lib/features/topology/resolvers.ts';
	import {
		edgeFieldLabel,
		edgeFields,
		entityFieldLabel,
		entityFields,
		fieldEntityType,
		type EdgeType,
		type EntityField
	} from '#lib/shared/entity-fields/index.ts';
	import { inspectorSections } from '#lib/shared/stores/metadata.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import type { Site } from '#lib/features/sites/types.ts';
	import { tierField } from '../sections/tier-field';
	import FieldValue from './FieldValue.svelte';
	import { inspector_moveRow, inspector_resetRowOrder } from '#lib/paraglide/messages.js';
	import type { InspectorSection } from '../view-config';
	import { detailRows } from './detail-rows';
	import FieldRows from './FieldRows.svelte';
	import { getContext } from 'svelte';
	import type { SvelteSet } from 'svelte/reactivity';
	import { FIELD_LABELS, isDetailRowField } from './selection-layout';
	import {
		inspectorRowOrders,
		moveRow,
		resetRowOrder,
		rowOrder,
		rowOrderKey,
		sortRows
	} from './row-order';

	type Entity = components['schemas']['EntityDiscriminants'];

	/**
	 * Registry fields (`shared/entity-fields`) as label/value rows, in the viewer's saved order for
	 * the type (`row-order.ts`), each draggable within the block. For an entity: the selected
	 * shape's entity, under its card in the Identity section, leaving out a field the card already
	 * draws or one that points at an entity another section of this panel shows (`shown_entity` in
	 * the section metadata). For an edge: its own facts, leaving out the entities at its ends, which
	 * the panel draws as blocks of their own.
	 */
	let {
		node,
		subject,
		edge,
		topology,
		sections = [],
		allFields = false,
		children
	}: {
		/** The selected shape, whose entity the rows describe. */
		node?: Node;
		/** The entity itself, where there is no shape for it (one end of a link). */
		subject?: ReturnType<typeof nodeEntity>;
		/** An edge, whose own fields the rows describe, and the site its ends are on. */
		edge?: { edgeType: EdgeType; data: object; site?: Site };
		topology: RenderableTopology;
		/** The panel's section list for this node. */
		sections?: InspectorSection[];
		/** Every single-valued field as well as the registry's summary and detail fields. */
		allFields?: boolean;
		/** What the registry can't express as a row, drawn after the rows. */
		children?: Snippet;
	} = $props();

	/** Fields the selection's row already draws: its name, and a host's description. Every other field is a
	 *  row here, so the name and the fields each keep one style. */
	const DRAWN_BY_CARD: Partial<Record<Entity, ReadonlySet<string>>> = {
		Host: new Set(['name', 'description']),
		Service: new Set(['name']),
		Interface: new Set(['display_name']),
		IPAddress: new Set(['ip_address']),
		Subnet: new Set(['name'])
	};

	let resolved = $derived(
		subject ?? (node ? nodeEntity(node.data as TopologyNode, topology) : null)
	);
	let lookup = $derived(topologyLookup(topology));
	let shownElsewhere = $derived(
		new Set(
			sections
				.filter((section) => section !== 'Identity')
				.map((section) => inspectorSections.getMetadata(section)?.shown_entity)
				.filter((entity): entity is Entity => !!entity)
		)
	);

	function included(entityType: Entity, field: EntityField): boolean {
		if (!isDetailRowField(field, allFields)) return false;
		if (DRAWN_BY_CARD[entityType]?.has(field.id)) return false;
		// The owner (`Hop::owner`) is drawn as the chip above the entity, so it has no row here.
		if (field.path.some((hop) => hop.type === 'Parent' && hop.owner)) return false;
		const target = fieldEntityType(field);
		return !(target && shownElsewhere.has(target));
	}

	/** The type's rows, their order key, and every field id the type has in registry order. */
	let described = $derived.by(() => {
		if (edge) {
			const all = edgeFields(edge.edgeType);
			// An edge's ends are drawn as blocks of their own.
			const fields = all.filter((f) => f.format.type !== 'Entity');
			return {
				subject: edge.data,
				key: rowOrderKey({ edge: edge.edgeType }),
				defaults: all.map((f) => f.id),
				rows: detailRows((f) => edgeFieldLabel(edge.edgeType, f), edge.data, fields, lookup)
			};
		}
		if (!resolved) return null;
		const { entityType, entity } = resolved;
		const all = entityFields(entityType);
		return {
			subject: entity as object,
			key: rowOrderKey({ entity: entityType }),
			defaults: all.map((f) => f.id),
			rows: detailRows(
				(f) => entityFieldLabel(entityType, f),
				entity,
				all.filter((f) => included(entityType, f)),
				lookup
			)
		};
	});

	let order = $derived(
		described ? rowOrder($inspectorRowOrders, described.key, described.defaults) : []
	);
	let rows = $derived(described ? sortRows(described.rows, order) : []);
	let reordered = $derived(!!described && described.key in $inspectorRowOrders);
	// A host's tier in the topology's own (filtered) layout, drawn as a chip in its tier row.
	let tier = $derived(
		!edge && resolved?.entityType === 'Host' ? tierField(resolved.entity.id, topology) : null
	);

	// Tell the selection's row which values the rows show, so it leaves out a tag repeating one.
	// Before the DOM updates, so the row never paints the duplicate.
	const fieldLabels = getContext<SvelteSet<string> | undefined>(FIELD_LABELS);
	$effect.pre(() => {
		if (!fieldLabels) return;
		const labels = rows.flatMap((row) =>
			row.field.id === 'network_tier_tag_id'
				? tierLabels()
				: row.type === 'tags'
					? row.tags.map((tag) => tag.label)
					: row.type === 'entities'
						? row.items.map((item) => item.label)
						: row.type === 'identifiers'
							? row.values
							: row.type === 'text'
								? [row.text]
								: []
		);
		fieldLabels.clear();
		for (const label of labels) fieldLabels.add(label);
		return () => fieldLabels.clear();
	});

	/** A host's tier chip names a Network Tier tag the host holds, which its row then leaves out. */
	function tierLabels(): string[] {
		return tier?.tagged ? [tier.chip.label] : [];
	}

	// Dragging moves a row before or after another in this block; the type's whole order is saved.
	let draggingId = $state<string | null>(null);
	let dropTarget = $state<{ id: string; position: 'before' | 'after' } | null>(null);
	let blockEl = $state<HTMLElement>();
	/**
	 * While a row moves, every row shows its name alone, so the order is what there is to read: a
	 * drag in progress, or a handle that moved its row with the arrow keys and still has focus.
	 * Set a frame after the drag starts: changing the dragged element's contents inside
	 * `dragstart` can cancel the drag.
	 */
	let namesOnly = $state(false);

	function drop(id: string, targetId: string, position: 'before' | 'after') {
		if (described) moveRow(described.key, described.defaults, id, targetId, position);
	}

	/** What the pointer carries while a row is dragged: the row's name, as the rows then show it. */
	let dragPreviewEl = $state<HTMLElement>();

	function handleDragStart(event: DragEvent, id: string, label: string) {
		draggingId = id;
		if (event.dataTransfer) {
			event.dataTransfer.effectAllowed = 'move';
			event.dataTransfer.setData('text/plain', id);
			// The browser takes its picture of the drag now, before the values collapse, so the row
			// itself would be carried with them. Written directly: a state change renders too late.
			if (dragPreviewEl) {
				// eslint-disable-next-line svelte/no-dom-manipulating -- the preview element holds no Svelte content
				dragPreviewEl.textContent = label;
				event.dataTransfer.setDragImage(dragPreviewEl, 12, dragPreviewEl.offsetHeight / 2);
			}
		}
		requestAnimationFrame(() => {
			if (draggingId) namesOnly = true;
		});
	}

	function handleDragOver(event: DragEvent, id: string) {
		if (!draggingId) return;
		event.preventDefault();
		if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
		const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
		const position = event.clientY < rect.top + rect.height / 2 ? 'before' : 'after';
		dropTarget = { id, position };
	}

	function handleDrop(event: DragEvent) {
		if (!draggingId) return;
		event.preventDefault();
		if (dropTarget) drop(draggingId, dropTarget.id, dropTarget.position);
		clearDrag();
	}

	function clearDrag() {
		draggingId = null;
		dropTarget = null;
		namesOnly = false;
	}

	/** ArrowUp and ArrowDown on a row's handle move it one row, and keep focus on its handle. */
	async function handleKey(event: KeyboardEvent, id: string) {
		if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
		event.preventDefault();
		const index = rows.findIndex((row) => row.field.id === id);
		const up = event.key === 'ArrowUp';
		const target = rows[index + (up ? -1 : 1)];
		if (!target) return;
		namesOnly = true;
		drop(id, target.field.id, up ? 'before' : 'after');
		await tick();
		blockEl?.querySelector<HTMLButtonElement>(`[data-row-handle="${id}"]`)?.focus();
		// Moving the row's element can blur its handle on the way, which showed the values again.
		namesOnly = true;
	}
</script>

{#if rows.length > 0 || children}
	<!-- The drag's picture (`handleDragStart`). Off screen at the body's level, where no pane clips it:
	     the browser can only picture an element that is laid out. -->
	<div
		bind:this={dragPreviewEl}
		use:moveInto={document.body}
		class="pointer-events-none fixed top-0 -left-[9999px] rounded-md border border-(--color-border) bg-(--color-bg-surface) px-2 py-1 text-sm whitespace-nowrap text-secondary"
		aria-hidden="true"
	></div>
	<div bind:this={blockEl} class="space-y-1">
		<FieldRows>
			{#each rows as row (row.field.id)}
				{@const isTarget = dropTarget?.id === row.field.id && draggingId !== row.field.id}
				<!-- The handle shows on hover or focus; a drop line marks where the row will land. -->
				<div
					class="group relative border-y border-transparent {draggingId === row.field.id
						? 'opacity-50'
						: ''} {isTarget && dropTarget?.position === 'before'
						? 'border-t-blue-500!'
						: ''} {isTarget && dropTarget?.position === 'after' ? 'border-b-blue-500!' : ''}"
					data-row={row.field.id}
					role="listitem"
					draggable="true"
					ondragstart={(e) => handleDragStart(e, row.field.id, row.label)}
					ondragover={(e) => handleDragOver(e, row.field.id)}
					ondrop={handleDrop}
					ondragend={clearDrag}
				>
					<button
						type="button"
						class="absolute top-1/2 -left-3 -translate-y-1/2 cursor-grab rounded-sm text-tertiary opacity-0 transition-opacity group-hover:opacity-100 hover:text-primary focus-visible:opacity-100"
						data-row-handle={row.field.id}
						aria-label={inspector_moveRow({ row: row.label })}
						title={inspector_moveRow({ row: row.label })}
						onkeydown={(e) => handleKey(e, row.field.id)}
						onblur={() => {
							if (!draggingId) namesOnly = false;
						}}
					>
						<GripVertical class="h-3.5 w-3.5" />
					</button>
					<!-- One field that fails to draw shows its own error state; the panel's other rows stay. -->
					<RegionBoundary region={`inspector:field:${row.field.id}`}>
						<InfoRow label={row.label}>
							{#if !namesOnly}
								<FieldValue
									{row}
									subject={described?.subject ?? {}}
									{topology}
									{tier}
									site={edge?.site}
								/>
							{/if}
						</InfoRow>
					</RegionBoundary>
				</div>
			{/each}
			{@render children?.()}
		</FieldRows>
		{#if reordered && described}
			{@const key = described.key}
			<div class="flex justify-end">
				<button
					type="button"
					class="text-xs text-tertiary hover:text-primary"
					onclick={() => resetRowOrder(key)}
				>
					{inspector_resetRowOrder()}
				</button>
			</div>
		{/if}
	</div>
{/if}

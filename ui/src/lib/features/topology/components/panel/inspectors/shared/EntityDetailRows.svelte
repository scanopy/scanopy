<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Node } from '@xyflow/svelte';
	import type { components } from '#lib/api/schema';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import { nodeEntity, topologyLookup } from '#lib/features/topology/resolvers.ts';
	import {
		entityFields,
		fieldEntityType,
		type EntityField
	} from '#lib/shared/entity-fields/index.ts';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entities, inspectorSections } from '#lib/shared/stores/metadata.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import OsTag from '#lib/features/hosts/components/OsTag.svelte';
	import type { InspectorSection } from '../view-config';
	import { detailRows, type DetailRow } from './detail-rows';
	import FieldRows from './FieldRows.svelte';
	import { getContext } from 'svelte';
	import type { SvelteSet } from 'svelte/reactivity';
	import { FIELD_LABELS, isDetailRowField } from './selection-layout';

	type Entity = components['schemas']['EntityDiscriminants'];

	/**
	 * The selected shape's entity, described by fields from the backend field registry
	 * (`shared/entity-fields`), under its card in the Identity section. A field is left out when
	 * the card already draws it, or when it points at an entity another section of this panel
	 * shows (`shown_entity` in the section metadata).
	 */
	let {
		node,
		subject,
		topology,
		sections = [],
		allFields = false,
		leading,
		leadingLabels = [],
		children
	}: {
		/** The selected shape, whose entity the rows describe. */
		node?: Node;
		/** The entity itself, where there is no shape for it (one end of a link). */
		subject?: ReturnType<typeof nodeEntity>;
		topology: RenderableTopology;
		/** The panel's section list for this node. */
		sections?: InspectorSection[];
		/** Every single-valued field as well as the registry's summary and detail fields. */
		allFields?: boolean;
		/** Rows the registry cannot express, drawn ahead of the field rows. */
		leading?: Snippet;
		/** The values `leading` shows, so the selection's row leaves out a tag repeating one. */
		leadingLabels?: string[];
		/** Rows the registry cannot express, drawn after the field rows. */
		children?: Snippet;
	} = $props();

	/** Fields the selection's row already draws: its name, and a host's description. Every other field is a
	 *  row here, so the name and the fields each keep one style. An interface's address is drawn by
	 *  its relation rows. */
	const DRAWN_BY_CARD: Partial<Record<Entity, ReadonlySet<string>>> = {
		Host: new Set(['name', 'description']),
		Service: new Set(['name']),
		Interface: new Set(['display_name', 'ip_address_id']),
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

	let rows = $derived.by((): DetailRow[] => {
		if (!resolved) return [];
		const { entityType, entity } = resolved;
		const fields = entityFields(entityType).filter((f) => included(entityType, f));
		return detailRows(entityType, entity, fields, lookup);
	});

	// Tell the selection's row which values the rows show, so it leaves out a tag repeating one.
	// Before the DOM updates, so the row never paints the duplicate.
	const fieldLabels = getContext<SvelteSet<string> | undefined>(FIELD_LABELS);
	$effect.pre(() => {
		if (!fieldLabels) return;
		const labels = rows.flatMap((row) =>
			row.type === 'tags'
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
		for (const label of [...leadingLabels, ...labels]) fieldLabels.add(label);
		return () => fieldLabels.clear();
	});
</script>

{#if rows.length > 0 || children || leading}
	<FieldRows>
		{@render leading?.()}
		{#each rows as row (row.field.id)}
			<!-- One field that fails to draw shows its own error state; the panel's other rows stay. -->
			<RegionBoundary region={`inspector:field:${row.field.id}`}>
				<InfoRow label={row.label}>
					<span class="inline-flex flex-wrap items-center justify-end gap-1">
						{#if row.type === 'entities'}
							{@const target = fieldEntityType(row.field)!}
							{#each row.items as item (item.id)}
								<EntityTag
									entityRef={entityRef(target, item.id, item.data)}
									label={item.label}
									color={entities.getColorHelper(target).color}
								/>
							{/each}
						{:else if row.type === 'tags'}
							{#each row.tags as tag (tag.label)}
								<Tag {...tag} />
							{/each}
						{:else if row.type === 'os'}
							<OsTag os={row.os} source={row.source} />
						{:else if row.type === 'identifiers'}
							{#each row.values as value (value)}
								<CopyableValue {value} variant="inline" />
							{/each}
						{:else}
							<span class="text-sm text-primary">{row.text}</span>
						{/if}
					</span>
				</InfoRow>
			</RegionBoundary>
		{/each}
		{@render children?.()}
	</FieldRows>
{/if}

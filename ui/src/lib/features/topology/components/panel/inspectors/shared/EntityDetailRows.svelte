<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Node } from '@xyflow/svelte';
	import type { components } from '#lib/api/schema';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import { nodeEntity, topologyLookup } from '#lib/features/topology/resolvers.ts';
	import {
		entityDisplayText,
		entityFieldLabel,
		entityFields,
		fieldEntityType,
		fieldSource,
		formatFieldValue,
		resolveField,
		type EntityField
	} from '#lib/shared/entity-fields/index.ts';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entities, inspectorSections, metadataTag } from '#lib/shared/stores/metadata.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import type { TagProps } from '#lib/shared/components/data/types.ts';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import RegionBoundary from '#lib/shared/components/feedback/RegionBoundary.svelte';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import OsTag from '#lib/features/hosts/components/OsTag.svelte';
	import type { HostOs } from '#lib/features/hosts/host-os.ts';
	import type { AttributeSource } from '#lib/shared/utils/attribute-source.ts';
	import type { InspectorSection } from '../view-config';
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

	type Row =
		| {
				field: EntityField;
				label: string;
				type: 'entities';
				items: { id: string; label: string; data: object }[];
		  }
		| { field: EntityField; label: string; type: 'identifiers'; values: string[] }
		| { field: EntityField; label: string; type: 'tags'; tags: (TagProps & { label: string })[] }
		| {
				field: EntityField;
				label: string;
				type: 'os';
				os: HostOs;
				source: AttributeSource | null | undefined;
		  }
		| { field: EntityField; label: string; type: 'text'; text: string };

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

	let rows = $derived.by((): Row[] => {
		if (!resolved) return [];
		const { entityType, entity } = resolved;
		const out: Row[] = [];
		for (const field of entityFields(entityType).filter((f) => included(entityType, f))) {
			const values = resolveField(field, entity, lookup);
			if (values.length === 0) continue;
			const label = entityFieldLabel(entityType, field);
			const target = fieldEntityType(field);
			if (field.format.type === 'Entity' && target) {
				const items = values.flatMap((value) => {
					const related = value as { id?: string };
					return related?.id
						? [{ id: related.id, label: entityDisplayText(target, related), data: related }]
						: [];
				});
				if (items.length) out.push({ field, label, type: 'entities', items });
			} else if (field.format.type === 'OperatingSystem' && typeof values[0] === 'object') {
				out.push({
					field,
					label,
					type: 'os',
					os: values[0] as HostOs,
					source: fieldSource(field, entity)
				});
			} else if (field.format.type === 'Metadata') {
				// A value with type metadata is a tag everywhere else in the UI, so it is one here. One tag
				// per value: two entities reached through the field can carry the same one.
				const fixture = field.format.fixture;
				out.push({
					field,
					label,
					type: 'tags',
					tags: [...new Set(values.map(String))].map((value) => metadataTag(fixture, value))
				});
			} else if (field.format.type === 'Identifier') {
				out.push({
					field,
					label,
					type: 'identifiers',
					values: values.map((value) => formatFieldValue(field, value)).filter(Boolean)
				});
			} else {
				const text = values
					.map((value) => formatFieldValue(field, value))
					.filter(Boolean)
					.join(', ');
				if (text) out.push({ field, label, type: 'text', text });
			}
		}
		return out;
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

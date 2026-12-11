import type { components } from '#lib/api/schema';
import {
	entityDisplayText,
	entityFieldLabel,
	fieldEntityType,
	fieldSource,
	formatFieldValue,
	resolveField,
	type EntityField,
	type EntityLookup
} from '#lib/shared/entity-fields/index.ts';
import { metadataTag } from '#lib/shared/stores/metadata.ts';
import type { TagProps } from '#lib/shared/components/data/types.ts';
import type { HostOs } from '#lib/features/hosts/host-os.ts';
import type { AttributeSource } from '#lib/shared/utils/attribute-source.ts';

type Entity = components['schemas']['EntityDiscriminants'];

/** One field of the inspected entity, in the shape its row draws it. */
export type DetailRow =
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

/**
 * The rows for `fields` of one entity. A field reached through several related entities can read
 * one value more than once: a host with two IP address rows for one address (one per subnet row
 * with that range) lists the address twice. A row shows each value once, and its list is keyed
 * by the value.
 */
export function detailRows(
	entityType: Entity,
	entity: object,
	fields: EntityField[],
	lookup: EntityLookup
): DetailRow[] {
	const out: DetailRow[] = [];
	for (const field of fields) {
		const values = resolveField(field, entity, lookup);
		if (values.length === 0) continue;
		const label = entityFieldLabel(entityType, field);
		const target = fieldEntityType(field);
		if (field.format.type === 'Entity' && target) {
			const seen = new Set<string>();
			const items = values.flatMap((value) => {
				const related = value as { id?: string };
				if (!related?.id || seen.has(related.id)) return [];
				seen.add(related.id);
				return [{ id: related.id, label: entityDisplayText(target, related), data: related }];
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
			// A value with type metadata is a tag everywhere else in the UI, so it is one here.
			const fixture = field.format.fixture;
			const tags = distinct(values.map(String)).map((value) => metadataTag(fixture, value));
			out.push({ field, label, type: 'tags', tags });
		} else if (field.format.type === 'Identifier') {
			const formatted = values.map((value) => formatFieldValue(field, value)).filter(Boolean);
			out.push({ field, label, type: 'identifiers', values: distinct(formatted) });
		} else {
			const text = values
				.map((value) => formatFieldValue(field, value))
				.filter(Boolean)
				.join(', ');
			if (text) out.push({ field, label, type: 'text', text });
		}
	}
	return out;
}

function distinct(values: string[]): string[] {
	return [...new Set(values)];
}

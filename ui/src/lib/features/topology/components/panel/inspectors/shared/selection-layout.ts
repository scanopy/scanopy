import type { EntityField } from '#lib/shared/entity-fields/index.ts';

/** Context key `SelectionBlock` sets: field rows below sit under an entity row's 28px icon slot. */
export const UNDER_ENTITY_ICON = Symbol('under-entity-icon');

/**
 * Context key `SelectionBlock` sets: the labels its field rows show, which `EntityDetailRows`
 * fills. The selection's row leaves out a tag with one of these labels (an interface's Down
 * status, a subnet's type), so a value shows once, as a field.
 */
export const FIELD_LABELS = Symbol('field-labels');

/**
 * Entity types drawn in full with every single-valued field as well as the registry's summary and
 * detail fields: an interface is inspected for its counters and identifiers, a host for every
 * device fact a scan or the user recorded. Shared by a selected
 * node and an edge's end, so a type reads the same in both.
 */
export const ALL_FIELDS_TYPES: ReadonlySet<string> = new Set(['Interface', 'Host']);

/**
 * Whether a registry field is a row under the entity, before what the card draws and what other
 * sections show are taken out. A list of related entities (a VLAN's interfaces) is shown, where it
 * has room; the hover tooltip leaves it out. `allFields` adds every single-valued field. A list of
 * plain values (an interface's learned MACs) can run to hundreds, so only a summary or detail one
 * is a row.
 */
export function isDetailRowField(
	field: Pick<EntityField, 'many' | 'format' | 'summary' | 'detail'>,
	allFields: boolean
): boolean {
	const relatedList = field.many && field.format.type === 'Entity';
	return relatedList || field.summary || field.detail || (allFields && !field.many);
}

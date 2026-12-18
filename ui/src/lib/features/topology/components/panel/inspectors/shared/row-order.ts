import { get } from 'svelte/store';
import { persisted } from '#lib/shared/stores/persisted.ts';
import { mergeStoredOrder, moveIdTo } from '#lib/shared/utils/stored-order.ts';

/**
 * The order the viewer dragged each type's inspector rows into, keyed by `rowOrderKey`: one
 * order for every entity of a type, in the app and in a share link's viewer. Each order lists
 * registry field ids (`EntityField.id`), the one source of row ids. A type the viewer never
 * reordered has no entry.
 */
export const inspectorRowOrders = persisted<Record<string, string[]>>(
	'scanopy_topology_inspector_row_order',
	{},
	parseRowOrders
);

/** The key a type's rows are ordered under: an entity type, or `edge:<EdgeType>` for an edge. */
export function rowOrderKey(type: { entity: string } | { edge: string }): string {
	return 'edge' in type ? `edge:${type.edge}` : type.entity;
}

/**
 * A type's field ids in the viewer's order: `defaults` (the registry's order) with the saved
 * order folded on, so a field the backend added lands after its default predecessor and a field
 * it removed drops out.
 */
export function rowOrder(
	orders: Record<string, string[]>,
	key: string,
	defaults: string[]
): string[] {
	return mergeStoredOrder(defaults, orders[key]);
}

/** `rows` sorted by `order`, the position of each row's field id. */
export function sortRows<R extends { field: { id: string } }>(rows: R[], order: string[]): R[] {
	const index = new Map(order.map((id, i) => [id, i]));
	const rank = (row: R) => index.get(row.field.id) ?? Number.POSITIVE_INFINITY;
	return [...rows].sort((a, b) => rank(a) - rank(b));
}

/** Drop row `id` before or after `targetId`, saving the type's whole order. */
export function moveRow(
	key: string,
	defaults: string[],
	id: string,
	targetId: string,
	position: 'before' | 'after'
): void {
	const current = rowOrder(get(inspectorRowOrders), key, defaults);
	const next = moveIdTo(current, id, targetId, position);
	if (next === current) return;
	inspectorRowOrders.update((orders) => ({ ...orders, [key]: next }));
}

/** Put the type's rows back in the registry's order. */
export function resetRowOrder(key: string): void {
	inspectorRowOrders.update((orders) =>
		Object.fromEntries(Object.entries(orders).filter(([k]) => k !== key))
	);
}

/** The stored orders, keeping only entries that are lists of strings. */
export function parseRowOrders(raw: unknown): Record<string, string[]> {
	if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
	const out: Record<string, string[]> = {};
	for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
		if (Array.isArray(value)) out[key] = value.filter((v): v is string => typeof v === 'string');
	}
	return out;
}

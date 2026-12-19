/**
 * A viewer's saved order of ids (table columns, column headings, inspector rows), kept in step
 * with the ids that exist now.
 */

/**
 * A stored order folded onto the ids that exist now: ids no longer in `defaults` are dropped, and
 * an id the stored order never knew about goes straight after its nearest default-order
 * predecessor, wherever the user has since moved that one. Its default index would mean nothing
 * in an order the user rearranged. A renamed id is a removed id plus an added one.
 */
export function mergeStoredOrder(defaults: string[], stored: string[] | undefined): string[] {
	const known = new Set(defaults);
	const order = [...new Set(stored ?? [])].filter((id) => known.has(id));
	const placed = new Set(order);

	defaults.forEach((id, index) => {
		if (placed.has(id)) return;
		const anchor = defaults
			.slice(0, index)
			.reverse()
			.find((candidate) => placed.has(candidate));
		order.splice(anchor === undefined ? 0 : order.indexOf(anchor) + 1, 0, id);
		placed.add(id);
	});
	return order;
}

/** Drop `id` before or after `targetId`. Returns `order` unchanged when either is missing. */
export function moveIdTo(
	order: string[],
	id: string,
	targetId: string,
	position: 'before' | 'after'
): string[] {
	if (id === targetId || !order.includes(id) || !order.includes(targetId)) return order;
	const without = order.filter((candidate) => candidate !== id);
	const targetIndex = without.indexOf(targetId);
	without.splice(position === 'before' ? targetIndex : targetIndex + 1, 0, id);
	return without;
}

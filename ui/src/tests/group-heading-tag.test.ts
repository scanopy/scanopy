import { describe, it, expect } from 'vitest';
import { groupTag } from '#lib/shared/components/data/controls/grouping.ts';
import type { FieldConfig } from '#lib/shared/components/data/types.ts';

interface Row {
	id: string;
	priority: string;
	tags: string[];
}

const rows: Row[] = [
	{ id: 'a', priority: 'Critical', tags: ['x', 'y'] },
	{ id: 'b', priority: 'Critical', tags: ['z'] }
];

const field = (getItems?: (row: Row) => { id: string; label?: string }[]): FieldConfig<Row> =>
	({
		key: 'priority',
		label: 'Priority',
		type: 'string',
		getValue: (row: Row) => row.priority,
		display: getItems ? { getItems } : undefined
	}) as unknown as FieldConfig<Row>;

describe('group headings', () => {
	it('show the chip a field draws its value as', () => {
		const tag = groupTag(
			field((row) => [{ id: row.priority, label: row.priority, color: 'Red' as const }]),
			rows
		);
		expect(tag?.label).toBe('Critical');
	});

	it('stay text for a field drawn as text, or as several chips', () => {
		expect(groupTag(field(), rows)).toBeNull();
		expect(
			groupTag(
				field((row) => row.tags.map((t) => ({ id: t, label: t }))),
				rows
			)
		).toBeNull();
		expect(
			groupTag(
				field((row) => [{ id: row.priority }]),
				rows
			)
		).toBeNull();
		expect(groupTag(undefined, rows)).toBeNull();
	});
});

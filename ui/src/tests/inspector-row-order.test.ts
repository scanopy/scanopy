import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { get } from 'svelte/store';
import { mergeStoredOrder } from '#lib/shared/utils/stored-order.ts';

vi.mock('$app/env', () => ({ browser: true }));

/**
 * A viewer's saved row order outlives the registry it was saved against: fields get added,
 * removed and renamed between releases. The saved order has to keep applying to the fields that
 * still exist, and never break the inspector.
 */
describe('mergeStoredOrder against a changed registry', () => {
	const saved = ['os', 'name', 'vendor', 'site'];

	it('places an added field after its default predecessor, wherever the viewer moved it', () => {
		// `model` follows `vendor` in the registry; the viewer had moved `vendor` third.
		expect(mergeStoredOrder(['name', 'vendor', 'model', 'os', 'site'], saved)).toEqual([
			'os',
			'name',
			'vendor',
			'model',
			'site'
		]);
	});

	it('puts an added field with no placed predecessor first', () => {
		expect(mergeStoredOrder(['serial', 'name', 'vendor', 'os', 'site'], saved)).toEqual([
			'serial',
			'os',
			'name',
			'vendor',
			'site'
		]);
	});

	it('drops a removed field and keeps the rest of the saved order', () => {
		expect(mergeStoredOrder(['name', 'os', 'site'], saved)).toEqual(['os', 'name', 'site']);
	});

	it('treats a renamed field as removed plus added', () => {
		// `vendor` became `manufacturer` at the same registry position.
		expect(mergeStoredOrder(['name', 'manufacturer', 'os', 'site'], saved)).toEqual([
			'os',
			'name',
			'manufacturer',
			'site'
		]);
	});

	it('ignores duplicate ids in a saved order', () => {
		expect(mergeStoredOrder(['a', 'b'], ['b', 'b', 'a'])).toEqual(['b', 'a']);
	});
});

describe('inspector row order store', () => {
	let backing: Map<string, string>;
	const KEY = 'scanopy_topology_inspector_row_order';

	beforeEach(() => {
		backing = new Map();
		vi.stubGlobal('localStorage', {
			getItem: (k: string) => backing.get(k) ?? null,
			setItem: (k: string, v: string) => void backing.set(k, v)
		});
		vi.resetModules();
	});
	afterEach(() => vi.unstubAllGlobals());

	const load = () =>
		import('#lib/features/topology/components/panel/inspectors/shared/row-order.ts');

	it('keeps a dragged order across a reload and drops it on reset', async () => {
		const first = await load();
		first.moveRow('Host', ['a', 'b', 'c'], 'c', 'a', 'before');

		vi.resetModules();
		const second = await load();
		expect(second.rowOrder(get(second.inspectorRowOrders), 'Host', ['a', 'b', 'c'])).toEqual([
			'c',
			'a',
			'b'
		]);

		second.resetRowOrder('Host');
		vi.resetModules();
		const third = await load();
		expect(get(third.inspectorRowOrders)).toEqual({});
	});

	it('keeps each type apart, so an edge type and an entity type order independently', async () => {
		const { moveRow, inspectorRowOrders, rowOrderKey } = await load();
		moveRow(rowOrderKey({ edge: 'PhysicalLink' }), ['a', 'b'], 'b', 'a', 'before');
		expect(get(inspectorRowOrders)).toEqual({ 'edge:PhysicalLink': ['b', 'a'] });
	});

	it.each([
		['not JSON', '{oops'],
		['an array', '["Host"]'],
		['a number', '42'],
		['an entry that is not a list', '{"Host": "name"}']
	])('falls back to the registry order when the saved blob is %s', async (_, blob) => {
		backing.set(KEY, blob);
		const { rowOrder, inspectorRowOrders } = await load();
		expect(rowOrder(get(inspectorRowOrders), 'Host', ['a', 'b'])).toEqual(['a', 'b']);
	});

	it('keeps the string ids of a list with foreign entries', async () => {
		backing.set(KEY, JSON.stringify({ Host: ['b', 7, null, 'a', 'bogus_field'] }));
		const { rowOrder, inspectorRowOrders } = await load();
		expect(rowOrder(get(inspectorRowOrders), 'Host', ['a', 'b'])).toEqual(['b', 'a']);
	});

	it('sorts rows by the order and leaves rows it does not name at the end', async () => {
		const { sortRows } = await load();
		const row = (id: string) => ({ field: { id } });
		expect(sortRows([row('a'), row('x'), row('b')], ['b', 'a']).map((r) => r.field.id)).toEqual([
			'b',
			'a',
			'x'
		]);
	});
});

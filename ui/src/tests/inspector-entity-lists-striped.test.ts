import { describe, expect, it } from 'vitest';
import { parse } from 'svelte/compiler';

/**
 * Every list of entity rows in the topology inspector stripes alternate rows (`striped-rows`), so
 * a list added later reads like every other one. A list is an `{#each}` block that draws
 * `EntityDisplayWrapper`; it passes when some element around it carries the class.
 */
const sources = import.meta.glob(
	'../lib/features/topology/components/panel/inspectors/**/*.svelte',
	{ query: '?raw', import: 'default', eager: true }
) as Record<string, string>;

interface Node {
	type?: string;
	name?: string;
	attributes?: { type: string; name?: string; value?: unknown }[];
	start?: number;
	[key: string]: unknown;
}

function isStriped(node: Node): boolean {
	if (node.type !== 'RegularElement') return false;
	const cls = node.attributes?.find((a) => a.type === 'Attribute' && a.name === 'class');
	const parts = Array.isArray(cls?.value) ? (cls.value as { type: string; data?: string }[]) : [];
	return parts.some((part) => part.type === 'Text' && /\bstriped-rows\b/.test(part.data ?? ''));
}

/** Whether the block's own items are entity rows: a nested `{#each}` or striped list inside an
 *  item is a list of its own, judged on its own. */
function drawsEntityRow(node: unknown): boolean {
	if (!node || typeof node !== 'object') return false;
	const n = node as Node;
	if (n.type === 'Component' && n.name === 'EntityDisplayWrapper') return true;
	if (n.type === 'EachBlock' || isStriped(n)) return false;
	return Object.values(n).some((value) =>
		Array.isArray(value) ? value.some(drawsEntityRow) : drawsEntityRow(value)
	);
}

/** Offsets of `{#each}` blocks drawing entity rows with no striped element around them. */
function unstripedLists(node: unknown, striped = false, found: number[] = []): number[] {
	if (!node || typeof node !== 'object') return found;
	const n = node as Node;
	const inside = striped || isStriped(n);
	if (n.type === 'EachBlock' && !inside && drawsEntityRow(n.body)) found.push(n.start ?? -1);
	for (const value of Object.values(n)) {
		if (Array.isArray(value)) value.forEach((child) => unstripedLists(child, inside, found));
		else if (value && typeof value === 'object') unstripedLists(value, inside, found);
	}
	return found;
}

describe('inspector entity lists', () => {
	it('finds the inspector components', () => {
		expect(Object.keys(sources).length).toBeGreaterThan(10);
	});

	it.each(Object.entries(sources))('%s stripes every list of entity rows', (_path, source) => {
		const ast = parse(source, { modern: true });
		const lines = unstripedLists(ast.fragment).map(
			(offset) => source.slice(0, offset).split('\n').length
		);
		expect(lines, 'lines of unstriped {#each} lists').toEqual([]);
	});
});

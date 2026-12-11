import { describe, expect, it } from 'vitest';
import { parse } from 'svelte/compiler';

/**
 * Every list in the topology inspector alternates row colors, so a list added later reads like
 * every other one. A list is any `{#each}` block, and any label/value `InfoRow`: each must sit
 * inside a striped container (an element with the `striped-rows` class, or `FieldRows`).
 *
 * An `{#each}` that draws no rows (inline tags, one section per group) is exempt when a comment
 * directly before it says so: `<!-- stripe-exempt: why -->`. The reason is required. The same comment
 * before a `{#snippet}` marks rows another component renders inside its own striped container.
 */
const sources = import.meta.glob(
	'../lib/features/topology/components/panel/inspectors/**/*.svelte',
	{ query: '?raw', import: 'default', eager: true }
) as Record<string, string>;

const EXEMPT = /^\s*stripe-exempt:\s*\S/;

interface Node {
	type?: string;
	name?: string;
	data?: string;
	attributes?: { type: string; name?: string; value?: unknown }[];
	start?: number;
	[key: string]: unknown;
}

function isStriped(node: Node): boolean {
	if (node.type === 'Component' && node.name === 'FieldRows') return true;
	if (node.type !== 'RegularElement') return false;
	const cls = node.attributes?.find((a) => a.type === 'Attribute' && a.name === 'class');
	const parts = Array.isArray(cls?.value) ? (cls.value as { type: string; data?: string }[]) : [];
	return parts.some((part) => part.type === 'Text' && /\bstriped-rows\b/.test(part.data ?? ''));
}

function isBlankText(node: Node): boolean {
	return node.type === 'Text' && !(node.data ?? '').trim();
}

/** Offsets of lists and field rows with no striped container around them. */
function unstriped(node: unknown, striped = false, exempt = false, found: number[] = []): number[] {
	if (!node || typeof node !== 'object') return found;
	const n = node as Node;
	const inside = striped || isStriped(n);
	const isList = n.type === 'EachBlock' || (n.type === 'Component' && n.name === 'InfoRow');
	if (isList && !inside && !exempt) found.push(n.start ?? -1);
	for (const value of Object.values(n)) {
		if (Array.isArray(value)) {
			// The comment before an `{#each}` in the same fragment exempts it.
			let previous: Node | null = null;
			for (const child of value as Node[]) {
				const marked = previous?.type === 'Comment' && EXEMPT.test(previous.data ?? '');
				if (marked && child?.type === 'SnippetBlock') unstriped(child, true, false, found);
				else unstriped(child, inside, marked && child?.type === 'EachBlock', found);
				if (child && typeof child === 'object' && !isBlankText(child)) previous = child;
			}
		} else if (value && typeof value === 'object') unstriped(value, inside, false, found);
	}
	return found;
}

function lines(source: string): number[] {
	return unstriped(parse(source, { modern: true }).fragment).map(
		(offset) => source.slice(0, offset).split('\n').length
	);
}

describe('inspector lists', () => {
	it('finds the inspector components', () => {
		expect(Object.keys(sources).length).toBeGreaterThan(10);
	});

	it.each(Object.entries(sources))('%s stripes every list', (_path, source) => {
		expect(lines(source), 'lines of unstriped lists or field rows').toEqual([]);
	});

	it('catches an unstriped list of plain rows and accepts an exempted one', () => {
		const rows = '{#each xs as x}<div>{x}</div>{/each}';
		expect(lines(`<ul>${rows}</ul>`)).toEqual([1]);
		expect(lines(`<ul class="striped-rows">${rows}</ul>`)).toEqual([]);
		expect(lines(`<p><!-- stripe-exempt: inline tags -->\n${rows}</p>`)).toEqual([]);
		expect(lines(`<p><!-- stripe-exempt: -->\n${rows}</p>`)).toEqual([2]);
		expect(lines('<div><InfoRow label="a">b</InfoRow></div>')).toEqual([1]);
		expect(lines('<FieldRows><InfoRow label="a">b</InfoRow></FieldRows>')).toEqual([]);
	});
});

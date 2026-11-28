import { describe, expect, it } from 'vitest';
import { parse } from 'svelte/compiler';

/**
 * Text at a component's top level, outside any element or block, renders as-is wherever the
 * component is used. A component draws its text inside markup, so loose text there is code or
 * prose that landed outside `<script>` by mistake (an edit that pasted a comment and a `$derived`
 * after the closing tag showed it verbatim in the inspector).
 */
const sources = import.meta.glob('../lib/**/*.svelte', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

function strayText(source: string): string[] {
	const ast = parse(source, { modern: true });
	return ast.fragment.nodes
		.filter((node) => node.type === 'Text' && node.data.trim().length > 0)
		.map((node) => (node as { data: string }).data.trim().slice(0, 80));
}

describe('svelte components', () => {
	it('finds components', () => {
		expect(Object.keys(sources).length).toBeGreaterThan(100);
	});

	it.each(Object.entries(sources))('%s has no loose top-level text', (_path, source) => {
		expect(strayText(source)).toEqual([]);
	});

	it('catches code pasted after the script', () => {
		expect(
			strayText('<script>let a = 1;</script>\n// note let b = $derived(a);<p>x</p>')
		).toHaveLength(1);
		expect(strayText('<script>let a = 1;</script>\n<p>{a}</p>\n')).toEqual([]);
	});
});

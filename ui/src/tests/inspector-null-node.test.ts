import { describe, expect, it } from 'vitest';

/**
 * The selected node turns null when the selection clears, before the panel unmounts the inspector,
 * and a query can call back into a section after that. A section that reads `node.data` without a
 * guard throws then (`Cannot read properties of null (reading 'data')`). Every read is guarded:
 * `node?.data`, or within an expression that checks `node` first.
 */
const sources = import.meta.glob(
	'../lib/features/topology/components/panel/inspectors/{sections,nodes}/*.svelte',
	{ query: '?raw', import: 'default', eager: true }
) as Record<string, string>;

/** Lines reading `node.data` whose enclosing statement doesn't check `node` first. */
function unguardedReads(source: string): number[] {
	const script = source.split('</script>')[0];
	const lines = script.split('\n');
	const found: number[] = [];
	lines.forEach((line, i) => {
		if (!/\bnode\.data\b/.test(line)) return;
		// The statement so far: back to the line that opens it.
		let start = i;
		while (start > 0 && !/^\t(let|const|function|\$effect)\b/.test(lines[start])) start--;
		const statement = lines.slice(start, i + 1).join('\n');
		if (!/(!!node|node \?|node &&|!node\b|if \(!node)/.test(statement)) found.push(i + 1);
	});
	return found;
}

describe('inspector sections', () => {
	it('finds the sections', () => {
		expect(Object.keys(sources).length).toBeGreaterThan(5);
	});

	it.each(Object.entries(sources))('%s guards every read of the selected node', (_p, source) => {
		expect(unguardedReads(source)).toEqual([]);
	});

	it('catches an unguarded read', () => {
		const bad = '<script>\n\tlet subject = $derived(nodeEntity(node.data, topology));\n</script>';
		const good =
			'<script>\n\tlet subject = $derived(node ? nodeEntity(node.data, topology) : null);\n</script>';
		expect(unguardedReads(bad)).toEqual([2]);
		expect(unguardedReads(good)).toEqual([]);
	});
});

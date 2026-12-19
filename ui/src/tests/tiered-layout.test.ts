import { describe, it, expect } from 'vitest';
import { placeTiers, type TierPlacement } from '#lib/features/topology/layout/tiered-layout.ts';

const card = { width: 250, height: 120 };

/** A core switch, `switches` switches under it, and `leaves` hosts under each switch. */
function tree(switches: number, leaves: number) {
	const roots = ['core'];
	const tiers = new Map<string, TierPlacement>([['core', { rank: 0 }]]);
	for (let s = 0; s < switches; s++) {
		roots.push(`sw${s}`);
		tiers.set(`sw${s}`, { rank: 1, parent: 'core' });
		for (let l = 0; l < leaves; l++) {
			roots.push(`h${s}-${l}`);
			tiers.set(`h${s}-${l}`, { rank: 2, parent: `sw${s}` });
		}
	}
	const sizes = new Map(roots.map((id) => [id, card]));
	return { roots, tiers, sizes };
}

function bounds(placed: Map<string, { x: number; y: number }>) {
	const xs = [...placed.values()].map((p) => p.x);
	const ys = [...placed.values()].map((p) => p.y);
	return {
		width: Math.max(...xs) + card.width - Math.min(...xs),
		height: Math.max(...ys) + card.height - Math.min(...ys)
	};
}

function overlaps(placed: Map<string, { x: number; y: number }>): boolean {
	const boxes = [...placed.values()];
	return boxes.some((a, i) =>
		boxes
			.slice(i + 1)
			.some(
				(b) =>
					a.x < b.x + card.width &&
					b.x < a.x + card.width &&
					a.y < b.y + card.height &&
					b.y < a.y + card.height
			)
	);
}

describe('placeTiers', () => {
	it('puts each tier below the one above it and keeps a switch over its hosts', () => {
		const { roots, tiers, sizes } = tree(3, 4);
		const placed = placeTiers(roots, tiers, sizes, 16 / 9);
		expect(overlaps(placed)).toBe(false);
		for (let s = 0; s < 3; s++) {
			const sw = placed.get(`sw${s}`)!;
			expect(sw.y).toBeGreaterThan(placed.get('core')!.y);
			const hosts = [0, 1, 2, 3].map((l) => placed.get(`h${s}-${l}`)!);
			for (const host of hosts) expect(host.y).toBeGreaterThan(sw.y);
			// The switch sits within the horizontal span of its own hosts.
			const left = Math.min(...hosts.map((h) => h.x));
			const right = Math.max(...hosts.map((h) => h.x)) + card.width;
			expect(sw.x).toBeGreaterThanOrEqual(left - card.width);
			expect(sw.x + card.width).toBeLessThanOrEqual(right + card.width);
		}
	});

	it('fills a wide screen instead of stacking a star into a column (#865)', () => {
		// One switch with 30 directly attached hosts: a single wide row before wrapping.
		const roots = ['core', ...Array.from({ length: 30 }, (_, i) => `ap${i}`)];
		const tiers = new Map<string, TierPlacement>([['core', { rank: 0 }]]);
		for (const id of roots.slice(1)) tiers.set(id, { rank: 1, parent: 'core' });
		const sizes = new Map(roots.map((id) => [id, card]));
		for (const aspect of [16 / 9, 16 / 10]) {
			const placed = placeTiers(roots, tiers, sizes, aspect);
			const { width, height } = bounds(placed);
			expect(overlaps(placed)).toBe(false);
			expect(Math.abs(width / height / aspect - 1)).toBeLessThan(0.3);
		}
	});

	it('follows the pane shape: a portrait pane gets a narrower layout than a wide one', () => {
		const { roots, tiers, sizes } = tree(6, 5);
		const wide = bounds(placeTiers(roots, tiers, sizes, 2));
		const tall = bounds(placeTiers(roots, tiers, sizes, 0.6));
		expect(wide.width / wide.height).toBeGreaterThan(tall.width / tall.height);
	});

	it('places untiered roots after the tiered trees, and a parent in the same row as a root of its own', () => {
		const roots = ['a', 'b', 'loose'];
		const tiers = new Map<string, TierPlacement>([
			['a', { rank: 0 }],
			// Parent in the same row: not hung under it.
			['b', { rank: 0, parent: 'a' }]
		]);
		const sizes = new Map(roots.map((id) => [id, card]));
		const placed = placeTiers(roots, tiers, sizes, 16 / 9);
		expect(placed.get('b')!.y).toBe(placed.get('a')!.y);
		expect(placed.size).toBe(3);
		expect(overlaps(placed)).toBe(false);
	});

	it('keeps a secondary root beside the root when every switch hangs under the root', () => {
		// As the server sends a core pair: both in row 0, neither with a parent, and each
		// distribution switch's root port facing core1, so core2 has nothing under it.
		const roots: string[] = ['core1', 'core2'];
		const tiers = new Map<string, TierPlacement>([
			['core1', { rank: 0 }],
			['core2', { rank: 0 }]
		]);
		for (let d = 0; d < 24; d++) {
			roots.push(`dist${d}`);
			tiers.set(`dist${d}`, { rank: 1, parent: 'core1' });
			for (let h = 0; h < 6; h++) {
				roots.push(`dist${d}-h${h}`);
				tiers.set(`dist${d}-h${h}`, { rank: 2, parent: `dist${d}` });
			}
		}
		const sizes = new Map(roots.map((id) => [id, card]));

		for (const aspect of [16 / 9, 1, 0.75]) {
			const placed = placeTiers(roots, tiers, sizes, aspect);
			expect(placed.get('core2')!.y).toBe(placed.get('core1')!.y);
			expect(overlaps(placed)).toBe(false);
		}
	});

	it('keeps a switch tagged into the top row beside the cores, with each core tree under its core', () => {
		// Two cores, each over eight distribution switches with hosts. One access switch under
		// dist0 is tagged Core: rank 0, with its spanning tree parent still dist0.
		const roots: string[] = ['core1', 'core2'];
		const tiers = new Map<string, TierPlacement>([
			['core1', { rank: 0 }],
			['core2', { rank: 0, parent: 'core1' }]
		]);
		for (let d = 0; d < 16; d++) {
			const core = d % 2 ? 'core2' : 'core1';
			roots.push(`dist${d}`);
			tiers.set(`dist${d}`, { rank: 1, parent: core });
			for (let h = 0; h < 6; h++) {
				roots.push(`dist${d}-h${h}`);
				tiers.set(`dist${d}-h${h}`, { rank: 2, parent: `dist${d}` });
			}
		}
		roots.push('promoted', 'promoted-h');
		tiers.set('promoted', { rank: 0, parent: 'dist0' });
		tiers.set('promoted-h', { rank: 1, parent: 'promoted' });
		const sizes = new Map(roots.map((id) => [id, card]));

		for (const aspect of [16 / 9, 1, 0.75]) {
			const placed = placeTiers(roots, tiers, sizes, aspect);
			const top = placed.get('core1')!.y;
			expect(placed.get('core2')!.y).toBe(top);
			expect(placed.get('promoted')!.y).toBe(top);
			expect(placed.get('promoted-h')!.y).toBeGreaterThan(top);
			for (let d = 0; d < 16; d++) expect(placed.get(`dist${d}`)!.y).toBeGreaterThan(top);
			expect(overlaps(placed)).toBe(false);
		}
	});

	it('gives no position to a root with no size', () => {
		const placed = placeTiers(['a', 'b'], new Map(), new Map([['a', card]]), 1.6);
		expect([...placed.keys()]).toEqual(['a']);
	});
});

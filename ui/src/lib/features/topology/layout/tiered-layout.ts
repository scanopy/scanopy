/**
 * Tiered layout: root containers in rows top to bottom by the tier the server gives each host
 * (`TopologyData.host_tiers`), each host's children in one block directly beneath it, so the block
 * under a switch is everything that depends on it.
 *
 * A block lays its children out left to right and wraps them onto a new line when a line reaches
 * the target width. The target width is the one, of a few tried, whose whole layout comes closest
 * to the screen's aspect. Switches with children of their own come before the hosts with none.
 * Tops of one tree (a core pair, or a switch tagged up beside them) share a line, so a row tag
 * keeps its switch in that row instead of wrapping it under the tree.
 * Roots with no tier (no link to anything) follow the tiered blocks as blocks of their own.
 */

import type { Point, Size } from './ring-layout';

/** A root container's place in the hierarchy. */
export interface TierPlacement {
	/** The row, 0 at the top. */
	rank: number;
	/** The root container this one hangs under, if any. */
	parent?: string;
	/**
	 * Where it goes among its parent's children, lowest first: the position of the parent's port
	 * it links to. Unset sorts last.
	 */
	order?: number;
}

const GAP_X = 50;
// Room between a card and the line of cards under it for the links between them to be followed.
const GAP_Y = 125;
const PADDING = 25;
const SNAP = 25;

/**
 * Multiples of the square-ish width tried as the line width: 0.25 to about 6, 10% apart. Each try
 * is one linear pass over the cards, and the steps are fine enough that a row of equal cards gets
 * every line length near the right one.
 */
const WIDTH_FACTORS = Array.from({ length: 34 }, (_, i) => 0.25 * 1.1 ** i);

interface Block {
	width: number;
	height: number;
	/** Each member's position relative to the block's top left. */
	positions: Map<string, Point>;
}

/**
 * Positions for `roots` (in input order, which breaks every tie), as top-left corners. A root
 * missing from `sizes` gets no position.
 */
export function placeTiers(
	roots: readonly string[],
	tiers: ReadonlyMap<string, TierPlacement>,
	sizes: ReadonlyMap<string, Size>,
	aspect: number
): Map<string, Point> {
	const present = roots.filter((id) => sizes.has(id));
	if (present.length === 0) return new Map();
	const order = new Map(present.map((id, i) => [id, i]));
	const size = (id: string) => sizes.get(id)!;

	// The forest: a root hangs under its parent when the parent is drawn and sits in a higher row.
	// Anything else, a parent in the same or a lower row included, starts a tree of its own.
	const children = new Map<string, string[]>();
	const tops: string[] = [];
	for (const id of present) {
		const tier = tiers.get(id);
		const parent = tier?.parent;
		const parentTier = parent ? tiers.get(parent) : undefined;
		if (parent && parentTier && sizes.has(parent) && parentTier.rank < tier!.rank) {
			if (!children.has(parent)) children.set(parent, []);
			children.get(parent)!.push(id);
		} else {
			tops.push(id);
		}
	}
	// A parent chain that loops back on itself has no top; break it at its first member.
	const reached = new Set<string>();
	const reach = (id: string) => {
		const stack = [id];
		while (stack.length > 0) {
			const next = stack.pop()!;
			if (reached.has(next)) continue;
			reached.add(next);
			stack.push(...(children.get(next) ?? []));
		}
	};
	tops.forEach(reach);
	for (const id of present) {
		if (reached.has(id)) continue;
		for (const kids of children.values()) {
			const at = kids.indexOf(id);
			if (at >= 0) kids.splice(at, 1);
		}
		tops.push(id);
		reach(id);
	}

	const hasChildren = (id: string) => (children.get(id)?.length ?? 0) > 0;
	// Switches first, then the hosts with nothing under them; within each, by the parent's port
	// they link to, then input order.
	const portOrder = (id: string) => tiers.get(id)?.order ?? Number.POSITIVE_INFINITY;
	const byRole = (a: string, b: string) =>
		Number(hasChildren(b)) - Number(hasChildren(a)) ||
		portOrder(a) - portOrder(b) ||
		order.get(a)! - order.get(b)!;
	for (const kids of children.values()) kids.sort(byRole);
	// Top rows first, tiered trees before untiered roots, then input order.
	const rankOf = (id: string) => tiers.get(id)?.rank ?? Number.MAX_SAFE_INTEGER;
	tops.sort((a, b) => rankOf(a) - rankOf(b) || byRole(a, b));

	// A top whose parent is drawn (in its own row or a lower one) shares a line with the top of
	// its parent's tree: a switch tagged Core sits beside the cores, not under their blocks.
	const topOf = new Map<string, string>();
	const subtreeArea = new Map<string, number>();
	const subtreeWidest = new Map<string, number>();
	for (const top of tops) {
		let total = 0;
		let wide = 0;
		const stack = [top];
		while (stack.length > 0) {
			const id = stack.pop()!;
			topOf.set(id, top);
			total += size(id).width * size(id).height;
			wide = Math.max(wide, size(id).width);
			stack.push(...(children.get(id) ?? []));
		}
		subtreeArea.set(top, total);
		subtreeWidest.set(top, wide);
	}
	const joined = new Map<string, string>(tops.map((top) => [top, top]));
	const find = (top: string): string => {
		let root = top;
		while (joined.get(root) !== root) root = joined.get(root)!;
		joined.set(top, root);
		return root;
	};
	// Every top in row 0 shares one line too: the server gives the root bridge and the secondary
	// root no parent, so without this a core with nothing under it wraps below the other's tree.
	const firstCore = tops.find((top) => rankOf(top) === 0);
	for (const top of tops) {
		const parent = tiers.get(top)?.parent;
		const parentTop = parent ? topOf.get(parent) : rankOf(top) === 0 ? firstCore : undefined;
		if (parentTop) {
			const [a, b] = [find(top), find(parentTop)];
			if (a !== b) joined.set(a, b);
		}
	}
	const lines = new Map<string, string[]>();
	for (const top of tops) {
		const root = find(top);
		if (!lines.has(root)) lines.set(root, []);
		lines.get(root)!.push(top);
	}
	const groups = [...lines.values()].map((members) => ({
		members,
		area: members.reduce((sum, id) => sum + subtreeArea.get(id)!, 0)
	}));

	const area = present.reduce((sum, id) => sum + size(id).width * size(id).height, 0);
	const widest = Math.max(...present.map((id) => size(id).width));
	const square = Math.sqrt(area * aspect);

	let best: { block: Block; score: number } | undefined;
	for (const factor of WIDTH_FACTORS) {
		const lineWidth = Math.max(widest, square * factor);
		const block = layoutForest(groups, children, size, subtreeArea, subtreeWidest, lineWidth);
		const score = Math.abs(Math.log(block.width / Math.max(block.height, 1) / aspect));
		if (!best || score < best.score - 1e-9) best = { block, score };
	}

	const placed = new Map<string, Point>();
	for (const [id, p] of best!.block.positions) {
		placed.set(id, {
			x: Math.round((p.x + PADDING) / SNAP) * SNAP,
			y: Math.round((p.y + PADDING) / SNAP) * SNAP
		});
	}
	return placed;
}

/**
 * Each group's tops in one line, every top's block wrapping its children to the top's share of
 * the line by area; the groups then wrap like any other blocks.
 */
function layoutForest(
	groups: { members: string[]; area: number }[],
	children: ReadonlyMap<string, string[]>,
	size: (id: string) => Size,
	subtreeArea: ReadonlyMap<string, number>,
	subtreeWidest: ReadonlyMap<string, number>,
	lineWidth: number
): Block {
	const blockOf = (id: string, lineWidth: number): Block => {
		const card = size(id);
		const kids = children.get(id) ?? [];
		if (kids.length === 0) {
			return {
				width: card.width,
				height: card.height,
				positions: new Map([[id, { x: 0, y: 0 }]])
			};
		}
		const region = wrap(
			kids.map((kid) => blockOf(kid, lineWidth)),
			lineWidth
		);
		const width = Math.max(card.width, region.width);
		const positions = new Map<string, Point>([[id, { x: (width - card.width) / 2, y: 0 }]]);
		const top = card.height + GAP_Y;
		const left = (width - region.width) / 2;
		for (const [member, p] of region.positions) {
			positions.set(member, { x: left + p.x, y: top + p.y });
		}
		return { width, height: top + region.height, positions };
	};
	const groupBlock = ({ members, area }: { members: string[]; area: number }): Block => {
		if (members.length === 1) return blockOf(members[0], lineWidth);
		const blocks = members.map((top) =>
			blockOf(top, Math.max(subtreeWidest.get(top)!, (lineWidth * subtreeArea.get(top)!) / area))
		);
		return wrap(blocks, Number.POSITIVE_INFINITY);
	};
	return wrap(groups.map(groupBlock), lineWidth);
}

/** `blocks` left to right in lines no wider than `lineWidth`, each line top-aligned. */
function wrap(blocks: Block[], lineWidth: number): Block {
	const positions = new Map<string, Point>();
	let x = 0;
	let y = 0;
	let lineHeight = 0;
	let width = 0;
	for (const block of blocks) {
		if (x > 0 && x + block.width > lineWidth) {
			y += lineHeight + GAP_Y;
			x = 0;
			lineHeight = 0;
		}
		for (const [id, p] of block.positions) positions.set(id, { x: x + p.x, y: y + p.y });
		width = Math.max(width, x + block.width);
		lineHeight = Math.max(lineHeight, block.height);
		x += block.width + GAP_X;
	}
	return { width, height: y + lineHeight, positions };
}

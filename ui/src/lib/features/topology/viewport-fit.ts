/**
 * How low the zoom floor has to be for a fit to actually fit.
 *
 * A customer report of an empty L3 Logical canvas turned out to contain its own answer in a field
 * nobody was reading against its limit: every sample in the ring sat at `scale(0.1)` — both views,
 * all four collapse levels, after eight separate fits on eight differently sized graphs. That is
 * not eight coincidences. `minZoom` was a hard-coded `0.1` and `getViewportForBounds` clamps to it,
 * so each fit computed the zoom it wanted, had it clamped away, and centred on a graph several
 * times wider than it could show. An operator sees a scatter of 25px cards with every container
 * label off-screen and reports a blank view; pressing `F` recomputes the identical clamped
 * transform, so it looks inert.
 *
 * Deriving the floor from the graph rather than fixing it at `0.1` is the fix. Kept out of
 * `BaseTopologyViewer` so the arithmetic can be tested without a browser.
 *
 * This does not make a 3,000-node fully expanded view *readable* — nothing at this layer can. It
 * makes it visible, and makes `F` do something.
 */
import type { Rect } from '@xyflow/system';
import { writable } from 'svelte/store';
import { markFocused } from './interactions';

/**
 * The floor as it was, and still the floor for any graph that already fits.
 *
 * Derived downwards only. Raising the floor for a small graph would change behaviour nobody has
 * reported as wrong.
 */
export const DEFAULT_MIN_ZOOM = 0.1;

/**
 * How far the derived floor may fall.
 *
 * Below roughly this a 250px element card is under three pixels, and the viewport stops being a
 * view of anything. A graph needing less than this is past the point where fitting it helps, so
 * the floor holds and the fit still clamps — but now it clamps at a documented limit rather than
 * at a number chosen for a much smaller estate, and `fitZoom.clampedAtFloor` says so in the export.
 */
export const ABSOLUTE_MIN_ZOOM = 0.01;

/**
 * Headroom between the derived floor and the zoom a fit asks for.
 *
 * Both come from the same bounds, but the required zoom is measured once and the floor is then fed
 * back into `getViewportForBounds`, which re-derives it. Landing them on exactly the same value
 * would leave a fit clamping or not on a rounding difference. A few per cent of slack costs nothing
 * visible and makes the outcome deterministic.
 */
const FIT_FLOOR_MARGIN = 0.95;

/**
 * The zoom floor to hand SvelteFlow, given the zoom a fit needs for the current graph.
 *
 * Never above `DEFAULT_MIN_ZOOM`, so a graph that already fits keeps exactly the behaviour it has;
 * never below `ABSOLUTE_MIN_ZOOM`, so a pathological layout cannot zoom the canvas into nothing.
 * Between those, low enough that the fit is not clamped.
 *
 * Takes the required zoom rather than computing it, so the caller can measure it with
 * `getViewportForBounds` itself — the same function that will later apply the clamp, resolving
 * padding the same way. Re-deriving that here is how the two would drift apart.
 *
 * The floor feeds both `getViewportForBounds` and d3's `scaleExtent`, so deriving the prop keeps
 * the fit and the interactive floor in agreement. Computing a viewport below the prop and pushing
 * it in would not — d3 would pull it back on the next interaction.
 */
export function zoomFloorFor(requiredZoom: number): number {
	if (!Number.isFinite(requiredZoom) || requiredZoom <= 0) return DEFAULT_MIN_ZOOM;
	// Tested against the floor before the headroom is applied, not after: a graph that fits at
	// exactly `DEFAULT_MIN_ZOOM` needs no derivation, and taking 5% off it there would lower the
	// floor for a graph that never asked.
	if (requiredZoom >= DEFAULT_MIN_ZOOM) return DEFAULT_MIN_ZOOM;
	return Math.max(requiredZoom * FIT_FLOOR_MARGIN, ABSOLUTE_MIN_ZOOM);
}

/** The parts of a flow node these bounds need. Structural, so a test needs no SvelteFlow. */
export interface BoundableNode {
	position: { x: number; y: number };
	measured?: { width?: number; height?: number };
	width?: number;
	height?: number;
	/** Set on a child; its `position` is then relative to that parent, not to the graph. */
	parentId?: string;
}

/**
 * Bounding box of a laid-out graph, in graph coordinates.
 *
 * Top-level nodes only, and that is the whole subtlety: a child's `position` is relative to its
 * parent, so folding children in mixes two coordinate spaces and drags the box towards the origin.
 * Nothing is lost by skipping them — every node is either a root container or inside one, and
 * containers carry `expandParent`, so the roots already enclose their descendants.
 *
 * Not `getNodesBounds` from `@xyflow/system`: that reads SvelteFlow's adopted internal nodes, and
 * on a view switch none of them have been adopted yet — precisely when the bounds are wanted. This
 * reads the node objects the pipeline just wrote.
 *
 * Returns `null` for a graph with nothing in it, so a caller can tell "no graph" from "a graph at
 * the origin".
 */
export function boundsOfNodes(nodes: readonly BoundableNode[]): Rect | null {
	let minX = Infinity;
	let minY = Infinity;
	let maxX = -Infinity;
	let maxY = -Infinity;
	let found = false;

	for (const node of nodes) {
		if (node.parentId) continue;
		const width = node.measured?.width ?? node.width ?? 0;
		const height = node.measured?.height ?? node.height ?? 0;
		const { x, y } = node.position;
		if (x < minX) minX = x;
		if (y < minY) minY = y;
		if (x + width > maxX) maxX = x + width;
		if (y + height > maxY) maxY = y + height;
		found = true;
	}

	if (!found) return null;
	return { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
}

/** The parts of an adopted SvelteFlow node `boundsOfAdoptedNodes` reads. */
export interface AdoptedNode {
	internals: { positionAbsolute: { x: number; y: number } };
	parentId?: string;
	measured?: { width?: number; height?: number };
	width?: number;
	height?: number;
}

/**
 * Bounding box of specific nodes, in graph coordinates, from SvelteFlow's adopted internal nodes.
 *
 * For moving the camera onto a node: search matches and the inspector's focus button. Unlike
 * `boundsOfNodes` it takes children, so it reads `positionAbsolute` rather than the parent-relative
 * `position`. Pair it with `fitBounds`, not `fitView({ nodes })`: `fitView` only queues a fit until
 * every node is measured, and the canvas's own whole-graph fit wins that race, so the camera never
 * reached the node.
 *
 * Returns `null` when none of the ids is adopted.
 */
export function boundsOfAdoptedNodes(
	ids: readonly string[],
	lookup: (id: string) => AdoptedNode | undefined
): Rect | null {
	const nodes = ids
		.map((id) => lookup(id))
		.filter((node): node is AdoptedNode => !!node)
		.map((node) => ({
			position: node.internals.positionAbsolute,
			measured: node.measured,
			width: node.width,
			height: node.height
		}));
	return boundsOfNodes(nodes);
}

/** The SvelteFlow calls `focusNodes` needs, from `useSvelteFlow()`. */
export interface FocusableFlow {
	fitBounds: (bounds: Rect, options?: { padding?: number; duration?: number }) => Promise<boolean>;
	getInternalNode: (id: string) => AdoptedNode | undefined;
}

/**
 * The least a focus frames, in graph units: a 250px element card with about a card and a gap of
 * its neighbors on each side, and the header of the container it sits in.
 *
 * Framing the node alone filled the screen with one card, at the flow's zoom ceiling. A floor on
 * the framed area, rather than a zoom cap, keeps `focusNodes` to the `fitBounds` call every caller
 * already passes (`fitBounds` takes no per-call ceiling, and a cap needs the pane size). At usual
 * pane sizes a single card lands between zoom 0.6 and 0.85, above `DETAIL_ZOOM`, so it stays in
 * full detail.
 */
export const FOCUS_MIN_EXTENT = { width: 1000, height: 650 };

/** `bounds`, grown about its center to at least `FOCUS_MIN_EXTENT` on each axis. */
export function focusFrame(bounds: Rect): Rect {
	const width = Math.max(bounds.width, FOCUS_MIN_EXTENT.width);
	const height = Math.max(bounds.height, FOCUS_MIN_EXTENT.height);
	return {
		x: bounds.x - (width - bounds.width) / 2,
		y: bounds.y - (height - bounds.height) / 2,
		width,
		height
	};
}

/**
 * A focus waiting on nodes the canvas does not draw: they sit inside a collapsed container. The
 * viewer expands the containers they sit in, and runs the focus (then `then`) once that layout
 * has rendered.
 */
export interface PendingFocus {
	ids: string[];
	then?: () => void;
}
export const pendingFocus = writable<PendingFocus | null>(null);

/** Fit the camera to those of `ids` the canvas draws, and ring them as the focused nodes. */
export function fitDrawnNodes(flow: FocusableFlow, ids: readonly string[]): void {
	const bounds = boundsOfAdoptedNodes(ids, flow.getInternalNode);
	if (bounds) {
		void flow.fitBounds(focusFrame(bounds), { padding: 0.5, duration: 300 });
		markFocused(ids);
	}
}

/**
 * Move the camera onto the given nodes: search matches, Focus buttons, multi-select focus, the
 * focus after a view change and the Z shortcut. The one place a focus sets its zoom. A node inside
 * a collapsed container opens it first (`pendingFocus`). `then` runs once the camera moves.
 */
export function focusNodes(flow: FocusableFlow, ids: readonly string[], then?: () => void): void {
	if (ids.some((id) => !flow.getInternalNode(id))) {
		pendingFocus.set({ ids: [...ids], then });
		return;
	}
	fitDrawnNodes(flow, ids);
	then?.();
}

/** The outermost container a node sits in, or the node itself when it sits in none. */
export function outermostNode(
	id: string,
	lookup: (id: string) => Pick<AdoptedNode, 'parentId'> | undefined
): string {
	let current = id;
	for (let parent = lookup(current)?.parentId; parent; parent = lookup(current)?.parentId) {
		current = parent;
	}
	return current;
}

/** The two ends of an edge, as node ids. */
interface EdgeEnds {
	source: string;
	target: string;
}

/** A flow edge, with the edges a bundle draws as one line in its data. */
export interface FocusableEdge extends EdgeEnds {
	data?: { bundleEdges?: readonly EdgeEnds[] } | Record<string, unknown>;
}

/**
 * The node ids an edge's focus action frames: the flow edge's own ends, plus every end of the
 * edges it stands for, both the originals of an aggregated edge and the members of a bundle.
 *
 * An aggregated edge already points at the collapsed containers that stand in for hidden ends.
 * Those hidden ends are not adopted, so `boundsOfAdoptedNodes` skips them and the containers
 * are framed instead.
 */
export function edgeFocusTargets(
	edge: FocusableEdge,
	originals: readonly EdgeEnds[] = []
): string[] {
	const bundled = (edge.data?.bundleEdges as readonly EdgeEnds[] | undefined) ?? [];
	const ids = new Set([edge.source, edge.target]);
	for (const member of [...originals, ...bundled]) {
		ids.add(member.source);
		ids.add(member.target);
	}
	return [...ids];
}

/**
 * Move the camera onto one end of an edge: the node the flow edge is drawn to, which is an element
 * card, a container, or the collapsed container standing in for a hidden end.
 */
export function focusEdgeEnd(flow: FocusableFlow, edge: EdgeEnds, end: 'source' | 'target'): void {
	fitDrawnNodes(flow, [edge[end]]);
}

/** Move the camera onto every end of an edge: see `edgeFocusTargets`. */
export function focusEdge(
	flow: FocusableFlow,
	edge: FocusableEdge,
	originals: readonly EdgeEnds[] = []
): void {
	fitDrawnNodes(flow, edgeFocusTargets(edge, originals));
}

/** A viewport transform: pan offset in screen pixels and zoom. */
export interface ViewportTransform {
	x: number;
	y: number;
	zoom: number;
}

/**
 * Whether the canvas still sits where the last whole-graph fit put it.
 *
 * Opening or closing the options panel changes the room a fit has, so a fitted graph is refitted
 * around it. A viewport the user has since panned, zoomed or focused is theirs to keep: selecting
 * a node or a link opens the panel, and refitting then threw the selection away at the zoom of the
 * whole graph. Half a pixel and a thousandth of the zoom absorb d3's float round trip.
 */
export function isAtFit(current: ViewportTransform, fit: ViewportTransform | null): boolean {
	if (!fit) return false;
	return (
		Math.abs(current.x - fit.x) < 0.5 &&
		Math.abs(current.y - fit.y) < 0.5 &&
		Math.abs(current.zoom - fit.zoom) <= fit.zoom * 1e-3
	);
}

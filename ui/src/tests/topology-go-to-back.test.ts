import { describe, it, expect } from 'vitest';
import { get, writable } from 'svelte/store';
import type { Node, Edge, Viewport } from '@xyflow/svelte';
import {
	canGoBack,
	goBack,
	goToNodes,
	selectNode,
	selectionTrail,
	type NavigableFlow,
	type SelectionStores
} from '#lib/features/topology/selection.ts';

/**
 * Go to selects the entity it goes to, so the map dims around it rather than around the entity the
 * inspector showed before. Back returns to that one, with its camera.
 */

function node(id: string): Node {
	return { id, position: { x: 0, y: 0 }, data: { id, node_type: 'Element' } } as Node;
}

function stores(): SelectionStores {
	return {
		selectedNode: writable<Node | null>(null),
		selectedEdge: writable<Edge | null>(null),
		selectedNodes: writable<Node[]>([])
	};
}

function flow(ids: string[]): NavigableFlow & { viewport: Viewport } {
	const nodes = new Map(ids.map((id) => [id, node(id)]));
	const f = {
		viewport: { x: 0, y: 0, zoom: 1 },
		getViewport: () => f.viewport,
		setViewport: async (v: Viewport) => {
			f.viewport = v;
			return true;
		},
		fitBounds: async () => {
			f.viewport = { x: 50, y: 50, zoom: 2 };
			return true;
		},
		getInternalNode: (id: string) =>
			nodes.has(id)
				? ({
						id,
						internals: { positionAbsolute: { x: 0, y: 0 } },
						measured: { width: 10, height: 10 }
					} as never)
				: undefined,
		getNode: (id: string) => nodes.get(id),
		getEdge: () => undefined
	};
	return f;
}

const selection = (s: SelectionStores) => ({
	node: get(s.selectedNode),
	edge: get(s.selectedEdge),
	nodes: get(s.selectedNodes)
});

describe('Go to and Back', () => {
	it('Go to selects the target, and Back restores the selection and camera before it', () => {
		const s = stores();
		const f = flow(['port', 'neighbor', 'host']);
		selectNode(f.getNode('port')!, s, { keepSearch: true });

		goToNodes(f, ['neighbor'], s);
		expect(get(s.selectedNode)?.id).toBe('neighbor');
		goToNodes(f, ['host'], s);
		expect(get(s.selectedNode)?.id).toBe('host');

		goBack(f, s);
		expect(get(s.selectedNode)?.id).toBe('neighbor');
		goBack(f, s);
		expect(get(s.selectedNode)?.id).toBe('port');
		expect(f.viewport).toEqual({ x: 0, y: 0, zoom: 1 });
		expect(canGoBack(get(selectionTrail(s)), selection(s))).toBe(false);
	});

	it('selecting something else ends the trail', () => {
		const s = stores();
		const f = flow(['port', 'neighbor', 'other']);
		selectNode(f.getNode('port')!, s, { keepSearch: true });
		goToNodes(f, ['neighbor'], s);
		expect(canGoBack(get(selectionTrail(s)), selection(s))).toBe(true);

		selectNode(f.getNode('other')!, s, { keepSearch: true });
		expect(canGoBack(get(selectionTrail(s)), selection(s))).toBe(false);

		// A Go to from there starts a new trail, back to "other" only.
		goToNodes(f, ['neighbor'], s);
		goBack(f, s);
		expect(get(s.selectedNode)?.id).toBe('other');
		expect(canGoBack(get(selectionTrail(s)), selection(s))).toBe(false);
	});
});

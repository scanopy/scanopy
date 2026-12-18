import { getContext } from 'svelte';
import { get, type Writable } from 'svelte/store';
import type { Node, Edge } from '@xyflow/svelte';
import type { TopologyNode } from './types/base';
import type { NodeDetail } from './pipeline/render-mode';
import {
	selectedNode as globalSelectedNode,
	selectedEdge as globalSelectedEdge,
	selectedNodes as globalSelectedNodes,
	editingDependencyId
} from './queries';
import { clearSearch } from './interactions';

/**
 * A user-initiated selection change that leaves the multi-selection abandons dep-edit mode:
 * picking a single node or edge, or clearing. Adding or removing a member (modifier click,
 * box select) while two or more nodes stay selected is how an edit changes members, so it
 * keeps the mode; cancelling there showed "Create Dependency" and restored the saved edge.
 * startEditing() writes selectedNodes/selectedEdge directly via their raw
 * setters — it does not route through these wrappers — so clearing here is
 * safe and won't cancel the edit flow as it starts up.
 */
function cancelDependencyEdit(): void {
	editingDependencyId.set(null);
}

/**
 * Store references for selection state.
 * Defaults to global stores; override with context stores for share/embed isolation.
 */
export interface SelectionStores {
	selectedNode: Writable<Node | null>;
	selectedEdge: Writable<Edge | null>;
	selectedNodes: Writable<Node[]>;
}

const defaultStores: SelectionStores = {
	selectedNode: globalSelectedNode,
	selectedEdge: globalSelectedEdge,
	selectedNodes: globalSelectedNodes
};

/**
 * The selection stores in effect: a share or embed's own, from context, or the global ones. Call
 * during component initialisation, as `getContext` requires.
 */
export function useSelectionStores(): SelectionStores {
	return {
		selectedNode: getContext<Writable<Node | null>>('selectedNode') ?? defaultStores.selectedNode,
		selectedEdge: getContext<Writable<Edge | null>>('selectedEdge') ?? defaultStores.selectedEdge,
		selectedNodes: getContext<Writable<Node[]>>('selectedNodes') ?? defaultStores.selectedNodes
	};
}

/**
 * Select one node. Selecting from the canvas ends a search; a pick from the search's own results
 * (`keepSearch`) leaves it open, so the list stays beside the inspector.
 */
export function selectNode(
	node: Node,
	stores: SelectionStores = defaultStores,
	{ keepSearch = false }: { keepSearch?: boolean } = {}
) {
	cancelDependencyEdit();
	if (!keepSearch) clearSearch();
	stores.selectedNode.set(node);
	stores.selectedEdge.set(null);
	stores.selectedNodes.set([]);
}

export function selectEdge(edge: Edge, stores: SelectionStores = defaultStores) {
	cancelDependencyEdit();
	clearSearch();
	stores.selectedEdge.set(edge);
	stores.selectedNode.set(null);
}

/** What a click on a node does: nothing, the same as a canvas click, or select a node. */
export type NodeClickAction =
	{ type: 'ignore' } | { type: 'pane' } | { type: 'select'; id: string };

/**
 * Decide what a click on a node does.
 *
 * A click while the viewport moved is the end of a pan, so it does nothing. An element card is
 * selected. A container at full detail is selected only through its title chip; its body holds
 * the children, so a click there acts like one on the canvas. A container drawn as a box has no
 * title, so a click anywhere on it selects it.
 *
 * A `hidden` subcontainer draws nothing: what is under the pointer is its parent's box. So its
 * click goes to the nearest ancestor that is drawn, and follows that ancestor's rule.
 *
 * `tierOf` returns what a container draws (`ContainerNode`'s `data-detail`), or undefined when it
 * is not mounted; `parentOf` returns a node's parent container.
 */
export function resolveNodeClick(input: {
	nodeId: string;
	isContainer: boolean;
	viewportMoved: boolean;
	onTitle: boolean;
	tierOf: (id: string) => NodeDetail | undefined;
	parentOf: (id: string) => string | undefined;
}): NodeClickAction {
	const { nodeId, isContainer, viewportMoved, onTitle, tierOf, parentOf } = input;
	if (viewportMoved) return { type: 'ignore' };
	if (!isContainer || onTitle) return { type: 'select', id: nodeId };
	let id: string | undefined = nodeId;
	while (id && tierOf(id) === 'hidden') id = parentOf(id);
	if (id && tierOf(id) === 'boxed') return { type: 'select', id };
	return { type: 'pane' };
}

export function clearSelection(stores: SelectionStores = defaultStores) {
	cancelDependencyEdit();
	stores.selectedNode.set(null);
	stores.selectedEdge.set(null);
	stores.selectedNodes.set([]);
	clearSearch();
}

export function handleModifierNodeClick(node: Node, stores: SelectionStores = defaultStores) {
	const nodeData = node.data as TopologyNode;
	if (nodeData.node_type !== 'Element') return;

	const current = get(stores.selectedNodes);
	const currentSingle = get(stores.selectedNode);
	const idx = current.findIndex((n) => n.id === node.id);

	if (idx !== -1) {
		// Deselect: remove from multi-selection
		const remaining = current.filter((_, i) => i !== idx);
		if (remaining.length < 2) {
			cancelDependencyEdit();
			stores.selectedNodes.set([]);
			if (remaining.length === 1) {
				stores.selectedNode.set(remaining[0]);
			}
		} else {
			stores.selectedNodes.set(remaining);
		}
	} else {
		// Add to multi-selection
		if (current.length === 0 && currentSingle) {
			const singleData = currentSingle.data as TopologyNode;
			if (singleData.node_type === 'Element') {
				stores.selectedNodes.set([currentSingle, node]);
			} else {
				stores.selectedNodes.set([node]);
			}
		} else if (current.length > 0) {
			stores.selectedNodes.set([...current, node]);
		} else {
			stores.selectedNodes.set([node]);
		}
		stores.selectedNode.set(null);
		stores.selectedEdge.set(null);
	}
}

export function handleBoxSelect(newNodes: Node[], stores: SelectionStores = defaultStores) {
	const interfaceNodes = newNodes.filter((n) => {
		const nodeData = n.data as TopologyNode;
		return nodeData.node_type === 'Element';
	});

	if (interfaceNodes.length >= 2) {
		const current = get(stores.selectedNodes);
		const currentIds = new Set(current.map((n) => n.id));
		const newIds = new Set(interfaceNodes.map((n) => n.id));
		const kept = current.filter((n) => newIds.has(n.id));
		const added = interfaceNodes.filter((n) => !currentIds.has(n.id));

		stores.selectedNodes.set([...kept, ...added]);
		stores.selectedNode.set(null);
		stores.selectedEdge.set(null);
	} else if (newNodes.length > 0) {
		cancelDependencyEdit();
		stores.selectedNodes.set([]);
	}
}

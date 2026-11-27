import type { Node } from '@xyflow/svelte';
import type { Dependency } from '#lib/features/dependencies/types/base.ts';
import type { RenderableTopology } from './types/base';
import { editingDependencyId, selectedEdge, selectedNodes } from './queries';

/**
 * Edit a dependency on the map: push its members into the canvas selection as whatever nodes
 * represent them in the active view, clear the edge selection, and set `editingDependencyId` so the
 * panel routes to the multi-select inspector in edit mode. `editingDependencyId` is set BEFORE
 * `selectedEdge` is cleared so the panel switches away from the edge inspector synchronously:
 * otherwise it briefly re-evaluates with a null edge and throws.
 *
 * Member→node mapping is view-aware. In Workloads / Application, Service is a direct element entity
 * so service IDs match node IDs. In L3, Service is inlined on IPAddress cards, so the topology's
 * nodes contain no Service entries and the matching node is the IPAddress the binding lives on.
 * Both candidates are collected per member, and whichever exists in the current view is kept.
 */
export function editDependencyOnMap(dependency: Dependency, topology: RenderableTopology): void {
	const candidateNodeIds = new Set<string>();
	const addServiceCandidates = (serviceId: string) => {
		candidateNodeIds.add(serviceId);
		const service = topology.services.find((s) => s.id === serviceId);
		if (!service) return;
		for (const binding of service.bindings) {
			if (binding.ip_address_id) candidateNodeIds.add(binding.ip_address_id);
		}
	};

	if (dependency.members.type === 'Services') {
		for (const serviceId of dependency.members.service_ids) addServiceCandidates(serviceId);
	} else {
		for (const bindingId of dependency.members.binding_ids) {
			for (const service of topology.services) {
				const binding = service.bindings.find((b) => b.id === bindingId);
				if (!binding) continue;
				candidateNodeIds.add(service.id);
				if (binding.ip_address_id) candidateNodeIds.add(binding.ip_address_id);
				break;
			}
		}
	}

	const memberNodes: Node[] = [...candidateNodeIds]
		.map((id) => topology.nodes.find((n) => n.id === id))
		.filter((n): n is NonNullable<typeof n> => !!n)
		.map((n) => ({ id: n.id, type: n.node_type, position: n.position, data: n }));

	editingDependencyId.set(dependency.id);
	if (memberNodes.length > 0) {
		selectedNodes.set(memberNodes);
	}
	selectedEdge.set(null);
}

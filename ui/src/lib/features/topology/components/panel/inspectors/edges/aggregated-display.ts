import type { components } from '#lib/api/schema';
import type { RenderableTopology, TopologyEdge } from '#lib/features/topology/types/base.ts';
import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
import { SameHostEdgeDisplay } from '#lib/shared/components/forms/selection/display/SameHostEdgeDisplay.svelte';
import { HypervisorEdgeDisplay } from '#lib/shared/components/forms/selection/display/HypervisorEdgeDisplay.svelte';
import { ContainerRuntimeEdgeDisplay } from '#lib/shared/components/forms/selection/display/ContainerRuntimeEdgeDisplay.svelte';

type EdgeType = components['schemas']['EdgeTypeDiscriminants'];
export type AggregatedEdgeDisplay = EntityDisplayComponent<
	TopologyEdge,
	{ topology?: RenderableTopology }
>;

/**
 * The card each edge of an aggregated connection draws, by edge type, for types the aggregated
 * inspector doesn't group in its own way. `ends` draws the edge's source and target as rows of
 * their own, each with a Focus icon: a link is about what it joins. `null` draws the type name
 * alone. Keyed by every edge type, so a new one fails to compile until it is given one.
 */
export const AGGREGATED_DISPLAY = {
	SameHost: SameHostEdgeDisplay,
	PhysicalLink: 'ends',
	NeighborLink: 'ends',
	WirelessLink: 'ends',
	ReachedThrough: 'ends',
	Hypervisor: HypervisorEdgeDisplay,
	ContainerRuntime: ContainerRuntimeEdgeDisplay,
	NetworkIdentity: null,
	SameContainer: null,
	RequestPath: null,
	HubAndSpoke: null
} satisfies Record<EdgeType, AggregatedEdgeDisplay | 'ends' | null>;

export function aggregatedDisplay(edgeType: string): AggregatedEdgeDisplay | 'ends' | null {
	return (
		(AGGREGATED_DISPLAY as Record<string, AggregatedEdgeDisplay | 'ends' | null>)[edgeType] ?? null
	);
}

import type { components } from '#lib/api/schema';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
import {
	common_tier,
	topology_tier_linkDistance,
	topology_tier_linkDistanceTitle,
	topology_tier_placedBy,
	topology_tier_rootBridge,
	topology_tier_row,
	topology_tier_spanningTree,
	topology_tier_spanningTreeRow,
	topology_tier_spanningTreeVlan,
	topology_tier_tag,
	common_upstream
} from '#lib/paraglide/messages.js';

type TierSource = components['schemas']['TierSource'];

export interface TierRow {
	label: string;
	value: string;
	title?: string;
}

/**
 * The inspector rows for a host's tier: the row it is drawn in (named by its tier tag when one
 * placed it), what placed it there, the host above it and, for a spanning tree placement, the
 * root bridge. Empty for a host with no tier (one linked to nothing).
 */
export function tierRows(hostId: string, topology: RenderableTopology): TierRow[] {
	const tier = topology.host_tiers?.[hostId];
	if (!tier) return [];
	const hostName = (id: string | null | undefined) =>
		id ? topology.hosts.find((h) => h.id === id)?.name : undefined;
	const tagName = tier.tag_id
		? topology.entity_tags.find((t) => t.id === tier.tag_id)?.name
		: undefined;
	const rowName = (rank: number) => topology_tier_row({ row: rank + 1 });

	const rows: TierRow[] = [{ label: common_tier(), value: tagName ?? rowName(tier.rank) }];
	rows.push({ label: topology_tier_placedBy(), ...placedBy(tier.source, tagName) });
	const upstream = hostName(tier.parent_host_id);
	if (upstream) rows.push({ label: common_upstream(), value: upstream });
	if (tier.source.type === 'SpanningTree') {
		const root = hostName(tier.source.root_host_id);
		if (root) rows.push({ label: topology_tier_rootBridge(), value: root });
	}
	return rows;
}

function placedBy(
	source: TierSource,
	tagName: string | undefined
): { value: string; title?: string } {
	switch (source.type) {
		case 'Tag':
			return {
				value: topology_tier_tag({ tag: tagName ?? '' }),
				title:
					source.spanning_tree_rank != null
						? topology_tier_spanningTreeRow({ row: source.spanning_tree_rank + 1 })
						: undefined
			};
		case 'SpanningTree':
			return {
				value:
					source.vlan != null
						? topology_tier_spanningTreeVlan({ vlan: source.vlan })
						: topology_tier_spanningTree()
			};
		case 'LinkDistance':
			return { value: topology_tier_linkDistance(), title: topology_tier_linkDistanceTitle() };
	}
}

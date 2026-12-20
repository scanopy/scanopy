import type { components } from '#lib/api/schema';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
import type { TagProps } from '#lib/shared/components/data/types.ts';
import type { TooltipContent } from '#lib/shared/actions/tooltip.ts';
import { tagIcon } from '#lib/features/tags/groups.ts';
import {
	common_tag,
	topology_tier_linkDistance,
	topology_tier_linkDistanceTitle,
	topology_tier_placedBy,
	topology_tier_row,
	topology_tier_spanningTree,
	topology_tier_spanningTreeRow,
	topology_tier_spanningTreeVlan
} from '#lib/paraglide/messages.js';

type TierSource = components['schemas']['TierSource'];

export interface TierField {
	/** The tier as a chip: its Network Tier tag, or the row number when no tag names the row. */
	chip: TagProps & { label: string };
	/** The host holds the tier tag itself, so its tag list would repeat the chip. */
	tagged: boolean;
}

/**
 * A host's tier in the L2 map: the chip naming its row, with what placed it there in the chip's
 * tooltip. Null for a host with no tier (linked to nothing, or a view not laid out by tier).
 */
export function tierField(hostId: string, topology: RenderableTopology): TierField | null {
	const tier = topology.host_tiers?.[hostId];
	if (!tier) return null;
	const tag = tier.tag_id ? topology.entity_tags.find((t) => t.id === tier.tag_id) : undefined;
	const tooltip: TooltipContent = { sections: [placedBy(tier.source)] };
	return {
		chip: {
			label: tag?.name ?? topology_tier_row({ row: tier.rank + 1 }),
			color: (tag?.color ?? 'Gray') as TagProps['color'],
			icon: (tag && tagIcon(tag, topology.application_group_id)) || undefined,
			title: tooltip
		},
		tagged: tier.source.type === 'Tag'
	};
}

function placedBy(source: TierSource): TooltipContent['sections'][number] {
	const label = topology_tier_placedBy();
	switch (source.type) {
		case 'Tag':
			return {
				rows: [{ label, value: common_tag() }],
				text:
					source.spanning_tree_rank != null
						? topology_tier_spanningTreeRow({ row: source.spanning_tree_rank + 1 })
						: undefined
			};
		case 'SpanningTree':
			return {
				rows: [
					{
						label,
						value:
							source.vlan != null
								? topology_tier_spanningTreeVlan({ vlan: source.vlan })
								: topology_tier_spanningTree()
					}
				]
			};
		case 'LinkDistance':
			return {
				rows: [{ label, value: topology_tier_linkDistance() }],
				text: topology_tier_linkDistanceTitle()
			};
	}
}

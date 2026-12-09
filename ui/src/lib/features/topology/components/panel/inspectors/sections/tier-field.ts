import type { components } from '#lib/api/schema';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
import type { TagProps } from '#lib/shared/components/data/types.ts';
import type { TooltipContent } from '#lib/shared/actions/tooltip.ts';
import { tagIcon } from '#lib/features/tags/groups.ts';
import {
	common_tag,
	tags_rootTierTooltip,
	topology_tier_linkDistance,
	topology_tier_linkDistanceTitle,
	topology_tier_placedBy,
	topology_tier_row,
	topology_tier_spanningTree,
	topology_tier_spanningTreeRow,
	topology_tier_spanningTreeTier,
	topology_tier_spanningTreeVlan
} from '#lib/paraglide/messages.js';

type TierSource = components['schemas']['TierSource'];

/** A host the tier names, for a button that goes to it. */
export interface TierHost {
	id: string;
	name: string;
}

export interface TierField {
	/** The tier as a chip: its Network Tier tag, or the row number when no tag names the row. */
	chip: TagProps & { label: string };
	/** The host holds the tier tag itself, so its tag list would repeat the chip. */
	tagged: boolean;
	upstream: TierHost | null;
	/** The spanning tree's root bridge, for a host spanning tree placed. */
	rootBridge: TierHost | null;
}

/**
 * A host's tier in the L2 map: the chip naming its row, with what placed it there in the chip's
 * tooltip, the host above it and the root bridge. Null for a host with no tier (linked to nothing,
 * or a view not laid out by tier).
 */
export function tierField(hostId: string, topology: RenderableTopology): TierField | null {
	const tier = topology.host_tiers?.[hostId];
	if (!tier) return null;
	const host = (id: string | null | undefined): TierHost | null => {
		const found = id ? topology.hosts.find((h) => h.id === id) : undefined;
		return found ? { id: found.id, name: found.name } : null;
	};
	const tagNamed = (id: string | null | undefined) =>
		id ? topology.entity_tags.find((t) => t.id === id) : undefined;
	const tag = tagNamed(tier.tag_id);
	// Share and embed viewers can't list tag groups, so the root tier comes with the topology.
	const isRootTier = !!tier.tag_id && tier.tag_id === topology.network_tier_root_tag_id;
	const tooltip: TooltipContent = {
		sections: [
			...(isRootTier ? [{ text: tags_rootTierTooltip() }] : []),
			placedBy(tier.source, (id) => tagNamed(id)?.name)
		]
	};
	return {
		chip: {
			label: tag?.name ?? topology_tier_row({ row: tier.rank + 1 }),
			color: (tag?.color ?? 'Gray') as TagProps['color'],
			icon: (tag && tagIcon(tag, topology.application_group_id)) || undefined,
			title: tooltip
		},
		tagged: tier.source.type === 'Tag',
		upstream: host(tier.parent_host_id),
		rootBridge: tier.source.type === 'SpanningTree' ? host(tier.source.root_host_id) : null
	};
}

function placedBy(
	source: TierSource,
	tagName: (id: string | null | undefined) => string | undefined
): TooltipContent['sections'][number] {
	const label = topology_tier_placedBy();
	switch (source.type) {
		case 'Tag':
			return {
				rows: [{ label, value: common_tag() }],
				text: spanningTreeText(source, tagName)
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

/** Where spanning tree would have put a tagged host: its tier when a tag names that row. */
function spanningTreeText(
	source: Extract<TierSource, { type: 'Tag' }>,
	tagName: (id: string | null | undefined) => string | undefined
): string | undefined {
	if (source.spanning_tree_rank == null) return undefined;
	const tier = tagName(source.spanning_tree_tag_id);
	return tier
		? topology_tier_spanningTreeTier({ tier })
		: topology_tier_spanningTreeRow({ row: source.spanning_tree_rank + 1 });
}

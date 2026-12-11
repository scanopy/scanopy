<script lang="ts" module>
	import { isContainerSubnet } from '#lib/features/subnets/queries.ts';
	import { entityRef, type TagProps } from '#lib/shared/components/data/types.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import {
		common_skipped,
		discovery_daemonNetworkReplaced,
		common_interfaced,
		discovery_targetInterfacedHelp,
		common_routed,
		discovery_targetRoutedHelp
	} from '#lib/paraglide/messages.js';

	export type SubnetTagRole = 'subnetType' | 'scanTarget';

	/** How a scan reaches a subnet in its targets, and the subnets inside it that it sweeps instead. */
	export interface SubnetScanTarget {
		type: 'interfaced' | 'routed';
		replacedBy?: Subnet[];
	}

	export interface SubnetDisplayContext extends DisplayTagContext<SubnetTagRole> {
		/** The entity's tags, when its type is taggable (see `tagTarget`). */
		tagTarget?: import('#lib/features/tags/tag-target.ts').TagTarget | null;
		/** The entity's own description, shown as text under its row. */
		entityDescription?: string | null;
		/** Tags the subnet as one of a scan's targets. */
		scanTarget?: SubnetScanTarget;
	}

	/** Interfaced or Routed, and Skipped with the subnets swept in its place. */
	function scanTargetTags(target: SubnetScanTarget | undefined): TagProps[] {
		if (!target) return [];
		const role = 'scanTarget' satisfies SubnetTagRole;
		const tags: TagProps[] = [
			target.type === 'interfaced'
				? {
						label: common_interfaced(),
						color: 'Blue',
						title: discovery_targetInterfacedHelp(),
						role
					}
				: {
						label: common_routed(),
						color: 'Purple',
						title: discovery_targetRoutedHelp(),
						role
					}
		];
		if (target.replacedBy?.length) {
			tags.push({
				label: common_skipped(),
				color: 'Gray',
				title: {
					sections: [
						{
							text: discovery_daemonNetworkReplaced(),
							items: target.replacedBy.map((s) => ({
								text: s.name,
								chip: {
									type: 'Entity',
									label: s.name,
									color: entities.getColorHelper('Subnet').color,
									ref: entityRef('Subnet', s.id, s)
								}
							}))
						}
					]
				},
				role
			});
		}
		return tags;
	}

	export const SubnetDisplay: EntityDisplayComponent<Subnet, SubnetDisplayContext> = {
		getId: (subnet: Subnet) => subnet.id,
		getLabel: (subnet: Subnet) => subnet.name,
		getDescription: (subnet: Subnet) => {
			if (isContainerSubnet(subnet)) return '';
			return subnet.name == subnet.cidr ? '' : subnet.cidr;
		},
		getIcon: (subnet: Subnet) => subnetTypes.getIconComponent(subnet.subnet_type),
		getIconColor: (subnet: Subnet) => subnetTypes.getColorHelper(subnet.subnet_type).icon,
		compactHides: ['subnetType'] satisfies SubnetTagRole[],
		getTags: (subnet: Subnet, context: SubnetDisplayContext) => [
			...(subnetTypes.getMetadata(subnet.subnet_type).show_label
				? [
						{
							...subnetTypes.getTag(subnet.subnet_type),
							role: 'subnetType' satisfies SubnetTagRole
						}
					]
				: []),
			...scanTargetTags(context?.scanTarget)
		],

		getCategory: () => null
	};
</script>

<script lang="ts">
	import ListSelectItem from '#lib/shared/components/forms/selection/ListSelectItem.svelte';
	import type { DisplayTagContext, EntityDisplayComponent } from '../types';
	import { subnetTypes } from '#lib/shared/stores/metadata.ts';
	import type { Subnet } from '#lib/features/subnets/types/base.ts';

	interface Props {
		item: Subnet;
		context?: SubnetDisplayContext;
	}

	let { item, context = {} }: Props = $props();
</script>

<ListSelectItem {item} {context} displayComponent={SubnetDisplay} />

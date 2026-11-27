<script lang="ts" module>
	import type { InterfaceTypeMetadata, TypedTypeMetadata } from '#lib/shared/stores/metadata.ts';

	type InterfaceTypeOption = TypedTypeMetadata<InterfaceTypeMetadata>;

	/** An interface type a person can add, as a row: its name, description and icon. */
	export const InterfaceTypeDisplay: EntityDisplayComponent<InterfaceTypeOption, object> = {
		getId: (item) => item.id,
		getLabel: (item) => interfaceTypes.getName(item.id),
		getDescription: (item) => interfaceTypes.getDescription(item.id),
		getIcon: (item) => createIconComponent(item.icon ?? null),
		getIconColor: () => entities.getColorHelper('Interface').icon,
		getTags: () => [],
		getCategory: () => null
	};
</script>

<script lang="ts">
	import ListSelectItem from '#lib/shared/components/forms/selection/ListSelectItem.svelte';
	import { entities, interfaceTypes } from '#lib/shared/stores/metadata.ts';
	import { createIconComponent } from '#lib/shared/utils/styling.ts';
	import type { EntityDisplayComponent } from '../types';

	interface Props {
		item: InterfaceTypeOption;
		context?: object;
	}

	let { item, context = {} }: Props = $props();
</script>

<ListSelectItem {item} {context} displayComponent={InterfaceTypeDisplay} />

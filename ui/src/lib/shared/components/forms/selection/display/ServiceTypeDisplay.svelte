<script lang="ts" module>
	import type {
		ServicedDefinitionMetadata,
		TypedTypeMetadata
	} from '#lib/shared/stores/metadata.ts';

	type ServiceType = TypedTypeMetadata<ServicedDefinitionMetadata>;

	export type ServiceTypeTagRole = 'category';

	export const ServiceTypeDisplay: EntityDisplayComponent<
		ServiceType,
		DisplayTagContext<ServiceTypeTagRole>
	> = {
		getId: (serviceType: ServiceType) => serviceType.id,
		getLabel: (serviceType: ServiceType) => serviceType.name ?? '',
		getDescription: (serviceType: ServiceType) => serviceType.description ?? '',
		getIcon: (serviceType: ServiceType) => serviceDefinitions.getIconComponent(serviceType.id),
		getIconColor: (serviceType: ServiceType) =>
			serviceDefinitions.getColorHelper(serviceType.id).icon,
		getTags: (serviceType: ServiceType) => [
			{
				...serviceCategories.getTag(serviceType.category),
				role: 'category' satisfies ServiceTypeTagRole
			}
		],
		getCategory: (serviceType: ServiceType) => serviceType.category ?? ''
	};

	/** The same display for a picker whose options are type ids. */
	export const ServiceTypeIdDisplay: EntityDisplayComponent<string, object> = {
		getId: (id) => id,
		getLabel: (id) => serviceDefinitions.getName(id),
		getDescription: (id) => serviceDefinitions.getDescription(id),
		getIcon: (id) => serviceDefinitions.getIconComponent(id),
		getIconColor: (id) => serviceDefinitions.getColorHelper(id).icon,
		getCategory: (id) => serviceDefinitions.getItem(id)?.category ?? ''
	};

	/** The service types a person can pick, by category. */
	export function addableServiceTypes(): ServiceType[] {
		return serviceDefinitions
			.getItems()
			.filter((type) => type.metadata?.can_be_added !== false)
			.sort((a, b) => (a.category ?? '').localeCompare(b.category ?? '', 'en'));
	}
</script>

<script lang="ts">
	import ListSelectItem from '#lib/shared/components/forms/selection/ListSelectItem.svelte';
	import { serviceCategories, serviceDefinitions } from '#lib/shared/stores/metadata.ts';
	import type { DisplayTagContext, EntityDisplayComponent } from '../types';

	export let item: ServiceType;
	export let context: DisplayTagContext<ServiceTypeTagRole> = {};
</script>

<ListSelectItem {item} {context} displayComponent={ServiceTypeDisplay} />

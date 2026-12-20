<script lang="ts" module>
	export const ServerDisplay: EntityDisplayComponent<Server, object> = {
		getId: (server) => server.id,
		// The same fallback as the Servers tab's Name column.
		getLabel: (server) => server.name ?? server.instance_id ?? entities.getName('Server'),
		getDescription: (server) => server.server_version ?? '',
		getIcon: () => entities.getIconComponent('Server'),
		getIconColor: () => entities.getColorHelper('Server').icon,
		getTags: () => [],
		getCategory: () => null
	};
</script>

<script lang="ts">
	import ListSelectItem from '#lib/shared/components/forms/selection/ListSelectItem.svelte';
	import type { EntityDisplayComponent } from '../types';
	import type { Server } from '#lib/features/servers/queries.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';

	interface Props {
		item: Server;
		context?: object;
	}

	let { item, context = {} }: Props = $props();
</script>

<ListSelectItem {item} {context} displayComponent={ServerDisplay} />

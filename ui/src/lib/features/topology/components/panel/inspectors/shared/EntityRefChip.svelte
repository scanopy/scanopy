<script lang="ts">
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';

	/** An entity shown beside the selection rather than as it (the host an address sits on), as a
	 *  reference: it opens the entity, and carries no edit or tag controls. */
	let { entityType, entity }: { entityType: EntityDiscriminants; entity: { id: string } & object } =
		$props();
</script>

<EntityTag
	entityRef={entityRef(entityType, entity.id, entity)}
	label={entityDisplayText(entityType, entity)}
	color={entities.getColorHelper(entityType).color}
/>

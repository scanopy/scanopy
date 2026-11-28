<script lang="ts">
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';

	/** The host an inspected entity sits on, as a reference: it opens the host, and carries no
	 *  edit or tag controls, which belong to the selection alone. */
	let { host }: { host: Host } = $props();
</script>

<EntityTag
	entityRef={entityRef('Host', host.id, host)}
	label={entityDisplayText('Host', host)}
	color={entities.getColorHelper('Host').color}
/>

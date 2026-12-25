<script lang="ts">
	import { serviceDefinitions } from '#lib/shared/stores/metadata.ts';

	/** A service type as text with its logo: the editors' type row and the type scans detect. */
	let { type }: { type: string } = $props();

	let Logo = $derived(serviceDefinitions.getIconComponent(type));
</script>

<span class="flex items-center gap-1.5 text-sm">
	<Logo class="h-4 w-4 shrink-0 {serviceDefinitions.getColorHelper(type).icon}" />
	{serviceDefinitions.getName(type)}
</span>

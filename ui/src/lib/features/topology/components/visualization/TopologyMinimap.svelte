<!--
	The topology minimap in the app's theme. The share viewer floats it in the canvas's bottom-left
	corner; the app draws it in the options pane (`inline`), where it flows with the pane's content
	instead of sitting over the canvas. Inline, it takes the canvas's color, the same as the pane
	section around it, so the section reads as the map; only an outline marks the view.
-->
<script lang="ts">
	import { MiniMap } from '@xyflow/svelte';
	import { themeStore } from '#lib/shared/stores/theme.svelte.ts';

	let {
		width,
		height,
		inline = false
	}: { width: number; height: number; inline?: boolean } = $props();

	let dark = $derived(themeStore.resolvedTheme === 'dark');
</script>

{#if inline}
	<MiniMap
		position="bottom-left"
		{width}
		{height}
		style="position: static; margin: 0;"
		bgColor="var(--color-topology-bg)"
		nodeColor={dark ? '#6b7280' : '#9ca3af'}
		maskColor="transparent"
		maskStrokeColor={dark ? '#4b5563' : '#94a3b8'}
	/>
{:else}
	<MiniMap
		position="bottom-left"
		{width}
		{height}
		bgColor={dark ? '#1f2937' : '#ffffff'}
		nodeColor={dark ? '#6b7280' : '#9ca3af'}
		maskColor={dark ? 'rgba(17, 24, 39, 0.7)' : 'rgba(243, 244, 246, 0.7)'}
		maskStrokeColor={dark ? '#374151' : '#d1d5db'}
	/>
{/if}

<!--
	The share viewer's search, which has no options pane to hold it: `TopologySearch` in a bar
	floating over the canvas, with the key hints under it.
-->
<script lang="ts">
	import SearchHint from '#lib/shared/components/forms/input/SearchHint.svelte';
	import { searchOpen } from '../../interactions';
	import TopologySearch from './TopologySearch.svelte';

	/** Gap between the search box and the canvas controls beside it. */
	const OBSTACLE_GAP_PX = 16;

	let anchorEl: HTMLDivElement | undefined = $state();
	/** How far the canvas controls (right) reach into the view area. */
	let rightInset = $state(0);

	// Measured rather than derived from constants: the controls' width depends on which buttons
	// the viewer shows.
	$effect(() => {
		const area = anchorEl?.offsetParent;
		if (!$searchOpen || !area) return;
		const controls = area.querySelector<HTMLElement>('.svelte-flow__panel.top-right');
		const measure = () => {
			const bounds = area.getBoundingClientRect();
			rightInset = controls ? Math.max(0, bounds.right - controls.getBoundingClientRect().left) : 0;
		};
		measure();
		const observer = new ResizeObserver(measure);
		for (const el of [area, controls]) if (el) observer.observe(el);
		return () => observer.disconnect();
	});
</script>

{#if $searchOpen}
	<!-- Spans the canvas left of the canvas controls, the same gap from each side, and centers the
	     search box in it, so it never slides under them. -->
	<div
		bind:this={anchorEl}
		class="pointer-events-none absolute top-4 z-20 flex justify-center"
		style="left: {OBSTACLE_GAP_PX}px; right: {rightInset + OBSTACLE_GAP_PX}px"
	>
		<div
			class="card-static card pointer-events-auto w-[42rem] max-w-full overflow-hidden p-0 shadow-lg"
		>
			<TopologySearch placement="floating" />
			<SearchHint />
		</div>
	</div>
{/if}

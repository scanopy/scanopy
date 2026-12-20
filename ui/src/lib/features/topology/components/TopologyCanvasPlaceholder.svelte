<script lang="ts">
	import './visualization/topology-viewer.css';
	import TopologyStatusChip, { loadStatus } from './visualization/TopologyStatusChip.svelte';
	import { moveInto } from '#lib/shared/actions/move-into.ts';
	import { beginLoad, loadProgress, LOAD_STAGES } from '../pipeline/load-progress';

	/**
	 * The canvas as it stands before there is a topology to draw: the viewer's frame and
	 * background, with the load's progress in the top bar's status chip, where the viewer shows it.
	 * The viewer cannot mount until the data has arrived, and a spinner in its place made the page
	 * change shape twice on the way to the graph.
	 */
	let { scope, statusTarget = null }: { scope: string; statusTarget?: HTMLElement | null } =
		$props();

	$effect(() => {
		beginLoad(scope, LOAD_STAGES);
	});

	let statuses = $derived($loadProgress ? [loadStatus($loadProgress)] : []);
</script>

<div class="relative h-full w-full">
	<div class="topology-canvas-placeholder h-full w-full overflow-hidden bg-(--color-bg-surface)">
		{#if statuses.length > 0}
			{#if statusTarget}
				<div class="flex" use:moveInto={statusTarget}><TopologyStatusChip states={statuses} /></div>
			{:else}
				<div class="topology-status-float"><TopologyStatusChip states={statuses} /></div>
			{/if}
		{/if}
	</div>
</div>

<style>
	/* The dotted background SvelteFlow draws for the viewer: 1px dots on a 50px grid. */
	.topology-canvas-placeholder {
		position: relative;
		background-color: var(--color-topology-bg);
		background-image: radial-gradient(
			circle,
			var(--color-topology-lod-stroke) 0.5px,
			transparent 1px
		);
		background-size: 50px 50px;
	}
</style>

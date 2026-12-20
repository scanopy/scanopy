<!--
	The load in progress, as one slim line: a spinner, the stage, and its bar. Out of the way but
	moving, so a long run still reads as running. Callers place it: under the options pane's
	minimap, or the canvas's bottom center when there is no pane.
-->
<script lang="ts">
	import { Loader2 } from '@lucide/svelte';
	import {
		common_drawing,
		common_measuring,
		topology_loadStageData,
		topology_loadStageLayout
	} from '#lib/paraglide/messages.js';
	import AnimatedProgressBar from '#lib/shared/components/data/AnimatedProgressBar.svelte';
	import ProgressTrack from '#lib/shared/components/data/ProgressTrack.svelte';
	import { stageAnimation, type LoadProgress, type LoadStage } from '../../pipeline/load-progress';

	const STAGE_LABELS: Record<LoadStage, () => string> = {
		data: () => topology_loadStageData(),
		measure: () => common_measuring(),
		layout: () => topology_loadStageLayout(),
		layoutRefine: () => topology_loadStageLayout(),
		draw: () => common_drawing()
	};

	/**
	 * A bar and not a percentage: a layout pass holds the main thread for seconds, and only the
	 * bar's compositor animation keeps moving.
	 */
	let { progress }: { progress: LoadProgress } = $props();
	let label = $derived(STAGE_LABELS[progress.stage]());
</script>

<div class="flex w-full items-center gap-1.5 text-[11px] leading-none text-tertiary" role="status">
	<Loader2 class="h-3 w-3 shrink-0 animate-spin" />
	<span class="shrink-0">{label}</span>
	<ProgressTrack
		class="min-w-8 flex-1"
		size="sm"
		role="progressbar"
		aria-valuemin={0}
		aria-valuemax={100}
		aria-valuenow={Math.round(progress.from * 100)}
		aria-label={label}
	>
		<AnimatedProgressBar
			progress={progress.from * 100}
			animation={{ ...stageAnimation(progress), startedAt: progress.startedAt }}
		/>
	</ProgressTrack>
</div>

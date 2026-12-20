<!--
	What the topology view is doing to itself, one row per state: its icon and short label, its
	full sentence as the tooltip, and its action as a button. Plain text, not a control. Callers
	pass the states most urgent first, and place the list: the options pane's status section, or the
	canvas's bottom center when there is no pane.
-->
<script lang="ts" module>
	import { Loader2 } from '@lucide/svelte';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import {
		common_drawing,
		common_measuring,
		topology_loadStageData,
		topology_loadStageLayout
	} from '#lib/paraglide/messages.js';
	import type { LoadProgress, LoadStage } from '../../pipeline/load-progress';

	const STAGE_LABELS: Record<LoadStage, () => string> = {
		data: () => topology_loadStageData(),
		measure: () => common_measuring(),
		layout: () => topology_loadStageLayout(),
		layoutRefine: () => topology_loadStageLayout(),
		draw: () => common_drawing()
	};

	/** A load in progress, as a status: its stage, and its bar. */
	export function loadStatus(progress: LoadProgress): TopologyStatus {
		const stage = STAGE_LABELS[progress.stage]();
		return { id: 'load', icon: Loader2, label: stage, detail: stage, busy: true, progress };
	}

	export interface TopologyStatus {
		id: string;
		icon: IconComponent;
		/** A few words for the row. */
		label: string;
		/** The full sentence, for the tooltip. */
		detail: string;
		/** Spin the icon while the state lasts. */
		busy?: boolean;
		/**
		 * A run's progress, drawn as a bar after the label. A bar and not a percentage: a layout pass
		 * holds the main thread for seconds, and only the bar's compositor animation keeps moving.
		 */
		progress?: LoadProgress;
		action?: { label: string; onclick: () => void };
	}
</script>

<script lang="ts">
	import AnimatedProgressBar from '#lib/shared/components/data/AnimatedProgressBar.svelte';
	import ProgressTrack from '#lib/shared/components/data/ProgressTrack.svelte';
	import { stageAnimation } from '../../pipeline/load-progress';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';

	let { states }: { states: TopologyStatus[] } = $props();
</script>

<ul class="flex flex-col gap-2 text-xs text-secondary" role="status">
	{#each states as state (state.id)}
		{@const Icon = state.icon}
		<li class="flex items-center gap-2">
			<span class="flex min-w-0 items-center gap-1.5" data-tooltip={state.detail} use:tooltip>
				<Icon class="h-3.5 w-3.5 shrink-0 {state.busy ? 'animate-spin' : ''}" />
				<span class="truncate">{state.label}</span>
			</span>
			{#if state.progress}
				{@const progress = state.progress}
				<ProgressTrack
					class="min-w-8 flex-1"
					role="progressbar"
					aria-valuemin={0}
					aria-valuemax={100}
					aria-valuenow={Math.round(progress.from * 100)}
					aria-label={state.label}
				>
					<AnimatedProgressBar
						progress={progress.from * 100}
						animation={{ ...stageAnimation(progress), startedAt: progress.startedAt }}
					/>
				</ProgressTrack>
			{/if}
			{#if state.action}
				<button
					type="button"
					class="ml-auto shrink-0 font-medium text-primary hover:underline"
					onclick={state.action.onclick}
				>
					{state.action.label}
				</button>
			{/if}
		</li>
	{/each}
</ul>

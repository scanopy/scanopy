<!--
	What the topology view is doing to itself, as one chip in the top bar: the most urgent state's
	icon and short label, its full sentence as the tooltip, and its action as a real button. When
	several states hold at once, a count opens the list of all of them. Callers pass the states most
	urgent first; any loading or context message the view adds goes in the same list.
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
		/** A few words for the chip. */
		label: string;
		/** The full sentence, for the tooltip and the list. */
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
	import Popover from '#lib/shared/components/data/Popover.svelte';
	import AnimatedProgressBar from '#lib/shared/components/data/AnimatedProgressBar.svelte';
	import ProgressTrack from '#lib/shared/components/data/ProgressTrack.svelte';
	import { stageAnimation } from '../../pipeline/load-progress';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { common_moreItems } from '#lib/paraglide/messages.js';

	let { states }: { states: TopologyStatus[] } = $props();

	let first = $derived(states[0]);
	let more = $derived(states.length - 1);
	let open = $state(false);
	let countEl = $state<HTMLElement | null>(null);

	$effect(() => {
		if (more === 0) open = false;
	});
</script>

{#if first}
	{@const Icon = first.icon}
	<div
		class="flex h-[38px] shrink-0 items-center gap-2 rounded-md border border-(--color-border) px-3 text-xs text-secondary"
		role="status"
	>
		<span
			class="flex items-center gap-1.5 whitespace-nowrap"
			data-tooltip={first.detail}
			use:tooltip
		>
			<Icon class="h-3.5 w-3.5 shrink-0 {first.busy ? 'animate-spin' : ''}" />
			{first.label}
		</span>
		{#if first.progress}
			{@const progress = first.progress}
			<ProgressTrack
				class="w-16 shrink-0"
				role="progressbar"
				aria-valuemin={0}
				aria-valuemax={100}
				aria-valuenow={Math.round(progress.from * 100)}
				aria-label={first.label}
			>
				<AnimatedProgressBar
					progress={progress.from * 100}
					animation={{ ...stageAnimation(progress), startedAt: progress.startedAt }}
				/>
			</ProgressTrack>
		{/if}
		{#if first.action}
			<button
				type="button"
				class="font-medium text-primary hover:underline"
				onclick={first.action.onclick}
			>
				{first.action.label}
			</button>
		{/if}
		{#if more > 0}
			<button
				type="button"
				bind:this={countEl}
				class="rounded px-1 text-tertiary hover:text-primary"
				aria-expanded={open}
				onclick={() => (open = !open)}
			>
				{common_moreItems({ count: more })}
			</button>
		{/if}
	</div>

	<Popover
		triggerElement={countEl}
		isOpen={open}
		onClose={() => (open = false)}
		role="dialog"
		align="end"
	>
		<ul class="flex flex-col gap-2 p-1 text-xs text-secondary">
			{#each states as state (state.id)}
				{@const StateIcon = state.icon}
				<li class="flex items-start gap-2">
					<StateIcon class="mt-0.5 h-3.5 w-3.5 shrink-0 {state.busy ? 'animate-spin' : ''}" />
					<span class="min-w-0 flex-1">{state.detail}</span>
					{#if state.action}
						<button
							type="button"
							class="shrink-0 font-medium text-primary hover:underline"
							onclick={state.action.onclick}
						>
							{state.action.label}
						</button>
					{/if}
				</li>
			{/each}
		</ul>
	</Popover>
{/if}

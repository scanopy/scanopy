<script lang="ts">
	import { ChevronLeft } from '@lucide/svelte';
	import {
		common_goBack,
		onboarding_noCreditCard,
		onboarding_stepProgress
	} from '#lib/paraglide/messages.js';

	let {
		current,
		total,
		showNoCreditCard,
		onBack,
		// eslint-disable-next-line no-useless-assignment -- bound by the parent, which reads it
		height = $bindable(0)
	}: {
		current: number;
		total: number;
		showNoCreditCard: boolean;
		onBack: () => void;
		/** How far the pill reaches down the screen, in px, so the page keeps the modals clear of it. */
		height?: number;
	} = $props();

	let blockHeight = $state(0);
	let block = $state<HTMLElement | null>(null);

	// The bottom edge, not the block height alone: its top offset differs by breakpoint.
	function measure() {
		if (block) height = Math.ceil(block.getBoundingClientRect().bottom);
	}

	$effect(() => {
		void blockHeight;
		measure();
	});
</script>

<svelte:window onresize={measure} />

<!-- Floats above the step's modal. On a phone the page gives the modal a top inset of `height`. -->
<div
	bind:this={block}
	bind:clientHeight={blockHeight}
	data-onboarding-progress
	class="fixed top-2 left-1/2 z-200 -translate-x-1/2 sm:top-6 phone:top-2"
>
	<div class="flex flex-col items-center gap-1">
		<div
			class="flex items-center gap-2 rounded-full bg-white/90 px-4 py-2 shadow-lg backdrop-blur-xs dark:bg-gray-800/90"
		>
			{#if current > 1}
				<!-- The padding makes a 44px tap target; the negative margin keeps the pill's size. -->
				<button
					type="button"
					onclick={onBack}
					class="-my-3.5 -mr-3.5 -ml-[1.125rem] flex items-center p-3.5 text-secondary transition-colors hover:text-primary"
					aria-label={common_goBack()}
				>
					<ChevronLeft class="h-4 w-4" />
				</button>
			{/if}
			<span class="text-sm whitespace-nowrap text-secondary">
				{onboarding_stepProgress({ current, total })}
			</span>
			<div class="flex gap-1">
				<!-- eslint-disable-next-line @typescript-eslint/no-unused-vars -->
				{#each Array(total) as _, i (i)}
					<div
						class="h-2 w-2 rounded-full transition-colors {i < current
							? 'bg-primary-500'
							: 'bg-gray-300 dark:bg-gray-600'}"
					></div>
				{/each}
			</div>
		</div>
		{#if showNoCreditCard}
			<span class="text-xs whitespace-nowrap text-tertiary">{onboarding_noCreditCard()}</span>
		{/if}
	</div>
</div>

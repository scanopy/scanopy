<script lang="ts">
	import type { ModalTab } from './GenericModal.svelte';
	import { Check } from '@lucide/svelte';
	import { common_progressSteps } from '#lib/paraglide/messages.js';

	let {
		tabs = [],
		activeTab = '',
		onTabClick,
		inline = false
	}: {
		tabs: ModalTab[];
		activeTab: string;
		onTabClick: (tabId: string) => void;
		/** Sits in the modal's title row: smaller circles with the label beside each one.
		 *  Otherwise its own row, labels under the circles. */
		inline?: boolean;
	} = $props();

	let activeIndex = $derived(tabs.findIndex((t) => t.id === activeTab));
</script>

<nav
	class={inline
		? 'flex flex-1 items-center'
		: 'flex w-full [scrollbar-width:none] items-start overflow-x-auto pt-4 pb-4'}
	aria-label={common_progressSteps()}
>
	{#each tabs as tab, i (tab.id)}
		{@const isCompleted = i < activeIndex && !tab.disabled}
		{@const isCurrent = tab.id === activeTab}
		{@const isClickable = isCompleted}

		<!-- Connecting line before this step (not for first) -->
		{#if i > 0}
			<div class={inline ? 'min-w-3 flex-1 px-2' : 'mt-4 flex-1 px-1'}>
				<div
					class="h-0.5 {i <= activeIndex ? 'bg-blue-600' : 'bg-gray-200 dark:bg-gray-700'}"
				></div>
			</div>
		{/if}

		<!-- Step -->
		<button
			type="button"
			onclick={() => isClickable && onTabClick(tab.id)}
			class="flex items-center {inline
				? 'shrink-0 flex-row gap-1.5'
				: 'flex-col gap-1.5 phone:min-h-11 phone:min-w-11'} {isClickable
				? 'cursor-pointer'
				: 'cursor-default'}"
			aria-current={isCurrent ? 'step' : undefined}
			aria-disabled={tab.disabled ? 'true' : undefined}
			tabindex={isClickable ? 0 : -1}
		>
			<!-- Circle -->
			<div
				class="flex items-center justify-center rounded-full font-semibold transition-colors
				{inline ? 'h-6 w-6 text-xs' : 'h-8 w-8 text-sm'}
				{isCurrent
					? 'bg-blue-600 text-white'
					: isCompleted
						? 'bg-blue-600 text-white'
						: tab.disabled
							? 'bg-gray-200 text-gray-400 opacity-50 dark:bg-gray-700 dark:text-gray-500'
							: 'bg-gray-200 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
			>
				{#if isCompleted}
					<Check class={inline ? 'h-3.5 w-3.5' : 'h-4 w-4'} />
				{:else}
					{i + 1}
				{/if}
			</div>

			<!-- Label. Below `md` only the current step shows its label, so five or six steps fit
			     a phone; the others stay readable to screen readers. -->
			<span
				class="text-center text-xs whitespace-nowrap
				{isCurrent ? '' : 'sr-only md:not-sr-only'}
				{isCurrent
					? 'font-semibold text-primary'
					: isCompleted
						? 'text-secondary'
						: tab.disabled
							? 'text-muted opacity-50'
							: 'text-muted'}"
			>
				{tab.label}
			</span>
		</button>
	{/each}
</nav>

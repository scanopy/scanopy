<script lang="ts">
	import type { Snippet } from 'svelte';
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import { metaCheckText, metaDescriptionWith } from '#lib/i18n/metadata.ts';
	import { troubleshootingChecks } from '#lib/shared/stores/metadata.ts';
	import {
		checkSteps,
		type CheckHost,
		type CheckSlots,
		type TroubleshootingCheck
	} from './troubleshooting-checks';

	/** One check of a troubleshooting checklist, from its generated texts and commands. */
	let {
		check,
		host,
		slots = {},
		checked,
		onToggle,
		commands = 'block',
		stepsAsHeadings = false,
		children
	}: {
		check: TroubleshootingCheck;
		host: CheckHost;
		slots?: CheckSlots;
		checked: boolean;
		onToggle: () => void;
		commands?: 'block' | 'inline';
		/** The steps are places to look, each titled, not instructions to follow in order. */
		stepsAsHeadings?: boolean;
		/** What only the app can add below the steps, such as a button. */
		children?: Snippet;
	} = $props();

	let item = $derived(troubleshootingChecks.getItem(check));
	let description = $derived(
		metaDescriptionWith('troubleshooting_checks', check, slots, item?.description ?? '')
	);
	let steps = $derived(checkSteps(check, host, slots));
	let note = $derived(item?.metadata.note);
</script>

<ChecklistItem label={troubleshootingChecks.getName(check)} {checked} {onToggle}>
	{#snippet detail()}
		{#if description}
			<p class="text-sm text-tertiary">{description}</p>
		{/if}
		{#each steps as step (step.type)}
			{#if step.text}
				<p
					class={stepsAsHeadings
						? 'mt-2 text-sm font-medium text-secondary'
						: 'text-sm text-tertiary'}
				>
					{step.text}
				</p>
			{/if}
			{#if step.command}
				<CopyableValue variant={commands} value={step.command} />
			{/if}
		{/each}
		{#if note}
			<p class="text-sm text-tertiary italic">{metaCheckText(check, 'note', {}, note)}</p>
		{/if}
		{@render children?.()}
	{/snippet}
</ChecklistItem>

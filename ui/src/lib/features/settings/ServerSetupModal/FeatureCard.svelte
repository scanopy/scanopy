<script lang="ts">
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { discovery_learnMoreDocs } from '#lib/paraglide/messages.js';

	/**
	 * One server feature on the setup modal's Features step: what turning it on does, what the
	 * server does without it, and where the docs cover it. The checkbox is the feature's boolean
	 * form field; the settings it needs are asked for on the next step.
	 */
	let {
		field,
		id,
		Icon,
		title,
		description,
		without,
		docs
	}: {
		field: AnyFieldApi;
		id: string;
		Icon: IconComponent;
		title: string;
		description: string;
		without: string;
		docs?: { href: string; linkText: string };
	} = $props();

	let checked = $derived(field.state.value === true);
</script>

<div class="card-static card flex flex-col p-0 {checked ? 'card-selected' : ''}">
	<label class="flex flex-1 cursor-pointer items-start gap-3 p-4" for={id}>
		<input
			type="checkbox"
			{id}
			class="checkbox-card mt-1 h-4 w-4 shrink-0"
			{checked}
			onchange={(e) => field.handleChange(e.currentTarget.checked)}
		/>
		<div
			class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {checked
				? 'bg-blue-500/20 text-blue-400'
				: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
		>
			<Icon class="h-5 w-5" />
		</div>
		<div class="min-w-0 space-y-1">
			<div class="text-sm font-medium text-primary">{title}</div>
			<p class="text-sm text-secondary">{description}</p>
			<p class="text-xs text-tertiary">{without}</p>
		</div>
	</label>
	{#if docs}
		<DocsHint
			class="px-4 pb-3 pl-[5.75rem]"
			text={discovery_learnMoreDocs()}
			href={docs.href}
			linkText={docs.linkText}
		/>
	{/if}
</div>

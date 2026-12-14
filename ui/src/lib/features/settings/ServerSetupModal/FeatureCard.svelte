<script lang="ts">
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import { ExternalLink } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { discovery_learnMoreDocs } from '#lib/paraglide/messages.js';

	/**
	 * One server feature on the setup modal's Features step: what turning it on does, what the
	 * server does without it, and where the docs cover it, as one paragraph. The checkbox is the
	 * feature's boolean form field; the settings it needs are asked for on the next step.
	 */
	let {
		field,
		id,
		Icon,
		title,
		description,
		without,
		docs,
		lockedReason
	}: {
		field: AnyFieldApi;
		id: string;
		Icon: IconComponent;
		title: string;
		description: string;
		without: string;
		docs?: { href: string; linkText: string };
		/** Why the feature is always on here. Checks and locks the card, in place of the without-it line. */
		lockedReason?: string;
	} = $props();

	let checked = $derived(lockedReason != null || field.state.value === true);
	// DocsHint's sentence, set inline so the docs link continues the paragraph.
	const docsParts = discovery_learnMoreDocs().split('%link%');
</script>

<!-- The reason also shows on hover: a disabled checkbox fires no pointer events. -->
<div
	class="card-static card p-0 {checked ? 'card-selected' : ''} {lockedReason ? 'opacity-60' : ''}"
	use:tooltip
	data-tooltip={lockedReason ?? null}
>
	<label
		class="flex items-start gap-3 p-4 {lockedReason ? 'cursor-not-allowed' : 'cursor-pointer'}"
		for={id}
	>
		<input
			type="checkbox"
			{id}
			class="checkbox-card mt-1 h-4 w-4 shrink-0"
			{checked}
			disabled={lockedReason != null}
			onchange={(e) => field.handleChange(e.currentTarget.checked)}
		/>
		<div
			class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {checked
				? 'bg-blue-500/20 text-blue-400'
				: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
		>
			<Icon class="h-5 w-5" />
		</div>
		<div class="min-w-0">
			<div class="text-sm font-medium text-primary">{title}</div>
			<p class="mt-1 text-sm text-secondary">
				{description}
				{lockedReason ?? without}
				{#if docs}
					{docsParts[0]}<a
						href={docs.href}
						target="_blank"
						rel="external noopener noreferrer"
						class="text-blue-500 hover:underline"
						>{docs.linkText}<ExternalLink class="ml-0.5 inline h-3 w-3" /></a
					>{docsParts[1] ?? ''}
				{/if}
			</p>
		</div>
	</label>
</div>

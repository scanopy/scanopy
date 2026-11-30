<script lang="ts">
	import type { AnyFieldApi } from '@tanstack/svelte-form';
	import { ChevronDown, ExternalLink } from '@lucide/svelte';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { common_details, discovery_learnMoreDocs } from '#lib/paraglide/messages.js';

	/**
	 * A feature that starts on, as one compact row on the setup modal's Features step: its title and
	 * checkbox, with Details opening what it does, what happens if it's left off and its docs. The
	 * same field as a `FeatureCard`, kept quiet so the choices still to make stand out.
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
		/** Why the feature can't be turned off here. Checks and locks the row, in place of the off line. */
		lockedReason?: string;
	} = $props();

	let checked = $derived(lockedReason != null || field.state.value === true);
	let open = $state(false);
	// DocsHint's sentence, set inline so the docs link continues the paragraph.
	const docsParts = discovery_learnMoreDocs().split('%link%');
</script>

<div class="px-3 py-2 {lockedReason ? 'opacity-60' : ''}">
	<!-- The reason sits on the row, not the checkbox: a disabled input fires no pointer events. -->
	<div class="flex items-center gap-3" use:tooltip data-tooltip={lockedReason ?? null}>
		<input
			type="checkbox"
			{id}
			class="checkbox-card h-4 w-4 shrink-0 {lockedReason ? 'cursor-not-allowed' : ''}"
			{checked}
			disabled={lockedReason != null}
			onchange={(e) => field.handleChange(e.currentTarget.checked)}
		/>
		<Icon class="h-4 w-4 shrink-0 text-secondary" />
		<label for={id} class="min-w-0 flex-1 text-sm text-primary">{title}</label>
		<button
			type="button"
			class="flex shrink-0 items-center gap-1 text-xs text-link hover:underline"
			aria-expanded={open}
			aria-controls="{id}-details"
			onclick={() => (open = !open)}
		>
			{common_details()}
			<ChevronDown class="h-3 w-3 transition-transform {open ? 'rotate-180' : ''}" />
		</button>
	</div>
	{#if open}
		<p id="{id}-details" class="mt-1 pl-14 text-sm text-secondary">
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
	{/if}
</div>

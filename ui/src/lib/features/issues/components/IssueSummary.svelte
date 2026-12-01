<script lang="ts">
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import { MAX_ITEMS_IN_CELL, entityRef } from '#lib/shared/components/data/types.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import { common_moreItems } from '#lib/paraglide/messages.js';
	import type { IssueRowView } from '../issue-row-view';

	let { view }: { view: IssueRowView } = $props();

	let showAll = $state(false);
	let visible = $derived(showAll ? view.subjects : view.subjects.slice(0, MAX_ITEMS_IN_CELL));
	let overflow = $derived(view.subjects.length - visible.length);
</script>

<!-- The title names the problem; the chips beside it name what it's about, one entity each.
     Chips sit above any click target around them, so they hover and open on their own. Under it,
     what is wrong, then what clears it, with any server settings to change. -->
<div class="space-y-1">
	<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
		<p class="text-sm font-medium text-primary">{view.title}</p>
		{#each visible as subject (`${subject.type}:${subject.id}`)}
			<span class="pointer-events-auto relative z-10">
				<EntityTag
					entityRef={entityRef(
						subject.type,
						subject.id,
						subject.data ?? { id: subject.id, name: subject.label }
					)}
					label={subject.label}
					color={entities.getColorHelper(subject.type).color}
				/>
			</span>
		{/each}
		{#if overflow > 0}
			<button
				type="button"
				onclick={() => (showAll = true)}
				class="pointer-events-auto relative z-10 text-xs text-tertiary transition-colors hover:text-secondary"
			>
				{common_moreItems({ count: overflow })}
			</button>
		{/if}
	</div>
	{#if view.sentence}
		<p class="text-sm text-tertiary">{view.sentence}</p>
	{/if}
	{#if view.fixSentence}
		<p class="text-sm text-secondary">{view.fixSentence}</p>
	{/if}
	{#if view.envVars.length > 0}
		<div class="pointer-events-auto relative z-10 flex flex-wrap gap-1">
			{#each view.envVars as envVar (envVar)}
				<CopyableValue value={envVar} variant="inline" />
			{/each}
		</div>
	{/if}
</div>

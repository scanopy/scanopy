<script lang="ts">
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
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
     what is wrong. The fix is the row's action, and anything it needs is where it happens. -->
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
</div>

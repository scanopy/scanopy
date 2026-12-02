<script lang="ts">
	import type { SetupRowView } from '../setup-row-view';

	let {
		view,
		done = false
	}: {
		view: SetupRowView;
		/** A done step shows its title alone. */
		done?: boolean;
	} = $props();
</script>

<div class="space-y-1">
	<p class="text-sm font-medium {done ? 'text-secondary' : 'text-primary'}">{view.title}</p>
	{#if !done && view.sentence}
		<p class="text-sm text-tertiary">
			{view.sentence}
		</p>
	{/if}
</div>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import SupportOptions from '#lib/features/support/SupportOptions.svelte';
	import {
		daemons_troubleshoot_followSteps,
		daemons_troubleshoot_stillStuck,
		daemons_troubleshoot_stillStuckDesc
	} from '#lib/paraglide/messages.js';

	/**
	 * The frame of an install flow's troubleshooting: an intro, the caller's checklist rows
	 * (`ChecklistItem`s), and the support options at the end. The intro and footer read the same
	 * for anything installed, so they keep the daemon checklist's text.
	 */
	let {
		children,
		guide
	}: {
		children: Snippet;
		/** The docs the support options link first, when not the daemon setup guide. */
		guide?: { url: string; description: string };
	} = $props();
</script>

<div class="card-static card divide-y divide-gray-200 dark:divide-gray-700">
	<p class="pb-3 text-sm text-secondary">{daemons_troubleshoot_followSteps()}</p>

	{@render children()}

	<div class="pt-3">
		<h3 class="text-sm font-semibold text-primary">{daemons_troubleshoot_stillStuck()}</h3>
		<p class="mt-0.5 text-xs text-tertiary">{daemons_troubleshoot_stillStuckDesc()}</p>
		<div class="mt-3">
			<SupportOptions isTroubleshooting={true} {guide} />
		</div>
	</div>
</div>

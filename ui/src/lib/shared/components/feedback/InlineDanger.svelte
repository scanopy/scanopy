<script lang="ts">
	import { AlertTriangle } from '@lucide/svelte';
	import type { Snippet } from 'svelte';
	import BaseInlineFeedback from './BaseInlineFeedback.svelte';

	let {
		title = 'Error',
		body = null,
		dismissableKey = null,
		children
	}: {
		title?: string;
		body?: string | null;
		dismissableKey?: string | null;
		/** An action that belongs to the message. See `BaseInlineFeedback`. */
		children?: Snippet;
	} = $props();
</script>

<BaseInlineFeedback
	{title}
	{body}
	{dismissableKey}
	{children}
	Icon={AlertTriangle}
	borderColor="border-red-200 dark:border-red-600/30"
	bgColor="bg-red-50 dark:bg-red-900/20"
	textColor="text-danger"
/>

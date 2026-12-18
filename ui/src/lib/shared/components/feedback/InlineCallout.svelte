<script lang="ts">
	import { ClipboardList } from '@lucide/svelte';
	import type { Snippet } from 'svelte';
	import BaseInlineFeedback from './BaseInlineFeedback.svelte';

	/** A neutral aside, for content that sits beside the flow without warning or informing. */
	let {
		title = '',
		body = null,
		dismissableKey = null,
		children
	}: {
		title?: string;
		body?: string | null;
		dismissableKey?: string | null;
		children?: Snippet;
	} = $props();
</script>

<BaseInlineFeedback
	{title}
	{body}
	{dismissableKey}
	{children}
	Icon={ClipboardList}
	borderColor="border-gray-200 dark:border-gray-700"
	bgColor="bg-gray-50 dark:bg-gray-800/50"
	textColor="text-secondary"
/>

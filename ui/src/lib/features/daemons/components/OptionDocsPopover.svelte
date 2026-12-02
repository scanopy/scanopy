<script lang="ts">
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';

	/** A segmented-control option's popover: what the option does, then the guide for it. */
	interface Props {
		description?: string;
		/** The hint sentence, with `%link%` where the link goes. */
		text: string;
		href: string;
		linkText: string;
	}

	let { description, text, href, linkText }: Props = $props();
</script>

<div class="max-w-xs space-y-1 px-3 py-2 text-xs text-secondary">
	{#if description}
		<p>{description}</p>
	{/if}
	<DocsHint {text} {href} {linkText} />
</div>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import InlineDanger from './InlineDanger.svelte';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import { captureError, currentPage } from '#lib/shared/utils/analytics.ts';
	import {
		common_sectionFailedSubtitle,
		common_sectionFailedTitle,
		common_tryAgain,
		support_reportBug
	} from '#lib/paraglide/messages.js';

	/**
	 * A part of the page that fails alone. An error while it renders (a keyed list with a duplicate
	 * key, a read of a missing field) replaces this part with an error state, and the rest of the
	 * page keeps working. Without one, the error reaches SvelteKit and the whole app turns into its
	 * error page. Wrap a region around the lists it draws: a boundary catches only errors from
	 * inside it.
	 */
	let {
		region,
		children
	}: {
		/** Which part of the app this is, for error tracking: `tab:hosts`, `inspector`, `modal`. */
		region: string;
		children: Snippet;
	} = $props();

	let reporting = $state(false);
	let reportedError = $state<unknown>(null);

	function onerror(error: unknown) {
		console.error(`[RegionBoundary:${region}]`, error);
		captureError(error, region);
	}
</script>

<svelte:boundary {onerror}>
	{@render children()}

	{#snippet failed(error, reset)}
		<div class="p-2" data-region-failed={region}>
			<InlineDanger title={common_sectionFailedTitle()} body={common_sectionFailedSubtitle()}>
				<div class="mt-2 flex flex-wrap gap-2">
					<button type="button" class="btn-secondary" onclick={reset}>{common_tryAgain()}</button>
					<button
						type="button"
						class="btn-secondary"
						onclick={() => {
							reportedError = error;
							reporting = true;
						}}
					>
						{support_reportBug()}
					</button>
				</div>
			</InlineDanger>
		</div>
	{/snippet}
</svelte:boundary>

{#if reporting}
	<ReportBugModal
		context={{ type: 'UiError', error: reportedError, page: currentPage() }}
		isOpen={reporting}
		onClose={() => (reporting = false)}
	/>
{/if}

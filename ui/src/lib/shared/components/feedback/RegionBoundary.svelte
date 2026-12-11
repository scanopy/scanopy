<script lang="ts">
	import type { Snippet } from 'svelte';
	import InlineDanger from './InlineDanger.svelte';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import { currentPage } from '#lib/shared/utils/analytics.ts';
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
	 * inside it. `handleError` in `hooks.client.ts` logs and reports the error before it gets here.
	 */
	let {
		region,
		children
	}: {
		/** Which part of the app this is, marked on the error state: `tab:hosts`, `inspector:node`. */
		region: string;
		children: Snippet;
	} = $props();

	// SvelteKit hands a boundary the error `handleError` returned.
	let reportedError = $state<App.Error | null>(null);

	/**
	 * Mount the report on the body. A region can sit inside a transformed panel (the topology
	 * inspector), which would otherwise hold the modal's fixed position to the panel.
	 */
	function toBody(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:boundary>
	{@render children()}

	{#snippet failed(error, reset)}
		<div class="p-2" data-region-failed={region}>
			<InlineDanger title={common_sectionFailedTitle()} body={common_sectionFailedSubtitle()}>
				<div class="mt-2 flex flex-wrap gap-2">
					<button type="button" class="btn-secondary" onclick={reset}>{common_tryAgain()}</button>
					<button
						type="button"
						class="btn-secondary"
						onclick={() => (reportedError = error as App.Error)}
					>
						{support_reportBug()}
					</button>
				</div>
			</InlineDanger>
		</div>
	{/snippet}
</svelte:boundary>

{#if reportedError}
	<div use:toBody>
		<ReportBugModal
			context={{ type: 'UiError', error: reportedError, page: currentPage() }}
			isOpen={true}
			onClose={() => (reportedError = null)}
		/>
	</div>
{/if}

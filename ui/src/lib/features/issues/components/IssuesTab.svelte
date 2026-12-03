<script lang="ts">
	import { untrack } from 'svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import LoadFailedState from '#lib/shared/components/layout/LoadFailedState.svelte';
	import { loadFailure } from '#lib/shared/utils/load-failure.ts';
	import type { TabProps } from '#lib/shared/types.ts';
	import { useIssueSummaryQuery } from '../queries';
	import IssuesTable from './IssuesTable.svelte';

	let { isActive = false }: TabProps = $props();

	const summaryQuery = useIssueSummaryQuery();

	let summary = $derived(summaryQuery.data);
	let pageLoad = $derived(loadFailure(summaryQuery));

	// Refetch when the tab opens. Untracked: reading `refetch` off a query subscribes to every
	// change of its result, and each refetch changes it, so the effect would refetch in a loop.
	$effect(() => {
		if (isActive) {
			untrack(() => {
				summaryQuery.refetch();
			});
		}
	});
</script>

{#if pageLoad.failed}
	<LoadFailedState onRetry={pageLoad.retry} />
{:else if summaryQuery.isPending}
	<Loading />
{:else if summary}
	<IssuesTable issueSites={summary.site_ids} {isActive} />
{/if}

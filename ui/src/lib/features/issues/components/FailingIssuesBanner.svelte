<script lang="ts">
	import { onMount } from 'svelte';
	import { OctagonAlert } from '@lucide/svelte';
	import AppBanner from '#lib/shared/components/feedback/AppBanner.svelte';
	import { issueTypes } from '#lib/shared/stores/metadata.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import {
		common_andNMore,
		issues_failingBanner,
		issues_viewIssues
	} from '#lib/paraglide/messages.js';
	import { useIssueSummaryQuery } from '../queries';
	import { failingIssues } from '../issue-list';
	import {
		FAILING_BANNER_NAMED,
		failingBannerShows,
		failingKeys,
		readDismissedFailingKeys,
		writeDismissedFailingKeys
	} from '../failing-banner';

	let { enabled }: { enabled: boolean } = $props();

	const summaryQuery = useIssueSummaryQuery({ enabled: () => enabled });

	let failing = $derived(failingIssues(summaryQuery.data));
	let openKeys = $derived(failingKeys(failing));
	let dismissedKeys = $state<string[] | null>(null);
	onMount(() => {
		dismissedKeys = readDismissedFailingKeys();
	});
	let shows = $derived(enabled && failingBannerShows(openKeys, dismissedKeys));

	// The first two Failing Issue types by name, then how many more types are open.
	let body = $derived.by(() => {
		const names = [...new Set(failing.map((issue) => issueTypes.getName(issue.issue_type)))];
		const listed = names.slice(0, FAILING_BANNER_NAMED);
		const more = names.length - listed.length;
		return issues_failingBanner({
			issues: joinList(
				more > 0 ? [...listed, common_andNMore({ count: more })] : listed,
				'conjunction'
			)
		});
	});

	function dismiss() {
		writeDismissedFailingKeys(openKeys);
		dismissedKeys = openKeys;
	}
</script>

{#if shows}
	<!-- No `dismissableKey`: the dismissal covers the Failing Issues open now, so the banner
	     returns when another opens. -->
	<AppBanner variant="danger" icon={OctagonAlert} {body} onDismiss={dismiss}>
		{#snippet actions()}
			<button
				type="button"
				onclick={() => (window.location.hash = 'issues')}
				class="ml-2 rounded-sm px-2 py-0.5 text-xs font-medium underline hover:no-underline"
			>
				{issues_viewIssues()}
			</button>
		{/snippet}
	</AppBanner>
{/if}

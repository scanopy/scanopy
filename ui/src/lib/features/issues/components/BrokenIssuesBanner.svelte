<script lang="ts">
	import { onMount } from 'svelte';
	import { OctagonAlert } from '@lucide/svelte';
	import AppBanner from '#lib/shared/components/feedback/AppBanner.svelte';
	import { issueTypes } from '#lib/shared/stores/metadata.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import {
		common_andNMore,
		issues_brokenBanner,
		issues_viewIssues
	} from '#lib/paraglide/messages.js';
	import { useIssueSummaryQuery } from '../queries';
	import { brokenIssues } from '../issue-list';
	import {
		BROKEN_BANNER_NAMED,
		brokenBannerShows,
		brokenKeys,
		readDismissedBrokenKeys,
		writeDismissedBrokenKeys
	} from '../broken-banner';

	let { enabled }: { enabled: boolean } = $props();

	const summaryQuery = useIssueSummaryQuery({ enabled: () => enabled });

	let broken = $derived(brokenIssues(summaryQuery.data));
	let openKeys = $derived(brokenKeys(broken));
	let dismissedKeys = $state<string[] | null>(null);
	onMount(() => {
		dismissedKeys = readDismissedBrokenKeys();
	});
	let shows = $derived(enabled && brokenBannerShows(openKeys, dismissedKeys));

	// The first two Broken Issue types by name, then how many more types are open.
	let body = $derived.by(() => {
		const names = [...new Set(broken.map((issue) => issueTypes.getName(issue.issue_type)))];
		const listed = names.slice(0, BROKEN_BANNER_NAMED);
		const more = names.length - listed.length;
		return issues_brokenBanner({
			issues: joinList(
				more > 0 ? [...listed, common_andNMore({ count: more })] : listed,
				'conjunction'
			)
		});
	});

	function dismiss() {
		writeDismissedBrokenKeys(openKeys);
		dismissedKeys = openKeys;
	}
</script>

{#if shows}
	<!-- No `dismissableKey`: the dismissal covers the Broken Issues open now, so the banner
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

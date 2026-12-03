<script lang="ts">
	import { onMount } from 'svelte';
	import { CalendarClock, OctagonAlert } from '@lucide/svelte';
	import AppBanner from '#lib/shared/components/feedback/AppBanner.svelte';
	import { issueTypes } from '#lib/shared/stores/metadata.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import {
		common_andNMore,
		issues_deadlineBanner,
		issues_deadlineBannerMore,
		issues_criticalBanner,
		issues_criticalBannerOne,
		issues_viewIssues
	} from '#lib/paraglide/messages.js';
	import { useIssueSummaryQuery } from '../queries';
	import { deadlineIssues, criticalIssues } from '../issue-list';
	import {
		CRITICAL_BANNER_NAMED,
		bannerKeys,
		bannerShows,
		readDismissedKeys,
		writeDismissedKeys
	} from '../issue-banner';

	/** The open Critical Issues, or the Deadline Issues due within a week. */
	let { enabled, priority }: { enabled: boolean; priority: 'Critical' | 'Deadline' } = $props();

	const summaryQuery = useIssueSummaryQuery({ enabled: () => enabled });

	let issues = $derived(
		priority === 'Critical' ? criticalIssues(summaryQuery.data) : deadlineIssues(summaryQuery.data)
	);
	let openKeys = $derived(bannerKeys(issues));
	let dismissedKeys = $state<string[] | null>(null);
	onMount(() => {
		dismissedKeys = readDismissedKeys(priority);
	});
	let shows = $derived(enabled && bannerShows(openKeys, dismissedKeys));

	let body = $derived.by(() => {
		if (priority === 'Deadline') {
			// The soonest deadline by name and date, then how many more are due within the week.
			const [soonest, ...rest] = issues;
			if (!soonest?.deadline) return '';
			const issue = issueTypes.getName(soonest.issue_type);
			const date = formatLongDate(soonest.deadline);
			return rest.length > 0
				? issues_deadlineBannerMore({ issue, date, count: rest.length })
				: issues_deadlineBanner({ issue, date });
		}
		// How many Critical Issues are open, then the first two types by name and how many more
		// types there are.
		if (issues.length === 1) {
			return issues_criticalBannerOne({ issue: issueTypes.getName(issues[0].issue_type) });
		}
		const names = [...new Set(issues.map((issue) => issueTypes.getName(issue.issue_type)))];
		const listed = names.slice(0, CRITICAL_BANNER_NAMED);
		const more = names.length - listed.length;
		return issues_criticalBanner({
			count: issues.length,
			issues: joinList(
				more > 0 ? [...listed, common_andNMore({ count: more })] : listed,
				'conjunction'
			)
		});
	});

	function dismiss() {
		writeDismissedKeys(priority, openKeys);
		dismissedKeys = openKeys;
	}
</script>

{#if shows}
	<!-- No `dismissableKey`: the dismissal covers the Issues shown now, so the banner returns when
	     another appears, or a Deadline Issue's date moves. -->
	<AppBanner
		variant={priority === 'Critical' ? 'danger' : 'warning'}
		icon={priority === 'Critical' ? OctagonAlert : CalendarClock}
		{body}
		onDismiss={dismiss}
	>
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

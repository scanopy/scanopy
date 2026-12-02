import { Ellipsis } from '@lucide/svelte';
import { MAX_ITEMS_IN_CELL, type TagProps } from '#lib/shared/components/data/types.ts';
import { issuePriorities, issueTypes } from '#lib/shared/stores/metadata.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import type { IconComponent } from '#lib/shared/utils/types.ts';
import { common_moreItems } from '#lib/paraglide/messages.js';
import { useIssueSummaryQuery } from './queries';
import type { OpenIssueSummary } from './issue-list';

/** Opens the Issues tab filtered to one Issue type, or unfiltered. */
function openIssues(issueType?: string) {
	return (e: MouseEvent) => {
		// The chip sits on a row whose own click opens the entity.
		e.stopPropagation();
		openTab('issues', new URLSearchParams(issueType ? { types: issueType } : undefined));
	};
}

/** One chip for one open Issue: its type's name, in its priority's color and icon. */
function issueChip(issue: OpenIssueSummary): TagProps {
	return {
		icon: issuePriorities.getIconComponent(issue.priority),
		color: issuePriorities.getColorHelper(issue.priority).color,
		title: `${issuePriorities.getName(issue.priority)}: ${issueTypes.getName(issue.issue_type)}`,
		onclick: openIssues(issue.issue_type)
	};
}

/**
 * The open Issues that name `entityId`, as row badges: one chip per Issue, most urgent first, up
 * to `MAX_ITEMS_IN_CELL`, then one that says how many more and opens the Issues tab.
 */
export function issueChipsFor(open: OpenIssueSummary[], entityId: string): TagProps[] {
	const rank = (issue: OpenIssueSummary) =>
		issuePriorities.getItems().findIndex((p) => p.id === issue.priority);
	const named = open
		.filter((issue) => issue.entity_ids.includes(entityId))
		.sort((a, b) => rank(a) - rank(b));
	const shown = named.slice(0, MAX_ITEMS_IN_CELL);
	const more = named.length - shown.length;
	return [
		...shown.map(issueChip),
		...(more > 0
			? [
					{
						icon: Ellipsis as IconComponent,
						color: 'Gray' as const,
						title: common_moreItems({ count: more }),
						onclick: openIssues()
					}
				]
			: [])
	];
}

/**
 * Row badges for a list of daemons, scans, credentials or sites: a chip for each open Issue that
 * names the row's entity, from the summary the Bell counts, so the two can't disagree. Call
 * during component init.
 */
export function useIssueRowBadges(): (entity: { id: string }) => TagProps[] {
	const summaryQuery = useIssueSummaryQuery();
	return (entity) => issueChipsFor(summaryQuery.data?.open ?? [], entity.id);
}

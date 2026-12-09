import type { TagProps } from '#lib/shared/components/data/types.ts';
import { issuePriorities, issueTypes } from '#lib/shared/stores/metadata.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import { common_moreItems } from '#lib/paraglide/messages.js';
import { useIssueSummaryQuery } from './queries';
import type { OpenIssueSummary } from './issue-list';

/** Opens the Issues tab, unfiltered, so the entity's Issue sits among the rest. */
function openIssues(e: MouseEvent) {
	// The chip sits on a row whose own click opens the entity.
	e.stopPropagation();
	openTab('issues', new URLSearchParams());
}

/**
 * The chip for the open Issues whose fix happens on `entityId`: one chip, in the most urgent one's
 * priority color and icon, named in its tooltip with a count of any others. None when no Issue's
 * fix happens there.
 */
export function issueChipsFor(open: OpenIssueSummary[], entityId: string): TagProps[] {
	const rank = (issue: OpenIssueSummary) =>
		issuePriorities.getItems().findIndex((p) => p.id === issue.priority);
	const named = open
		.filter((issue) => issue.fix_entity_ids.includes(entityId))
		.sort((a, b) => rank(a) - rank(b));
	const [top] = named;
	if (!top) return [];
	const name = `${issuePriorities.getName(top.priority)}: ${issueTypes.getName(top.issue_type)}`;
	const more = named.length - 1;
	return [
		{
			icon: issuePriorities.getIconComponent(top.priority),
			color: issuePriorities.getColorHelper(top.priority).color,
			title: more > 0 ? `${name}, ${common_moreItems({ count: more })}` : name,
			onclick: openIssues
		}
	];
}

/**
 * Row badges for a list of daemons, scans, credentials or sites: the chip for the open Issues
 * fixed on the row's entity, from the summary the Bell counts, so the two can't disagree. Call
 * during component init.
 */
export function useIssueRowBadges(): (entity: { id: string }) => TagProps[] {
	const summaryQuery = useIssueSummaryQuery();
	return (entity) => issueChipsFor(summaryQuery.data?.open ?? [], entity.id);
}

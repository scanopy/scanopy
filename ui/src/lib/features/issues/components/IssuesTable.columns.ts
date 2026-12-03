import type { Snippet } from 'svelte';
import type { components, operations } from '#lib/api/schema';
import { defineFields } from '#lib/shared/components/data/types.ts';
import { siteItems } from '#lib/features/sites/columns.ts';
import type { Site } from '#lib/features/sites/types.ts';
import { issueCategories, issuePriorities, issueTypes } from '#lib/shared/stores/metadata.ts';
import {
	common_category,
	common_deadline,
	common_health,
	common_integration,
	common_issue,
	common_priority,
	common_sites,
	issues_type,
	issues_warningCode
} from '#lib/paraglide/messages.js';
import { issueCategoryOf, issuePriorityOf, type IssueEntry } from '../issue-list';

type IssueOrderField = components['schemas']['IssueOrderField'];
/** The Issues endpoint's query params, which the filters are sent and linked as. */
type IssueListParam = keyof NonNullable<operations['get_issues']['parameters']['query']>;

/** What the Issue columns read from the table, each as a getter so values stay live. */
export interface IssueColumnsContext {
	sites: () => Site[];
	/** The sites the org's Issues are on: the site filter's options. */
	issueSites: () => string[];
	/** The Issue column's content: the row's title, chips and sentence. */
	issueCell: Snippet<[IssueEntry, string]>;
}

const categoryOf = (entry: IssueEntry) => issueCategoryOf(entry.item);
const priorityOf = (entry: IssueEntry) => issuePriorityOf(entry.item);

/** A metadata value as the one tag a cell shows: its name, icon and color. */
function tagOf(helpers: typeof issueCategories | typeof issuePriorities, id: string) {
	return [
		{
			id,
			label: helpers.getName(id),
			icon: helpers.getIconComponent(id),
			color: helpers.getColorHelper(id).color
		}
	];
}

/** The Issues table's fields. The server sorts, groups and filters each orderable one. */
export function issueColumns(ctx: IssueColumnsContext) {
	return defineFields<IssueEntry, IssueOrderField, IssueListParam>(
		{
			type: {
				label: common_issue(),
				type: 'string',
				getValue: (entry) => issueTypes.getName(entry.item.type),
				getGroupValue: (entry) => entry.item.type,
				filterable: true,
				serverFiltered: true,
				queryParam: 'types',
				filterOptions: issueTypes.getItems().map((t) => t.id),
				filterLabel: (id) => issueTypes.getName(id),
				getFilterValue: (entry) => entry.item.type,
				display: { primary: true, wrap: true, width: 520, cell: ctx.issueCell }
			},
			priority: {
				label: common_priority(),
				type: 'string',
				getValue: (entry) => issuePriorities.getName(priorityOf(entry)),
				getGroupValue: priorityOf,
				filterable: true,
				serverFiltered: true,
				queryParam: 'priorities',
				filterOptions: issuePriorities.getItems().map((p) => p.id),
				filterLabel: (id) => issuePriorities.getName(id),
				getFilterValue: priorityOf,
				display: {
					group: 'status',
					getItems: (entry) => tagOf(issuePriorities, priorityOf(entry))
				}
			},
			category: {
				label: common_category(),
				type: 'string',
				getValue: (entry) => issueCategories.getName(categoryOf(entry)),
				getGroupValue: categoryOf,
				filterable: true,
				serverFiltered: true,
				queryParam: 'categories',
				filterOptions: issueCategories.getItems().map((c) => c.id),
				filterLabel: (id) => issueCategories.getName(id),
				getFilterValue: categoryOf,
				display: {
					group: 'identity',
					getItems: (entry) => tagOf(issueCategories, categoryOf(entry))
				}
			}
		},
		[
			{
				key: 'site_ids',
				label: common_sites(),
				type: 'array',
				getValue: (entry) => siteItems(entry.site_ids, ctx.sites()).map((s) => s.label),
				filterable: true,
				serverFiltered: true,
				queryParam: 'site_ids',
				filterOptions: ctx.issueSites(),
				filterLabel: (id) => ctx.sites().find((s) => s.id === id)?.name ?? id,
				getFilterValue: (entry) => entry.site_ids,
				display: {
					group: 'relationships',
					hiddenByDefault: true,
					getItems: (entry) => siteItems(entry.site_ids, ctx.sites())
				}
			},
			// The date something stops working, on a Deadline Issue. A Date, so the cell renders it
			// as a compact date.
			{
				key: 'deadline',
				label: common_deadline(),
				type: 'date',
				getValue: (entry) => (entry.deadline ? new Date(entry.deadline) : null),
				display: { group: 'status', hiddenByDefault: true }
			},
			// The wire values of the Issue's enums, as the CSV export writes them.
			{
				key: 'issue_type',
				label: issues_type(),
				type: 'string',
				getValue: (entry) => entry.item.type,
				display: { group: 'identity', hiddenByDefault: true }
			},
			{
				key: 'health',
				label: common_health(),
				type: 'string',
				getValue: (entry) => (entry.item.type === 'DaemonHealth' ? entry.item.health : ''),
				display: { group: 'status', hiddenByDefault: true }
			},
			{
				key: 'integration',
				label: common_integration(),
				type: 'string',
				getValue: (entry) => ('integration' in entry.item ? entry.item.integration : ''),
				display: { group: 'identity', hiddenByDefault: true }
			},
			{
				key: 'warning_code',
				label: issues_warningCode(),
				type: 'string',
				getValue: (entry) => (entry.item.type === 'RunWarnings' ? entry.item.code : ''),
				display: { group: 'status', hiddenByDefault: true }
			}
		]
	);
}

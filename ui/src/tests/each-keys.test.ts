import { describe, expect, it } from 'vitest';

/**
 * A keyed `{#each}` throws `each_key_duplicate` when two items share a key, and the error takes
 * down everything up to the nearest `RegionBoundary`. Four of these reached users: a sort select
 * with two fields keyed `created_at`, inspector chips reaching one subnet through two addresses,
 * the Issues list keying two integrations by their shared host (GH #902), and inspector identifier
 * rows keyed by an address two IP address entities shared (GH #906).
 *
 * An id from one API array is unique. A label, a formatted value or anything reached through a
 * join is not, unless the list is deduplicated where it is built. So a key must be id-like or an
 * index, or the block is listed below with the reason its key is unique.
 */
const sources = import.meta.glob('../{lib,routes}/**/*.svelte', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

/**
 * Keys that are not id-like, each with why it can't repeat. Keyed by `<path under src>::<key>`.
 * A static list is one this app wrote (a constant, an enum's variants, a fixed option set).
 * "Deduplicated" means the list is built through a Set or Map on that key.
 */
const STATIC = 'a static list';
const OPTIONS = "a control's options: two with one value would be one choice";
const ACTIONS = 'actions the caller writes: two with one label would read as one action';
const ALLOWED: Record<string, string> = {
	'lib/features/topology/components/panel/inspectors/shared/FieldValue.svelte::value':
		'deduplicated in detailRows (GH #906)',
	'lib/features/topology/components/panel/inspectors/shared/FieldValue.svelte::tag.label':
		'deduplicated by value in detailRows; one metadata value has one name',

	'lib/features/auth/components/AuthMethodSelector.svelte::provider.slug':
		"the slug is a configured provider's identifier",
	'lib/features/settings/AccountTab.svelte::provider.slug':
		"the slug is a configured provider's identifier",
	'lib/features/billing/BillingPlanForm.svelte::plan.type + plan.rate':
		'a plan is one type at one rate',
	'lib/features/billing/BillingPlanForm.svelte::plan.type':
		'filteredPlans holds one rate, so one plan per type',
	'lib/features/billing/BillingPlanForm.svelte::category': 'grouped through a Map',
	'lib/features/billing/BillingPlanForm.svelte::featureKey':
		'each feature sits in one category group',
	'lib/features/billing/BillingPlanForm.svelte::integration': 'deduplicated through a Set',
	'lib/features/billing/CancelSubscriptionModal.svelte::d.value': STATIC,
	'lib/features/billing/InvoiceBillingForm.svelte::licensed.type':
		'the annual rows of the plan fixture: one per type',
	'lib/features/billing/PlanFeatureList.svelte::integration': "the plan's integrations, once each",
	'lib/features/billing/PlanFeatureList.svelte::featureKey':
		'each feature sits under one parent group',
	'lib/features/billing/PlanFeatureList.svelte::group.category': 'one group per category',
	'lib/features/billing/PlanFeatureList.svelte::entry.key':
		'a feature, or a parent grouped through a record, once each',
	'lib/features/billing/ProcurementDocumentsRequest.svelte::doc.name': STATIC,
	'lib/features/billing/ToggleGroup.svelte::option.value': OPTIONS,
	'lib/features/daemons/components/OsSelector.svelte::line':
		"one OS's minimum lines name different architectures or releases",
	'lib/features/credentials/components/CredentialForm.svelte::card.key':
		'field groups are grouped by name, plus one identity card',
	"lib/features/credentials/components/CredentialForm.svelte::group.name ?? '_ungrouped'":
		'field groups are grouped by name',
	'lib/features/credentials/components/CredentialForm.svelte::option.value': OPTIONS,
	'lib/features/daemons/components/CreateDaemonModal/steps/AdvancedStep.svelte::section.name':
		'section names are deduplicated through a Set',
	'lib/features/dependencies/components/DependencyEditModal/EdgeStyleForm.svelte::color': STATIC,
	'lib/features/dependencies/components/DependencyEditModal/EdgeStyleForm.svelte::option.value':
		STATIC,
	'lib/features/discovery/components/DiscoveryModal/CredentialResults.svelte::address':
		'deduplicated through a Set in credentialResultRows',
	'lib/features/discovery/components/DiscoveryModal/CredentialResults.svelte::section.remedy':
		'one section per remedy in the fixture',
	'lib/features/discovery/components/DiscoveryModal/CredentialResults.svelte::entry.key':
		'code and title, grouped through a Map',
	'lib/features/discovery/components/DiscoveryModal/CredentialResults.svelte::row.key':
		'a credential id, or one row per integration grouped through a Map',
	'lib/features/discovery/components/DiscoveryModal/WarningReport.svelte::section.remedy':
		'one section per remedy in the fixture',
	'lib/features/discovery/components/DiscoveryModal/WarningReport.svelte::entry.key':
		'code and title, grouped through a Map',
	'lib/features/hosts/components/HostEditModal/Details/DeviceFactsSection.svelte::section.title':
		STATIC,
	'lib/features/hosts/components/HostEditModal/Details/DeviceFactsSection.svelte::fact.label':
		'a fixed list of distinct fields per section',
	'lib/features/hosts/components/HostEditModal/Services/ServiceConfigPanel.svelte::fact.label':
		'a fixed list of distinct facts',
	'lib/features/hosts/components/InterfaceDetailsCard.svelte::mac': 'deduplicated through a Set',
	'lib/features/hosts/components/UnconfirmedHostModal.svelte::row.label':
		'one row each for three distinct fields',
	'lib/features/hosts/components/UnconfirmedHostModal.svelte::value':
		'one value, or the MACs deduplicated through a Set',
	'lib/features/release-notes/ReleaseNotesModal.svelte::release.version': 'one entry per release',
	'lib/features/settings/ServerSetupModal/steps/InstallOutcome.svelte::link.href': STATIC,
	'lib/features/settings/ServerSetupModal/steps/FeaturesStep.svelte::feature.field': STATIC,
	'lib/features/daemons/components/TroubleshootingChecklist.svelte::check': STATIC,
	'lib/shared/components/setup/TroubleshootingPanel.svelte::command': 'a command per CLI source',
	'lib/shared/components/layout/ReportBugModal.svelte::command': 'a command per CLI source',
	'lib/features/daemons/components/TroubleshootingChecklist.svelte::error.type':
		'one entry per log error of the check',
	'lib/features/settings/ServerSetupModal/ServerTroubleshootingChecklist.svelte::check': STATIC,
	'lib/shared/components/setup/TroubleshootingCheckRow.svelte::step.type':
		'a check has one step of a type per host, which a test in checks.rs holds',
	'lib/shared/components/setup/InstallPrerequisites.svelte::prerequisite':
		'one entry per prerequisite',
	'lib/features/settings/SupportTab.svelte::option.description': STATIC,
	'lib/features/settings/SystemTab.svelte::credit.name': STATIC,
	'lib/features/subnets/components/ProvisionalRangeModal.svelte::label':
		'deduplicated through a Set',
	'lib/features/support/SupportOptions.svelte::option.description': STATIC,
	'lib/features/tags/components/TagEditModal.svelte::color': STATIC,
	'lib/features/topology/components/application-wizard/steps/DefineGroupsStep.svelte::suggestion':
		STATIC,
	'lib/features/topology/components/panel/inspectors/InspectorMultiSelect.svelte::group.entityType':
		'grouped through a Map',
	'lib/features/topology/components/panel/inspectors/edges/InspectorEdgeAggregated.svelte::edgeType':
		'grouped through a Map',
	'lib/features/topology/components/panel/inspectors/edges/InspectorEdgeAggregated.svelte::runtime':
		'added only when not already present',
	'lib/features/topology/components/panel/inspectors/nodes/InspectorContainerNode.svelte::section':
		"the view config's section list",
	'lib/features/topology/components/panel/inspectors/nodes/InspectorElementNode.svelte::section':
		"the view config's section list",
	'lib/features/topology/components/panel/inspectors/sections/SectionElementSummary.svelte::entity':
		'deduplicated through a Set',
	'lib/features/topology/components/panel/inspectors/shared/EdgeEnds.svelte::e.side':
		'the two ends of an edge',
	'lib/features/topology/components/panel/options/FilterGroup.svelte::item.value':
		'every caller passes distinct values: tag ids, metadata ids, edge types once each',
	'lib/features/topology/components/panel/options/OptionsContent.svelte::filter.filter_type':
		"the view's declared filters, one per type",
	'lib/features/topology/components/panel/options/OptionsContent.svelte::section.entityType':
		'grouped through a Map',
	'lib/features/topology/components/panel/options/TagFilterGroup.svelte::section.key':
		'a tag group id, or the one loose section',
	'lib/features/topology/components/ViewFiltersEmptyState.svelte::filter.key':
		'a filter type, an entity type deduplicated through a Set, or the tag filter',
	'lib/features/topology/components/visualization/ContainerHeader.svelte::pill.label':
		"the rule's categories or tags deduplicated through a Set; tag names are unique",
	'lib/features/topology/components/visualization/ElementNode.svelte::definition':
		'deduplicated through a Set',
	'lib/features/topology/components/visualization/NodeHandles.svelte::type': STATIC,
	"lib/features/topology/components/visualization/ShortcutsHelpOverlay.svelte::shortcut.keys.join('+')":
		STATIC,
	'lib/features/topology/components/visualization/ShortcutsHelpOverlay.svelte::key': STATIC,
	'lib/shared/components/ButtonMenu.svelte::item.label': ACTIONS,
	'lib/shared/components/api-keys/RoleAccessSummary.svelte::section.label': STATIC,
	'lib/shared/components/api-keys/RoleAccessSummary.svelte::resource':
		"a role's resources, an enum's variants",
	'lib/shared/components/data/DataControls.svelte::action.label': ACTIONS,
	'lib/shared/components/data/controls/ActionMenu.svelte::action.label': ACTIONS,
	'lib/shared/components/data/controls/FieldFilter.svelte::value': 'deduplicated through a Set',
	'lib/shared/components/data/controls/PaginationBar.svelte::size': STATIC,
	'lib/shared/components/data/table/ColumnVisibilityMenu.svelte::key':
		'section keys are deduplicated through a Set',
	'lib/shared/components/data/table/EntityTable.svelte::group.key': 'grouped through a Map',
	'lib/shared/components/data/table/EntityTable.svelte::entryKey(entry)':
		'a row id, or a group key grouped through a Map',
	'lib/shared/components/data/table/RowActions.svelte::action.label': ACTIONS,
	'lib/shared/components/feedback/Toast.svelte::action.label': ACTIONS,
	'lib/shared/components/forms/IconPicker.svelte::name': "the icon catalog's names",
	'lib/shared/components/forms/SegmentedControl.svelte::option.value': OPTIONS,
	'lib/shared/components/forms/input/MultiSelect.svelte::option?.id ?? option.value': OPTIONS,
	'lib/shared/components/forms/input/RadioGroup.svelte::option.value': OPTIONS,
	'lib/shared/components/forms/input/SelectInput.svelte::option.id ?? option.value': OPTIONS,
	"lib/shared/components/forms/selection/RichSelect.svelte::group.category ?? '__ungrouped__'":
		'grouped through a Map',
	'lib/shared/components/layout/GlobalSearch.svelte::group.type':
		'the search response groups results by entity type'
};

/** An id, an index, or a template or concatenation that includes one. */
function isIdLike(key: string): boolean {
	const k = key.trim();
	if (/^(i|j|index|idx|[a-zA-Z]+Index)$/.test(k)) return true;
	if (/(^|[.?])(id|[a-z_]*_id|[a-zA-Z]*Id)$/.test(k)) return true;
	if (/^[a-zA-Z]*Id$/.test(k) || k === 'id') return true;
	// An id getter: `getItemId(item)`, `displayComponent.getId(option)`.
	if (/[a-zA-Z]*Id\([^()]*\)$/.test(k)) return true;
	// A composite that carries an id or an index stays unique.
	if (/[`+]/.test(k) && /(\bid\b|_id\b|Id\b|\bi\b|\bindex\b)/.test(k)) return true;
	return false;
}

/** Every keyed `{#each}` in `source`: its 1-based line and its key expression. */
export function eachKeys(source: string): { line: number; key: string }[] {
	const found: { line: number; key: string }[] = [];
	let from = 0;
	for (;;) {
		const start = source.indexOf('{#each', from);
		if (start === -1) break;
		// The tag ends at the `}` that closes `{#each`, past any braces inside it.
		let depth = 0;
		let end = start;
		for (; end < source.length; end++) {
			const c = source[end];
			if (c === '{') depth++;
			else if (c === '}' && --depth === 0) break;
		}
		const tag = source.slice(start + '{#each'.length, end).trim();
		from = end + 1;
		if (!tag.endsWith(')')) continue;
		// The key is the trailing parenthesized group.
		let parens = 0;
		let open = tag.length - 1;
		for (; open >= 0; open--) {
			if (tag[open] === ')') parens++;
			else if (tag[open] === '(' && --parens === 0) break;
		}
		const before = tag.slice(0, open);
		// `{#each items as item (key)}`: the group comes after the `as` binding.
		if (!/\bas\b/.test(before)) continue;
		found.push({
			line: source.slice(0, start).split('\n').length,
			key: tag.slice(open + 1, -1).trim()
		});
	}
	return found;
}

function unexplained(): string[] {
	const out: string[] = [];
	for (const [path, source] of Object.entries(sources)) {
		const file = path.replace(/^\.\.\//, '');
		for (const { line, key } of eachKeys(source)) {
			if (isIdLike(key) || ALLOWED[`${file}::${key}`]) continue;
			out.push(`${file}:${line} (${key})`);
		}
	}
	return out.sort();
}

describe('keyed each blocks', () => {
	it('finds the keyed blocks', () => {
		const total = Object.values(sources).reduce((n, s) => n + eachKeys(s).length, 0);
		expect(total).toBeGreaterThan(150);
	});

	it('key every block by an id, or say why its key is unique', () => {
		expect(unexplained()).toEqual([]);
	});

	it('lists no allowance for a block that is gone', () => {
		const present = new Set(
			Object.entries(sources).flatMap(([path, source]) =>
				eachKeys(source).map(({ key }) => `${path.replace(/^\.\.\//, '')}::${key}`)
			)
		);
		expect(Object.keys(ALLOWED).filter((entry) => !present.has(entry))).toEqual([]);
	});

	it('catches a value key and passes an id key', () => {
		const source = [
			'{#each row.values as value (value)}{/each}',
			'{#each hosts as host (host.id)}{/each}',
			'{#each items as item, i (`${item.label}-${i}`)}{/each}',
			'{#each\n\tgroups as group (group.name)}{/each}'
		].join('\n');
		const keys = eachKeys(source);
		expect(keys.map((k) => k.key)).toEqual([
			'value',
			'host.id',
			'`${item.label}-${i}`',
			'group.name'
		]);
		expect(keys.filter((k) => !isIdLike(k.key)).map((k) => k.line)).toEqual([1, 4]);
	});
});

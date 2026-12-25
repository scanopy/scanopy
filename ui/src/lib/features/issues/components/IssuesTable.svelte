<script lang="ts">
	import { ArrowRight, BookOpen, CalendarPlus, CircleCheck, ScanSearch } from '@lucide/svelte';
	import DataControls from '#lib/shared/components/data/DataControls.svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import DaemonTroubleshootingModal from '#lib/shared/components/layout/DaemonTroubleshootingModal.svelte';
	import EmptyState from '#lib/shared/components/layout/EmptyState.svelte';
	import PageTitle from '#lib/shared/components/layout/PageTitle.svelte';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import ServerTroubleshootingModal from '#lib/features/settings/ServerSetupModal/ServerTroubleshootingModal.svelte';
	import { listPageState } from '#lib/shared/components/data/listPage.svelte.ts';
	import type { RowAction, TableDefaults } from '#lib/shared/components/data/types.ts';
	import type { components } from '#lib/api/schema';
	import { TAB_LABELS } from '#lib/shared/entity-ui-config.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { usePreloadStripe } from '#lib/features/billing/stripe.svelte.ts';
	import { canExtendTrial, getTrialDaysLeft } from '#lib/shared/utils/trial.ts';
	import { useExtendTrial } from '#lib/features/billing/extend-trial.ts';
	import { useCan } from '#lib/features/auth/access.ts';
	import { downloadCsvFrom } from '#lib/shared/utils/csvExport.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { isSelfHostedPlanLocked } from '#lib/features/organizations/types.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { closeModal, modalState } from '#lib/shared/stores/modal-registry.ts';
	import { onDestroy } from 'svelte';
	import { pushInfo } from '#lib/shared/stores/feedback.ts';
	import { registerUrlOwner, takeInitialParams } from '#lib/shared/stores/url-state.ts';
	import {
		useActiveSessionsQuery,
		useInitiateDiscoveryMutation
	} from '#lib/features/discovery/queries.ts';
	import { issues_noneOpen, issues_retryScansNoneFailing } from '#lib/paraglide/messages.js';
	import { useIssueSummaryQuery, useIssuesListQuery } from '../queries';
	import { linkedScans, scansToRetry } from '../retry-scans';
	import { issueFixOf, issueKeyId, type IssueEntry } from '../issue-list';
	import { issueRowView } from '../issue-row-view';
	import { issueLookups } from '../issue-lookups.svelte';
	import IssueSummary from './IssueSummary.svelte';
	import { issueColumns } from './IssuesTable.columns';

	type IssueOrderField = components['schemas']['IssueOrderField'];

	let {
		issueSites,
		isActive
	}: {
		/** The sites the org's Issues are on. */
		issueSites: string[];
		/** Whether the Issues tab is on screen, which holds the Issues page until it is. */
		isActive: boolean;
	} = $props();

	const page = listPageState(() => isActive);
	const issuesQuery = useIssuesListQuery(() => page.params());
	let issues = $derived(issuesQuery.data?.items ?? []);
	let pagination = $derived(issuesQuery.data?.pagination ?? null);
	// The payment dialog opens drawn, as it does from Settings, while a row offers it.
	usePreloadStripe(() =>
		issues.some((entry) => issueFixOf(entry.item).action.type === 'AddPaymentMethod')
	);

	const organizationQuery = useOrganizationQuery();
	const configQuery = useConfigQuery();
	// A license-plan org on Scanopy Cloud reads its Issues and nothing else, and its Issues name no
	// site, daemon or credential.
	let networkReadable = $derived(
		!isSelfHostedPlanLocked(
			organizationQuery.data,
			configQuery.data ? isCloud(configQuery.data) : false
		)
	);
	const sitesQuery = useSitesQuery({ enabled: () => networkReadable });
	let sites = $derived(sitesQuery.data ?? []);
	const lookups = issueLookups(
		() => issues,
		() => networkReadable
	);
	const can = useCan();
	const extendTrial = useExtendTrial();
	// The one self-serve extension, offered beside the card prompt to whoever can act on billing.
	let mayExtendTrial = $derived(
		can('Billing', 'Write') &&
			!extendTrial.isPending &&
			canExtendTrial(organizationQuery.data, getTrialDaysLeft(organizationQuery.data))
	);

	const daemonsQuery = useDaemonsQuery({ enabled: () => networkReadable });
	// The connection help an Issue's fix opens, from the row or the Issue email's link.
	let troubleshootDaemon = $derived(
		$modalState.name === 'daemon-troubleshoot'
			? (daemonsQuery.data ?? []).find((d) => d.id === $modalState.id)
			: undefined
	);

	// The scans a FailedScans Issue's fix path asks to run again: from the Issue email's link the
	// page loaded with, or from the row's button. Held until the open Issues and running sessions
	// are in, which say which of them to start. The link's param is never written back, so a reload
	// or a step back starts nothing.
	const summaryQuery = useIssueSummaryQuery();
	const sessionsQuery = useActiveSessionsQuery();
	const startScan = useInitiateDiscoveryMutation();
	let pendingRetry = $state<string[]>(linkedScans(takeInitialParams('issues')));
	onDestroy(
		registerUrlOwner({
			scope: 'issues',
			isActive: () => true,
			params: () => new URLSearchParams(),
			follow: (params) => {
				pendingRetry = linkedScans(params);
			}
		})
	);
	$effect(() => {
		if (pendingRetry.length === 0 || !summaryQuery.data || !sessionsQuery.data) return;
		const retry = scansToRetry(pendingRetry, summaryQuery.data, sessionsQuery.data);
		pendingRetry = [];
		if (retry.length === 0) pushInfo(issues_retryScansNoneFailing());
		retry.forEach((id) => startScan.mutate(id));
	});

	/** What a row says and does. */
	function viewOf(entry: IssueEntry) {
		return issueRowView(entry, {
			lookups,
			onExtendTrial: mayExtendTrial ? extendTrial.extend : undefined
		});
	}

	/**
	 * An Issue's fix, named on the row as its primary button, a second action that also clears it
	 * when there is one, and the docs section for a fix the button can't make beside them. Only the
	 * buttons run them.
	 */
	function issueActions(entry: IssueEntry): RowAction[] {
		const { fix, alternative, guide } = viewOf(entry);
		const tracked = (action: 'fix' | 'alternative' | 'guide') => ({
			issue_type: entry.item.type,
			fix_action: issueFixOf(entry.item).action.type,
			action
		});
		return [
			{
				label: fix.label,
				icon: ArrowRight,
				showLabel: true,
				primary: true,
				onClick: () => {
					trackEvent('issue_action_clicked', tracked('fix'));
					fix.run();
				}
			},
			...(alternative
				? [
						{
							label: alternative.label,
							icon: CalendarPlus,
							showLabel: true,
							onClick: () => {
								trackEvent('issue_action_clicked', tracked('alternative'));
								alternative.run();
							}
						}
					]
				: []),
			...(guide
				? [
						{
							label: guide.label,
							icon: guide.opensRun ? ScanSearch : BookOpen,
							showLabel: true,
							onClick: () => {
								trackEvent('issue_action_clicked', tracked('guide'));
								guide.run();
							}
						}
					]
				: [])
		];
	}

	// Most urgent first, and inside each priority, the categories in their order.
	const tableDefaults: TableDefaults<IssueOrderField> = {
		group: 'priority',
		sort: { field: 'category', direction: 'asc' }
	};

	let fields = $derived(
		issueColumns({ sites: () => sites, issueSites: () => issueSites, issueCell })
	);

	/** The Issues the table's filters and order select, every page. */
	async function handleCsvExport() {
		await downloadCsvFrom('issues', page.listQuery);
	}
</script>

{#snippet issueCell(entry: IssueEntry)}
	<IssueSummary view={viewOf(entry)} />
{/snippet}

{#if issuesQuery.isPending && !issuesQuery.data}
	<Loading />
{:else if summaryQuery.data?.count === 0}
	<PageTitle title={TAB_LABELS['issues']} />
	<EmptyState IconComponent={CircleCheck} title={issues_noneOpen()} />
{:else}
	<DataControls
		title={TAB_LABELS['issues']}
		items={issues}
		{fields}
		storageKey="scanopy-issues-table-state"
		defaults={tableDefaults}
		getItemId={(entry) => issueKeyId(entry.key)}
		serverPagination={pagination}
		onPageChange={page.onPageChange}
		onQueryChange={page.onQueryChange}
		serverQuery={{ stale: false, tags: false, search: false }}
		getActions={issueActions}
		onCsvExport={handleCsvExport}
	/>
{/if}

<DaemonTroubleshootingModal
	daemon={troubleshootDaemon}
	isOpen={$modalState.name === 'daemon-troubleshoot'}
	onClose={closeModal}
/>

<ReportBugModal
	context={{
		type: 'Daemon',
		daemonId: $modalState.prefill?.daemon,
		runId: $modalState.prefill?.run
	}}
	isOpen={$modalState.name === 'report-bug'}
	onClose={closeModal}
/>

<ServerTroubleshootingModal
	isOpen={$modalState.name === 'server-troubleshoot'}
	onClose={closeModal}
/>

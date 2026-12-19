<script lang="ts">
	import { applicationGroupId, isApplicationTag } from '#lib/features/tags/groups.ts';
	import TopologyCanvasPlaceholder from './TopologyCanvasPlaceholder.svelte';
	import PreDaemonEmptyState from '#lib/shared/components/layout/PreDaemonEmptyState.svelte';
	import LoadFailedState from '#lib/shared/components/layout/LoadFailedState.svelte';
	import { loadFailure } from '#lib/shared/utils/load-failure.ts';
	import TopologyViewer from './visualization/TopologyViewer.svelte';
	import TopologyOptionsPanel from './panel/TopologyOptionsPanel.svelte';
	import { Camera, Radar, Share2, Trash2 } from '@lucide/svelte';
	import LiveDot from './LiveDot.svelte';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { createColorHelper } from '#lib/shared/utils/styling.ts';
	import ExportButton from './ExportButton.svelte';
	import ExportModal from './ExportModal.svelte';
	import SharesModal from '#lib/features/shares/components/SharesModal.svelte';
	import { modalState, openModal, closeModal } from '#lib/shared/stores/modal-registry.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { SvelteFlowProvider } from '@xyflow/svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { onMount, setContext } from 'svelte';
	import { takeInitialParams } from '#lib/shared/stores/url-state.ts';
	import { preloadElk } from '#lib/features/topology/layout/elk-layout.ts';
	import { get, writable } from 'svelte/store';
	import { collapseScope, isScaleCollapsed } from '../collapse';
	import { beginLoad, cancelDownload, LOAD_STAGES, loadProgress } from '../pipeline/load-progress';
	import {
		useTopologiesQuery,
		useTopologyDataQuery,
		markTopologyViewed,
		loadTopologyData,
		setTopologyHeld,
		selectedTopologyId,
		selectedSiteId,
		selectedSnapshotId,
		selectedNodes,
		consumePreferredSite,
		loadSelectedSiteFromStorage,
		activeView,
		activeTagFilter,
		topologyReadOnly,
		topologyOptions,
		updateTopologyOptions,
		hydrateStoresFromTopology,
		updateHiddenEdgeTypes,
		topologyParamsFrom,
		showLinkedTopologyGuides,
		pushTopologyParams,
		showViewSwitcherHint,
		showDependencyTutorial,
		hiddenEntityTypesIn,
		OPTIONS_PANEL_WIDTH_PX,
		type TopologyView
	} from '../queries';
	import {
		useSnapshotsQuery,
		useTakeSnapshotMutation,
		useDeleteSnapshotMutation,
		type Snapshot
	} from '#lib/features/snapshots/queries.ts';
	import { SnapshotDisplay } from '#lib/shared/components/forms/selection/display/SnapshotDisplay.svelte';
	import { SiteDisplay } from '#lib/shared/components/forms/selection/display/SiteDisplay.svelte';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import { makeGraphRule } from '../types/grouping';
	import type { ContainerGraphRule } from '../types/grouping';
	import {
		newNodeIds,
		updateTagFilter,
		tagHiddenNodeIds,
		activeViewFilters
	} from '../interactions';
	import { clearSelection } from '../selection';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import {
		SimpleOptionDisplay,
		type SimpleOption
	} from '#lib/shared/components/forms/selection/display/SimpleOptionDisplay.ts';
	import { telemetryId, trackEvent } from '#lib/shared/utils/analytics.ts';
	import { useTagGroupsQuery, useTagsQuery } from '#lib/features/tags/queries.ts';
	import { useActiveSessionsQuery } from '#lib/features/discovery/queries.ts';
	import { entityBundleFrom, toRenderableTopology } from '#lib/features/topology/enriched.ts';
	import { withFillerText } from '#lib/features/topology/filler.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { formatDate, formatTimestamp } from '#lib/shared/utils/formatting.ts';
	import ApplicationSetupWizard from './application-wizard/ApplicationSetupWizard.svelte';
	import L2EmptyStateOverlay from './L2EmptyStateOverlay.svelte';
	import TopologyPlanRequiredOverlay from './TopologyPlanRequiredOverlay.svelte';
	import { upgradeTagProps } from '#lib/features/billing/upgrade-tag.ts';
	import { hasTopologyAccess } from '#lib/features/organizations/types.ts';
	import ViewFiltersEmptyState from './ViewFiltersEmptyState.svelte';
	import ViewSwitcherHint from './ViewSwitcherHint.svelte';
	import DependencyTutorial from './DependencyTutorial.svelte';
	import { TUTORIAL_TOPOLOGY } from './dependency-tutorial-data';
	import { useUsersQuery } from '#lib/features/users/queries.ts';
	import { useCan } from '#lib/features/auth/access.ts';
	import {
		useOrganizationQuery,
		useRecordSetupItemMutation
	} from '#lib/features/organizations/queries.ts';
	import { waitForOrgUpdate } from '#lib/shared/billing/wait-for-org-update.ts';
	import { billingPlans, edgeTypes, entities, views } from '#lib/shared/stores/metadata.ts';
	import { getInspectorConfig } from './panel/inspectors/view-config';
	import type { TabProps } from '#lib/shared/types.ts';
	import {
		common_delete,
		common_firstDiscoveryEmailHint,
		common_share,
		daemons_installPromptTopology,
		topology_asOf,
		common_current,
		topology_noSiteAccess,
		topology_noSites,
		topology_siteTopologyMissing,
		topology_snapshotDeleteConfirm,
		topology_takeSnapshot
	} from '#lib/paraglide/messages.js';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';

	let { isActive = false }: TabProps = $props();

	const can = useCan();
	let canViewUsers = $derived(can('Member', 'Read'));

	// Snapshot selection drives as-of-T entity reads. When a snapshot is
	// selected, entity queries read SCD2 state as of its `taken_at` instead of
	// live, so the inspector shows the host/service/etc. as they were captured.
	const snapshotsQuery = useSnapshotsQuery(() => $selectedSiteId ?? undefined);
	let snapshotsData = $derived(snapshotsQuery.data ?? []);
	let selectedSnapshot = $derived(
		$selectedSnapshotId ? snapshotsData.find((s) => s.id === $selectedSnapshotId) : null
	);
	// Queries - TanStack Query handles deduplication
	const tagsQuery = useTagsQuery();
	const tagGroupsQuery = useTagGroupsQuery();
	useUsersQuery({ enabled: () => canViewUsers });
	const topologiesQuery = useTopologiesQuery();
	const sitesQuery = useSitesQuery();
	const organizationQuery = useOrganizationQuery();
	const activeSessionsQuery = useActiveSessionsQuery();
	const configQuery = useConfigQuery();

	// Derived data
	let topologiesData = $derived(topologiesQuery.data ?? []);
	let sitesData = $derived(sitesQuery.data ?? []);
	let organizationLoad = $derived(loadFailure(organizationQuery));

	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);

	// Snapshot retention (0 = snapshots disabled on this plan).
	// Reads the per-plan fixture value via the billingPlans metadata store
	// with the deployment-wide env override (`/api/config`) taking precedence —
	// mirrors `BillingPlan::snapshot_retention_days` on the backend.
	let snapshotRetentionDays = $derived.by(() => {
		const override = configQuery.data?.snapshot_retention_days_override;
		if (override != null) return override;
		const planType = organizationQuery.data?.plan?.type;
		if (!planType) return 0;
		return billingPlans.getMetadata(planType)?.features?.snapshot_retention_days ?? 0;
	});
	let snapshotsEnabled = $derived(snapshotRetentionDays > 0);

	// Application wizard gate
	let appTags = $derived.by(() => {
		const application = applicationGroupId(tagGroupsQuery.data ?? []);
		return (tagsQuery.data ?? []).filter((t) => isApplicationTag(t, application));
	});
	let wizardOpen = $state(false);

	let currentInspectorConfig = $derived(getInspectorConfig($activeView));

	// View-only when the user can't edit this topology or a snapshot is selected.
	// Single reactive source consumed by the inspectors / grouping editor / edit mode.
	$effect(() => {
		topologyReadOnly.set(isReadOnly || $selectedSnapshotId !== null);
	});

	// Auto-open wizard when entering a view with app picker and no app tags.
	// Never on a read-only view — the wizard creates tags.
	let tagsLoaded = $derived(!tagsQuery.isLoading && !tagsQuery.isPending);
	$effect(() => {
		if (
			isActive &&
			tagsLoaded &&
			!$topologyReadOnly &&
			currentInspectorConfig.show_application_picker &&
			appTags.length === 0 &&
			!wizardOpen
		) {
			wizardOpen = true;
		}
	});

	let showAppWizard = $derived(
		isActive && currentInspectorConfig.show_application_picker && wizardOpen
	);

	// Sentinel constant for the "Current" (live) option in the snapshot dropdown.
	// Snapshot ids are UUIDv4, never match this string.
	const CURRENT_VIEW_SENTINEL = '__live__';

	// Mutations
	const takeSnapshotMutation = useTakeSnapshotMutation();
	const deleteSnapshotMutation = useDeleteSnapshotMutation();

	// There is exactly one topology row per site (it holds only grouping
	// `options`). Both live and snapshot views use it — the snapshot-ness lives
	// in the entity/graph bundle, which is built on request from the snapshot's
	// closed copies when one is selected.
	let currentTopologyRow = $derived.by(() => {
		const siteId = $selectedSiteId;
		if (!siteId) return null;
		return topologiesData.find((t) => t.site_id === siteId) ?? null;
	});

	// Open each site on the view the server picked from the org's intents (`starting_view`), once
	// per site in a session. A `?view=` link, or a view the user switched to, wins: once the
	// view differs from the last one set here, the user chose it. Reactive: the data query waits
	// for the site to be in it, so it never fetches the view the tab held before.
	const startingViewSites = new SvelteSet<string>();
	let lastStartingView: string | null = null;
	let userPickedView = false;
	$effect(() => {
		const row = currentTopologyRow;
		if (!row?.starting_view || startingViewSites.has(row.site_id)) return;
		startingViewSites.add(row.site_id);
		const current = get(activeView);
		if (urlParams.view || (lastStartingView !== null && current !== lastStartingView)) {
			userPickedView = true;
		}
		if (userPickedView) return;
		lastStartingView = row.starting_view;
		activeView.set(row.starting_view);
	});
	let startingViewSettled = $derived(
		!currentTopologyRow?.starting_view || startingViewSites.has(currentTopologyRow.site_id)
	);

	// Single bundle query for the topology view's entity set. `snapshot_id =
	// undefined` returns live entities; `snapshot_id = <id>` returns the
	// captured set as-of that snapshot's `taken_at`. Same code path for both
	// — see backend `GET /api/v1/topologies/data`.
	// Gated on `isActive`: this is the heaviest query in the app and it is the only
	// subscriber to its key, so holding it while the tab is off-screen keeps the
	// bundle — and the discovery SSE stream's throttled refetch of it — off pages
	// that are not showing a graph.
	// Also held until the topology rows arrive and the site's starting view is applied: the query
	// is keyed by view, so fetching first would pull the view the tab held before, then the
	// starting view's, both site-sized. Declared after what the gate reads: svelte-query reads its
	// options as the query is created.
	const topologyDataQuery = useTopologyDataQuery(
		() => $selectedSiteId ?? undefined,
		() => $selectedSnapshotId ?? undefined,
		() => $activeView,
		() => isActive && !topologiesQuery.isPending && startingViewSettled
	);
	let topologyLoad = $derived(loadFailure(sitesQuery, topologiesQuery, topologyDataQuery));

	// What the user can do on the site this topology belongs to.
	let isReadOnly = $derived(!can('Topology', 'Write', currentTopologyRow?.site_id));

	// Site name for export headers and filenames, live or snapshot.
	let currentSiteName = $derived(
		currentTopologyRow
			? (sitesData.find((n) => n.id === currentTopologyRow.site_id)?.name ?? '')
			: ''
	);

	// Display name for the currently selected topology — site name for
	// live, formatted snapshot timestamp otherwise.
	let currentTopologyName = $derived.by(() => {
		if (!currentTopologyRow) return '';
		if (selectedSnapshot) {
			return formatDate(selectedSnapshot.taken_at);
		}
		return currentSiteName;
	});

	// Enriched topology: graph row + entity bundle for the selected view.
	// What the load-progress bar keys its recorded stage times by, known as soon as the site is.
	// The same form the viewer uses once it has the topology.
	let loadScope = $derived(collapseScope(currentTopologyRow?.id ?? '', $activeView));

	// Live view → live entities; snapshot view → entities as-of the snapshot's
	// `taken_at` (single backend endpoint serves both).
	let topologyAccess = $derived(hasTopologyAccess(organizationQuery.data));
	let currentTopology = $derived.by(() => {
		if (!currentTopologyRow) return null;
		const bundle = topologyDataQuery.data;
		if (!bundle) return null;
		return toRenderableTopology(
			currentTopologyRow,
			// Without the topology view, the map behind the plan prompt shows filler text.
			entityBundleFrom(topologyAccess ? bundle : withFillerText(bundle)),
			currentTopologyName,
			$activeView
		);
	});

	// The options pane is drawn beside the canvas, so the top bar lines up with its columns.
	let canvasControlsSlot = $state<HTMLElement | null>(null);

	// Expose the enriched topology to descendant inspectors via context. They
	// resolve it through `useTopology()` and read entity arrays off it.
	// svelte-ignore state_referenced_locally
	const topologyContext = writable<RenderableTopology | null>(currentTopology);
	setContext('topology', topologyContext);
	$effect(() => {
		topologyContext.set(currentTopology);
	});

	// Nothing left to draw in the active view, counting what the browser hides as well as what the
	// server never sent. Reading `nodes.length` alone missed every client-side filter, so a view
	// emptied by a tag or category filter showed an empty canvas and no explanation at all.
	let viewIsEmpty = $derived(
		isActive &&
			currentTopology != null &&
			currentTopology.nodes.filter((n) => !$tagHiddenNodeIds.has(n.id)).length === 0
	);

	// Which controls emptied it, if any. A view with filters in force gets told which ones and a
	// way to clear them; a view with nothing to show gets its own setup prompt. Never both.
	let emptyingFilters = $derived(
		viewIsEmpty
			? activeViewFilters(
					$activeView,
					currentTopology ?? undefined,
					(
						($topologyOptions.request.hide_metadata_values ?? {}) as Record<
							string,
							Record<string, Record<string, string[]>>
						>
					)[$activeView],
					hiddenEntityTypesIn($topologyOptions, $activeView),
					$activeTagFilter,
					sitesData.find((n) => n.id === currentTopology?.site_id)
				)
			: []
	);

	let showFiltersEmptyState = $derived(viewIsEmpty && emptyingFilters.length > 0);
	// Not while the bundle on screen still carries server-dropped entities. Clearing a server-side
	// filter empties the hide-set at once, but the entities it restores arrive a round trip later —
	// a 500ms debounced PUT, then the rebuild and refetch — so for that window the view is empty
	// with no filter left to name. The bundle in hand is the stale one and says so: its
	// `filtered_out` still counts what the old filter removed. Showing the setup prompt there would
	// claim discovery found nothing, which is the exact misdirection this state exists to prevent.
	//
	// A data signal rather than `isFetching`: nothing is fetching during the debounce, so a timing
	// gate let the prompt flash for most of a second on every clear. Measured live, not assumed.
	//
	// The prompt is for a view whose data the site lacks (`available_views` leaves it out). A view
	// with the application picker has its own setup prompt, the application wizard, so L2 Physical
	// is the one view this overlay covers.
	let viewLacksData = $derived(
		!(topologyDataQuery.data?.available_views ?? []).includes($activeView) &&
			!currentInspectorConfig.show_application_picker
	);
	let showL2EmptyState = $derived(
		viewIsEmpty &&
			emptyingFilters.length === 0 &&
			viewLacksData &&
			Object.keys(currentTopology?.filtered_out ?? {}).length === 0
	);

	// Update tag filter stores when topology or options change
	$effect(() => {
		const hideMetadata = ($topologyOptions.request.hide_metadata_values ?? {}) as Record<
			string,
			Record<string, Record<string, string[]>>
		>;
		updateTagFilter(
			currentTopology ?? undefined,
			$activeTagFilter,
			$activeView,
			hideMetadata[$activeView],
			hiddenEntityTypesIn($topologyOptions, $activeView),
			sitesData.find((n) => n.id === currentTopology?.site_id)
		);
	});

	// Find active discovery session for current topology's site
	let activeSession = $derived(
		currentTopology
			? (activeSessionsQuery.data ?? []).find((s) => s.site_id === currentTopology.site_id)
			: null
	);
	let discoveryColor = $derived(entities.getColorHelper('Discovery'));

	// Keep the drawn layout of a large live site while a scan runs on it, instead of re-laying it
	// out on every change the scan reports. The viewer offers a refresh, and the site is fetched
	// once more when the scan ends. Scale-collapse is the size gate: below it a layout run is cheap
	// enough to follow the scan live.
	let holdLayout = $derived(
		$selectedSnapshotId == null &&
			activeSession != null &&
			currentTopology != null &&
			isScaleCollapsed(currentTopology.nodes)
	);
	$effect(() => {
		const siteId = $selectedSiteId;
		if (!siteId) return;
		setTopologyHeld(siteId, holdLayout);
		return () => setTopologyHeld(siteId, false);
	});

	// View selector — built from fixture data
	import viewsJson from '#lib/data/views.json';

	const allViewOptions: SimpleOption[] = viewsJson.map((p) => ({
		value: p.id,
		label: p.name,
		description: p.description,
		icon: views.getIconComponent(p.id),
		iconColor: views.getColorHelper(p.id).icon
	}));

	// A snapshot can only show views whose data it captured (you can't set up
	// SNMP or create app tags on a historical snapshot), so restrict the picker
	// to `available_views`. Live shows every view, with its setup prompts.
	let viewOptions = $derived.by<SimpleOption[]>(() => {
		if ($selectedSnapshotId == null) return allViewOptions;
		const available = topologyDataQuery.data?.available_views;
		if (!available) return allViewOptions;
		return allViewOptions.filter((o) => available.includes(o.value as TopologyView));
	});

	// If the active view isn't available in the selected snapshot, fall back to
	// an available one (prefer L3Logical) so the picker and canvas stay in sync.
	$effect(() => {
		if ($selectedSnapshotId == null) return;
		const available = topologyDataQuery.data?.available_views;
		if (available && available.length > 0 && !available.includes($activeView)) {
			activeView.set(available.includes('L3Logical') ? 'L3Logical' : available[0]);
		}
	});

	let setup = $derived(organizationQuery.data?.setup ?? []);
	let daemonConnected = $derived(organizationQuery.data?.daemon_connected ?? false);
	let hasCompletedFirstDiscovery = $derived(setup.includes('RunFirstScan'));

	// Record OpenTopology the first time the user is focused on the topology tab with hosts to
	// look at (and the first scan already done). markTopologyViewed is a one-shot GET carrying
	// mark_viewed=true — only sent here, never by the background data query — so it is only
	// recorded from an actual on-tab view, never from other tabs. Then poll the org until it
	// lands so the checklist updates. The `tracked` flag only flips once we actually call, so if
	// discovery completes later while the user is on the tab, the effect re-fires.
	let firstTopologyMilestoneTracked = $state(false);
	$effect(() => {
		const hasHosts = (topologyDataQuery.data?.hosts.length ?? 0) > 0;
		if (
			isActive &&
			$selectedSiteId &&
			hasHosts &&
			setup.includes('RunFirstScan') &&
			topologyAccess &&
			!firstTopologyMilestoneTracked &&
			!setup.includes('OpenTopology')
		) {
			firstTopologyMilestoneTracked = true;
			const siteId = $selectedSiteId;
			void (async () => {
				await markTopologyViewed(siteId, get(activeView));
				void waitForOrgUpdate((o) => o.setup.includes('OpenTopology'));
			})();
		}
	});

	// Record ExploreViews once the user views another view: each view shown on the tab is sent
	// once with mark_viewed=true, and the server records ExploreViews for any but the one the tab
	// opened on. The starting view is never sent: it records nothing, and the request rebuilds the
	// whole bundle, which on every page load doubled the largest download in the app.
	// eslint-disable-next-line svelte/prefer-svelte-reactivity
	let viewsMarked = new Set<string>();
	$effect(() => {
		const view = $activeView;
		const startingView = currentTopologyRow?.starting_view;
		const hasHosts = (topologyDataQuery.data?.hosts.length ?? 0) > 0;
		if (
			isActive &&
			$selectedSiteId &&
			hasHosts &&
			topologyAccess &&
			setup.includes('OpenTopology') &&
			!setup.includes('ExploreViews') &&
			startingView != null &&
			view !== startingView &&
			!viewsMarked.has(view)
		) {
			viewsMarked.add(view);
			const siteId = $selectedSiteId;
			void (async () => {
				await markTopologyViewed(siteId, view);
				void organizationQuery.refetch();
			})();
		}
	});

	// URL params: read once on init for topology/view deep-linking
	const urlParams = topologyParamsFrom(takeInitialParams('topology'));
	// Applied here, before the data query's first fetch. The query is keyed by view, so applying
	// it once the first response had arrived fetched the default view's whole bundle first and
	// then the linked view's: two site-sized requests in a row for every link to another view.
	if (urlParams.view) activeView.set(urlParams.view);
	showLinkedTopologyGuides(urlParams);

	// Initialize/validate the selected site against the accessible list.
	// Runs whenever sitesData changes so a stale persisted id (deleted site,
	// changed org, revoked perms) is replaced instead of fetched — which would 404
	// and fire a toast on every reload.
	$effect(() => {
		// No sites: leave selection null so useTopologyDataQuery stays disabled.
		if (sitesData.length === 0) return;
		// Current selection is still accessible — nothing to do.
		if ($selectedSiteId && sitesData.some((n) => n.id === $selectedSiteId)) return;

		// Persisted selection, if still accessible.
		const persisted = loadSelectedSiteFromStorage();
		if (persisted && sitesData.some((n) => n.id === persisted)) {
			selectedSiteId.set(persisted);
			return;
		}
		// Preferred (e.g. just-onboarded site), if accessible.
		const preferredSiteId = consumePreferredSite();
		if (preferredSiteId && sitesData.some((n) => n.id === preferredSiteId)) {
			selectedSiteId.set(preferredSiteId);
			return;
		}
		// Fall back to the first available site; the store subscription persists
		// it, overwriting any stale value in localStorage.
		selectedSiteId.set(sitesData[0].id);
	});

	// Reset snapshot selection when site changes (live view by default)
	$effect(() => {
		// Touch the store so the effect re-runs on site change.
		void $selectedSiteId;
		selectedSnapshotId.set(null);
	});

	// Sync selected topology id from currentTopology so dependent code paths
	// (URL sync, viewer query) stay consistent.
	$effect(() => {
		if (currentTopology && currentTopology.id !== $selectedTopologyId) {
			selectedTopologyId.set(currentTopology.id);
		}
	});

	// Hydrate stores from topology options when a topology is selected.
	let lastHydratedId: string | null = null;
	let isFirstHydration = true;
	$effect(() => {
		if (currentTopology && currentTopology.id !== lastHydratedId) {
			lastHydratedId = currentTopology.id;
			hydrateStoresFromTopology(currentTopology, isFirstHydration);
			isFirstHydration = false;
		}
	});

	// New node highlight: snapshot pre-rebuild node IDs, detect new ones after rebuild
	let preRebuildNodeIds: Set<string> | null = $state(null);

	// Detect new nodes after live updates arrive
	$effect(() => {
		if (!preRebuildNodeIds || !currentTopology) return;
		const currentIds = currentTopology.nodes.map((n) => n.id);
		const addedIds = currentIds.filter((id) => !preRebuildNodeIds!.has(id));
		preRebuildNodeIds = null;
		if (addedIds.length > 0) {
			newNodeIds.set(new Set(addedIds));
			topologyViewer?.triggerFitView();
			setTimeout(() => {
				newNodeIds.set(new Set());
			}, 2000);
		}
	});

	// Share and Export open through the modal registry, so the Share button, the Home "Create Share"
	// nudge and a deep link all reach the same modal.
	let isShareModalOpen = $derived($modalState.name === 'topology-share');
	let isExportModalOpen = $derived($modalState.name === 'topology-export');

	let topologyViewer: TopologyViewer | null = $state(null);

	// Track topology_viewed once per topology when tab is active and data is loaded
	let topologyViewTracked = new SvelteSet<string>();
	$effect(() => {
		if (!isActive || !currentTopology) return;
		if (topologyViewTracked.has(currentTopology.id)) return;
		topologyViewTracked.add(currentTopology.id);
		trackEvent('topology_viewed', {
			site_id: telemetryId(currentTopology.site_id),
			node_count: currentTopology.nodes.length,
			view_type: 'app'
		});
	});

	function clearMultiSelect() {
		selectedNodes.set([]);
	}

	// Handle site selection
	function handleSiteChange(value: string) {
		selectedSiteId.set(value);
		// Reset to live view synchronously here (not just via the site-change
		// $effect) so the snapshot is cleared before the data query recomputes —
		// otherwise it briefly fires with the new site + old snapshot id and
		// the backend 403s ("Snapshot belongs to a different site").
		selectedSnapshotId.set(null);
		clearSelection();
	}

	// Build snapshot dropdown options. Includes a synthetic "Current" entry
	// at the top with id CURRENT_VIEW_SENTINEL.
	let snapshotOptions = $derived<Snapshot[]>([
		{
			id: CURRENT_VIEW_SENTINEL,
			site_id: $selectedSiteId ?? '',
			taken_at: new Date(0).toISOString(),
			created_by_user_id: null,
			created_at: new Date(0).toISOString(),
			updated_at: new Date(0).toISOString()
		} as Snapshot,
		...snapshotsData
	]);

	// "Current" subtitle: "As of" the most recent `last_seen_at` across the live
	// host set (discovery refreshes it on every observation). Empty when nothing
	// has been scanned yet.
	let asOfDescription = $derived.by(() => {
		const times = (topologyDataQuery.data?.hosts ?? [])
			.map((h) => h.last_seen_at)
			.filter((t): t is string => !!t);
		if (times.length === 0) return '';
		const latest = times.reduce((a, b) => (a > b ? a : b));
		return topology_asOf({ date: formatTimestamp(latest) });
	});

	const liveDotColor = createColorHelper('Green').icon;
	// Wrapped the way `createLogoIconComponent` wraps LogoIcon: icon slots are typed
	// for Lucide components, which a Svelte 5 component doesn't satisfy directly.
	// eslint-disable-next-line @typescript-eslint/no-explicit-any
	const LiveDotIcon: IconComponent = ($$payload: any, $$props: any) => LiveDot($$payload, $$props);

	// Override the SnapshotDisplay to render the "Current" sentinel with a
	// localized label, a green dot and an "As of" subtitle rather than a date
	// string. The subtitle is read here, not inside `getDescription`, so the
	// derived rebuilds when it changes: the trigger's ListSelectItem recomputes
	// only when its displayComponent changes, and otherwise kept the empty
	// subtitle from before the hosts loaded while the open list showed it.
	let snapshotDisplayWithLive = $derived.by(() => {
		const liveDescription = asOfDescription;
		return {
			...SnapshotDisplay,
			getLabel: (s: Snapshot, ctx: object) =>
				s.id === CURRENT_VIEW_SENTINEL ? common_current() : SnapshotDisplay.getLabel(s, ctx),
			getDescription: (s: Snapshot, ctx: object) =>
				s.id === CURRENT_VIEW_SENTINEL
					? liveDescription
					: (SnapshotDisplay.getDescription?.(s, ctx) ?? ''),
			getIcon: (s: Snapshot, ctx: object) =>
				s.id === CURRENT_VIEW_SENTINEL ? LiveDotIcon : (SnapshotDisplay.getIcon?.(s, ctx) ?? null),
			getIconColor: (s: Snapshot, ctx: object) =>
				s.id === CURRENT_VIEW_SENTINEL
					? liveDotColor
					: (SnapshotDisplay.getIconColor?.(s, ctx) ?? '')
		};
	});

	function handleSnapshotChange(value: string) {
		const next = value === CURRENT_VIEW_SENTINEL ? null : value;
		selectedSnapshotId.set(next);
		clearSelection();
	}

	// Handle view selection (user-initiated). Each view's bundle is fetched on its own, so load the
	// next one before switching: the current graph stays on screen in the meantime instead of the
	// viewer unmounting behind a loading screen. A failed load leaves the current view in place
	// (the API client has already shown the error).
	//
	// The current graph staying put says nothing about the pick having registered, so the
	// viewer's progress bar starts with the download and runs on through the new view's layout
	// and draw. A view already in the cache resolves before the delay and shows no bar.
	const VIEW_SWITCH_BAR_DELAY_MS = 150;
	let viewSwitchRequest = 0;
	async function handleViewChange(value: string) {
		const view = value as TopologyView;
		const siteId = $selectedSiteId;
		const request = ++viewSwitchRequest;
		const scope = collapseScope(currentTopologyRow?.id ?? '', view);
		const barTimer = setTimeout(() => {
			// A run still drawing the current view owns the bar until it ends.
			const current = get(loadProgress);
			if (!current || current.stage === 'data') beginLoad(scope, LOAD_STAGES);
		}, VIEW_SWITCH_BAR_DELAY_MS);
		try {
			if (siteId) await loadTopologyData(siteId, $selectedSnapshotId ?? undefined, view);
		} catch {
			// A later pick still loading keeps the bar.
			if (request === viewSwitchRequest) cancelDownload();
			return;
		} finally {
			clearTimeout(barTimer);
		}
		// A later pick superseded this one while it loaded.
		if (request !== viewSwitchRequest) return;
		pushTopologyParams();
		activeView.set(view);
		clearSelection();
		showViewSwitcherHint.set(false);
	}

	// Tutorial / hint state
	let viewSwitcherEl: HTMLDivElement | undefined = $state();
	let tutorialTypeToggled = $state(false);

	function dismissDependencyTutorial() {
		showDependencyTutorial.set(false);
		selectedNodes.set([]);
		tutorialTypeToggled = false;
	}

	// Finishing the tutorial, unlike skipping it, records it, so the Setup list's next "Map a
	// dependency" opens the map without it.
	const recordSetupItem = useRecordSetupItemMutation();
	function finishDependencyTutorial() {
		recordSetupItem.mutate({ item: 'DependencyTutorial', dismissed: false });
		dismissDependencyTutorial();
	}

	$effect(() => {
		const active = isActive;
		return () => {
			if (active && get(showDependencyTutorial)) {
				dismissDependencyTutorial();
			}
		};
	});

	async function handleTakeSnapshot() {
		const siteId = $selectedSiteId;
		if (!siteId) return;

		if (!snapshotsEnabled) {
			triggerUpgrade({
				surface: 'topology_tab',
				gate_type: 'plan_required',
				feature: 'snapshots',
				source: 'topology_tab'
			});
			return;
		}

		await takeSnapshotMutation.mutateAsync({ site_id: siteId });
	}

	async function handleDeleteSnapshot() {
		const siteId = $selectedSiteId;
		const snapshotId = $selectedSnapshotId;
		if (!siteId || !snapshotId) return;
		if (!confirm(topology_snapshotDeleteConfirm())) return;
		// Return to live view BEFORE deleting: the mutation's onSuccess invalidates
		// the topology queries, which would otherwise refetch the just-deleted
		// snapshot's data and 404 with a misleading "snapshot not found" toast.
		selectedSnapshotId.set(null);
		await deleteSnapshotMutation.mutateAsync({
			snapshot_id: snapshotId,
			site_id: siteId
		});
	}

	function handleWizardComplete() {
		wizardOpen = false;
		const tagIds = appTags.map((t) => t.id);
		updateTopologyOptions((current) => {
			const allRules = current.request.container_rules ?? {};
			const appRules: ContainerGraphRule[] = allRules['Application'] ?? [];
			return {
				...current,
				request: {
					...current.request,
					container_rules: {
						...allRules,
						Application: [
							...appRules.filter(
								(r) =>
									typeof r.rule === 'string' ||
									!('ByApplication' in (r.rule as Record<string, unknown>))
							),
							makeGraphRule({ ByApplication: { tag_ids: tagIds } }) as ContainerGraphRule
						]
					}
				}
			};
		});
	}

	onMount(() => {
		// Start loading ELK as soon as the tab opens, not when the pipeline runs.
		// The module costs ~1s to parse and is the largest single stage of a cold
		// load; kicking it off here lets it overlap the topology data fetch, which
		// is otherwise idle main-thread time. Starting it at pipeline start (as
		// BaseTopologyViewer also does, harmlessly) is too late to overlap
		// anything — the measure pass begins immediately after.
		preloadElk();
	});
</script>

<SvelteFlowProvider>
	{#if organizationLoad.failed}
		<!-- Onboarding comes from the organization, and reading a failed load as an empty one
		     would ask the user to install a daemon. -->
		<div class="p-4"><LoadFailedState onRetry={organizationLoad.retry} /></div>
	{:else if !daemonConnected}
		<div class="p-4"><PreDaemonEmptyState title={daemons_installPromptTopology()} /></div>
	{:else}
		<!-- Fills the content area edge to edge (the tab is full-bleed): the top bar and the options pane
		     are part of the app frame, like the sidebar and banners, and the canvas is the content. -->
		<div
			class="relative flex flex-col"
			style="height: calc(100dvh - var(--app-banner-height, 0px))"
		>
			<!-- A shadow down the frame's left edge, the top bar and the pane alike, cast from the app
			     sidebar: it sets the topology's own frame a step below that sidebar. -->
			<div
				class="pointer-events-none absolute inset-y-0 left-0 z-30 w-2 bg-linear-to-r from-slate-900/8 to-transparent dark:from-black/40"
				aria-hidden="true"
			></div>
			<!-- Top bar, on the sidebar's rhythm: its 38px controls sit centered, level with the sidebar's
			     logo row (16px down), and it ends where the sidebar's search begins (16px below the logo
			     row), so the pane's tabs below line up with the search box. It is cut in two on the pane's
			     columns, both halves starting at the pane's 12px content inset. Over the pane, as wide as
			     it with its rule continuing the pane's right border: the view, which the pane's filters,
			     layout and display apply to. Over the canvas: what is drawn (site and snapshot), the
			     canvas controls, then the topology's actions at the right end. The bar is one row: one rule
			     under it, none between its halves, so the view picker reads as part of the bar rather than the
			     pane's heading. -->
			<div class="flex h-[70px] shrink-0 border-b border-(--color-border) bg-(--color-bg-sidebar)">
				{#if sitesData.length > 0}
					<div
						class="flex shrink-0 items-start px-3 pt-4"
						style="width: {OPTIONS_PANEL_WIDTH_PX}px"
					>
						<div bind:this={viewSwitcherEl} class="min-w-0 flex-1">
							<RichSelect
								label=""
								toolbar
								selectedValue={$activeView}
								displayComponent={SimpleOptionDisplay}
								onSelect={handleViewChange}
								options={viewOptions}
								minWidth="14rem"
							/>
						</div>
					</div>
				{/if}

				<!-- Over the canvas. Next to the view picker, it adds no inset of its own, so the gap between
				     the view and site pickers is the bar's 12px, like every other gap. -->
				<div
					class="flex min-w-0 flex-1 items-start gap-3 pt-4 {sitesData.length > 0
						? 'pr-3'
						: 'px-3'}"
				>
					{#if currentTopology && !isReadOnly}
						{#if activeSession}
							{@const estimate = activeSession.estimated_remaining_secs}
							<div
								class="flex h-[38px] cursor-default flex-col items-center justify-center {discoveryColor.icon}"
								data-tooltip={!hasCompletedFirstDiscovery && hasEmail
									? common_firstDiscoveryEmailHint()
									: ''}
								use:tooltip
							>
								<div class="flex items-center">
									<Radar class="mr-2 h-4 w-4 animate-pulse [animation-duration:5s]" />
									{#if activeSession.progress > 0}
										<span class="text-xs">{activeSession.progress}%</span>
									{/if}
								</div>
								{#if estimate != null}
									<span class="text-[10px]">~{Math.round(estimate / 60)} min left</span>
								{:else}
									<span class="text-[10px]">Estimating...</span>
								{/if}
							</div>
							<div class="card-divider-v h-[38px]"></div>
						{/if}
					{/if}

					{#if sitesData.length > 0}
						<RichSelect
							label=""
							toolbar
							selectedValue={$selectedSiteId ?? ''}
							displayComponent={SiteDisplay}
							onSelect={handleSiteChange}
							options={sitesData}
							maxWidth="16rem"
						/>

						<RichSelect
							label=""
							toolbar
							selectedValue={$selectedSnapshotId ?? CURRENT_VIEW_SENTINEL}
							displayComponent={snapshotDisplayWithLive}
							onSelect={handleSnapshotChange}
							options={snapshotOptions}
							fitToContent
						/>

						{#if !isReadOnly}
							{#if $selectedSnapshotId}
								<button
									class="btn-danger toolbar-control"
									onclick={handleDeleteSnapshot}
									disabled={deleteSnapshotMutation.isPending}
									title={common_delete()}
								>
									<Trash2 class="h-5 w-5" />
								</button>
							{/if}
						{/if}

						<div class="card-divider-v h-[38px]"></div>
					{/if}
					<!-- The canvas controls: expand and collapse, shortcuts, fit -->
					<div bind:this={canvasControlsSlot} class="flex shrink-0"></div>

					{#if currentTopology}
						<div class="ml-auto flex shrink-0 items-center gap-2">
							<!-- Sets the topology's actions apart from the canvas controls before them. -->
							<div class="card-divider-v mr-1 h-[38px]"></div>
							<ExportButton onclick={() => openModal('topology-export')} />
							<!-- A share always renders the LIVE view (the backend builds the share
						     graph from live entities + options), so the button stays available
						     while viewing a snapshot; the share modal shows an inline notice
						     clarifying that a share captures the live view, not the snapshot. -->
							{#if can('Share', 'Write', currentTopologyRow?.site_id)}
								<button
									class="btn-secondary toolbar-control"
									onclick={() => openModal('topology-share')}
									title={common_share()}
								>
									<Share2 class="h-5 w-5" />
								</button>
							{/if}
							{#if !isReadOnly && $selectedSnapshotId == null}
								<button
									class="btn-secondary toolbar-control"
									onclick={handleTakeSnapshot}
									disabled={takeSnapshotMutation.isPending || !$selectedSiteId}
									aria-label={topology_takeSnapshot()}
									data-tooltip={topology_takeSnapshot()}
									use:tooltip
								>
									<Camera class="h-5 w-5" />
									{#if !snapshotsEnabled}
										<!-- The button names the action; the badge only marks it as an upgrade. -->
										<Tag {...upgradeTagProps()} title={null} />
									{/if}
								</button>
							{/if}
						</div>
					{/if}
				</div>
			</div>

			{#if $showViewSwitcherHint && viewSwitcherEl}
				<ViewSwitcherHint anchor={viewSwitcherEl} />
			{/if}

			<!-- Each site gets its topology row when it is created, so a site without one is an
			     error to retry, not something the user creates. -->
			{#if topologyLoad.failed}
				<div class="p-4"><LoadFailedState onRetry={topologyLoad.retry} /></div>
			{:else if sitesQuery.isPending || topologiesQuery.isPending}
				<div class="min-h-0 flex-1"><TopologyCanvasPlaceholder scope={loadScope} /></div>
			{:else if sitesData.length === 0}
				<div class="p-4">
					<div class="card-static card text-secondary">
						{can('NewSite', 'Write') ? topology_noSites() : topology_noSiteAccess()}
					</div>
				</div>
			{:else if $selectedSiteId && !currentTopologyRow}
				<div class="p-4">
					<LoadFailedState
						title={topology_siteTopologyMissing()}
						subtitle=""
						onRetry={() => topologiesQuery.refetch()}
					/>
				</div>
			{:else if currentTopology}
				<div class="flex min-h-0 flex-1">
					{#if topologyAccess}
						<TopologyOptionsPanel
							topology={currentTopology}
							tutorialTopology={$showDependencyTutorial ? TUTORIAL_TOPOLOGY : undefined}
							{isReadOnly}
							onClearSelection={$showDependencyTutorial
								? finishDependencyTutorial
								: clearMultiSelect}
							onGroupCreated={() => {
								clearMultiSelect();
								updateHiddenEdgeTypes((hidden) =>
									hidden.filter((e) => !edgeTypes.getMetadata(e).is_dependency_edge)
								);
							}}
							onDependencyTypeChange={$showDependencyTutorial
								? () => (tutorialTypeToggled = true)
								: undefined}
						/>
					{/if}
					<div class="relative min-w-0 flex-1" id="topology-view-area">
						<TopologyViewer
							bind:this={topologyViewer}
							topology={currentTopology}
							{isActive}
							controlsTarget={canvasControlsSlot}
						/>
						{#if !topologyAccess}
							<!-- Free: the plan prompt from the first scan on, with its progress while it runs,
						     then over the org's own diagram, shrouded. -->
							<TopologyPlanRequiredOverlay scanning={!setup.includes('RunFirstScan')} />
						{:else if $showDependencyTutorial}
							<DependencyTutorial
								onDismiss={dismissDependencyTutorial}
								dependencyTypeToggled={tutorialTypeToggled}
							/>
						{/if}
						{#if topologyAccess && showAppWizard}
							<ApplicationSetupWizard
								{appTags}
								siteId={currentTopology.site_id}
								onComplete={handleWizardComplete}
							/>
						{/if}
						{#if topologyAccess && showFiltersEmptyState}
							<ViewFiltersEmptyState
								filters={emptyingFilters}
								viewName={views.getName($activeView) ?? $activeView}
								{isReadOnly}
							/>
						{:else if topologyAccess && showL2EmptyState}
							<L2EmptyStateOverlay
								hasInterfaceCredential={topologyDataQuery.data?.has_interface_credential ?? false}
							/>
						{/if}
					</div>
				</div>
			{:else}
				<!-- A site is being selected, or the selected view's data is on its way. -->
				<div class="min-h-0 flex-1"><TopologyCanvasPlaceholder scope={loadScope} /></div>
			{/if}
		</div>

		{#if currentTopology}
			<ExportModal
				name="topology-export"
				topologyId={currentTopology.id}
				topology={currentTopology}
				topologyName={currentSiteName}
				snapshotTakenAt={selectedSnapshot?.taken_at ?? null}
				isOpen={isExportModalOpen}
			/>
		{/if}
	{/if}
</SvelteFlowProvider>

{#if currentTopology}
	<SharesModal
		name="topology-share"
		topologyDisplayName={currentTopology.name}
		isOpen={isShareModalOpen}
		topologyId={currentTopology.id}
		siteId={currentTopology.site_id}
		isSnapshotView={$selectedSnapshotId != null}
		onClose={closeModal}
	/>
{/if}

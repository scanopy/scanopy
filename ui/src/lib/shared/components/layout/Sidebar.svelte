<script lang="ts">
	import daemonVersionGates from '#lib/data/daemon-version-gates.json';
	import { useCan, type Resource } from '#lib/features/auth/access.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import {
		isBillingPlanActive,
		isPlanLapsed,
		sidebarEntryOpens
	} from '#lib/features/organizations/types.ts';
	import SettingsModal from '#lib/features/settings/SettingsModal.svelte';
	import {
		billingPlans,
		entities,
		issuePriorities,
		productAreas
	} from '#lib/shared/stores/metadata.ts';
	import { useActiveSessionsQuery } from '#lib/features/discovery/queries.ts';
	import { useApiKeysQuery } from '#lib/features/daemon_api_keys/queries.ts';
	import { modalState } from '#lib/shared/stores/modal-registry.ts';
	import { entityUIConfig, TAB_LABELS } from '#lib/shared/entity-ui-config.ts';
	import type { EntityDiscriminants } from '#lib/api/entities.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { Bell, Menu, ChevronDown, History, Settings, Rocket, Search } from '@lucide/svelte';
	import KbdKey from '#lib/shared/components/feedback/KbdKey.svelte';
	import PaidCrown from '#lib/shared/components/PaidCrown.svelte';
	import NavBadge from '#lib/shared/components/layout/NavBadge.svelte';
	import { createColorHelper } from '#lib/shared/utils/styling.ts';
	import { GLOBAL_SEARCH_KEY, globalSearchOpen } from '#lib/features/search/results.ts';
	import { tableSearchFocused } from '#lib/shared/components/data/controls/listShortcuts.ts';
	import { onMount } from 'svelte';
	import type { Component } from 'svelte';
	import type { SubTab } from '#lib/shared/components/layout/ContentSubTabs.svelte';
	import {
		common_plans,
		globalSearch_openWithShortcut,
		globalSearch_searchAll,
		globalSearch_placeholder,
		daemons_legacyKeyHelp,
		common_settings,
		common_shortcutsPausedInSearch,
		discovery_scansRunning
	} from '#lib/paraglide/messages.js';
	import { useSetupQuery } from '#lib/features/home/queries.ts';
	import { useIssueSummaryQuery } from '#lib/features/issues/queries.ts';

	// Import tab components
	import TopologyTab from '#lib/features/topology/components/TopologyTab.svelte';
	import DiscoveryScheduledTab from '#lib/features/discovery/components/tabs/DiscoveryScheduledTab.svelte';
	import DiscoveryHistoryTab from '#lib/features/discovery/components/tabs/DiscoveryHistoryTab.svelte';
	import SitesTab from '#lib/features/sites/components/SitesTab.svelte';
	import SubnetTab from '#lib/features/subnets/components/SubnetTab.svelte';
	import VlanTab from '#lib/features/vlans/components/VlanTab.svelte';
	import HostTab from '#lib/features/hosts/components/HostTab.svelte';
	import ServiceTab from '#lib/features/services/components/ServiceTab.svelte';
	import DaemonTab from '#lib/features/daemons/components/DaemonTab.svelte';
	import ApiKeyTab from '#lib/features/daemon_api_keys/components/ApiKeyTab.svelte';
	import UserTab from '#lib/features/users/components/UserTab.svelte';
	import ServersTab from '#lib/features/servers/ServersTab.svelte';
	import UserApiKeyTab from '#lib/features/user_api_keys/components/UserApiKeyTab.svelte';
	import TagTab from '#lib/features/tags/components/TagTab.svelte';
	import TagGroupTab from '#lib/features/tags/components/TagGroupTab.svelte';
	import CredentialsTab from '#lib/features/credentials/components/CredentialsTab.svelte';

	import IssuesTab from '#lib/features/issues/components/IssuesTab.svelte';
	import SetupTab from '#lib/features/home/components/SetupTab.svelte';
	import { firstStepsOpen, setupStepsLeft } from '#lib/features/home/setup-list.ts';

	let {
		activeTab = $bindable('topology'),
		collapsed = $bindable(false),
		// eslint-disable-next-line no-useless-assignment
		allTabs = $bindable<
			Array<{
				id: string;
				// eslint-disable-next-line @typescript-eslint/no-explicit-any
				component: any;
				subTabIds?: string[];
				subTabDefs?: SubTab[];
				fullBleed?: boolean;
			}>
		>([]),
		showSettings = $bindable(false),
		settingsInitialTab = 'account',
		settingsDismissible = true,
		mainAppLocked = false,
		mainAppAvailable = false,
		homeTabsAvailable = false,
		licensedPlanPending = false,
		homeTabs = null
	}: {
		activeTab?: string;
		collapsed?: boolean;
		allTabs?: Array<{
			id: string;
			// eslint-disable-next-line @typescript-eslint/no-explicit-any
			component: any;
			subTabIds?: string[];
			subTabDefs?: SubTab[];
			/** The tab fills the content area edge to edge, without the page padding. */
			fullBleed?: boolean;
		}>;
		showSettings?: boolean;
		settingsInitialTab?: string;
		settingsDismissible?: boolean;
		/** Org is locked out of the main app (licensed self-hosted plan on a
		 * cloud server): hide main navigation. Settings stays
		 * available, with Support as one of its tabs. */
		mainAppLocked?: boolean;
		/** Config and org have loaded and the org is not locked. Main-app queries
		 * wait for this rather than for `!mainAppLocked`, which is also true
		 * before the lock state is known, and the backend rejects them with 403
		 * for a locked org. */
		mainAppAvailable?: boolean;
		/** The Issues and Setup entries can be read: the main app is available, or the org is on a
		 * licensed self-hosted plan on Scanopy Cloud, which reads its account's Issues and Setup steps
		 * here and nothing else. */
		homeTabsAvailable?: boolean;
		/** Passed through to the Settings modal, which shows the license lock on it
		 * while the just-picked licensed plan is still in flight. */
		licensedPlanPending?: boolean;
		/** The tabs the org opens on Scanopy Cloud (`licenseHomeTabs`): a license-plan org sees only
		 * these and Settings. Null shows every entry. */
		homeTabs?: readonly string[] | null;
	} = $props();

	// TanStack Query for current user and organization
	const organizationQuery = useOrganizationQuery();
	let organization = $derived(organizationQuery.data);

	// Derived values from queries
	const can = useCan();
	let isBillingEnabled = $derived(organization ? isBillingPlanActive(organization) : false);
	let planMeta = $derived(billingPlans.getMetadata(organization?.plan?.type ?? null));
	// A free tier: cloud Free (`is_free`), or self-hosted Community, the one plan that is neither
	// commercial nor billed through Stripe. Both have plans to move up to; Starter, though not
	// commercial, is a paid Stripe plan.
	let isFreePlan = $derived(
		planMeta.is_free === true ||
			(planMeta.is_commercial === false && planMeta.is_stripe_managed === false)
	);
	let isOwner = $derived(can('Billing', 'Write'));
	let showFreeUpgradeButton = $derived(isFreePlan && isOwner && isBillingEnabled);

	// How many scans are running, shown beside Scans. Activity, not something to fix, so a count in
	// an outlined tag rather than a badge: the Bell is the only badge for something to act on.
	const activeSessionsQuery = useActiveSessionsQuery(() => mainAppAvailable);
	let runningScans = $derived(activeSessionsQuery.data?.length ?? 0);

	// Legacy (unbound) daemon API keys. When none exist, the Daemon API Keys sub-tab is
	// hidden and the Daemons group collapses to a single-entity page (no tab strip).
	const daemonApiKeysQuery = useApiKeysQuery({
		enabled: () => mainAppAvailable && can('DaemonApiKey', 'Read')
	});
	let hasLegacyDaemonKeys = $derived(
		(daemonApiKeysQuery.data ?? []).some((k) => k.daemon_id == null)
	);

	// Whether a content sub-tab should be shown: permission-gated, plus data gates
	// (the Daemon API Keys sub-tab only appears while legacy keys exist).
	function isSubTabVisible(st: { id: string; requires?: Resource }): boolean {
		if (st.requires && !can(st.requires, 'Read')) return false;
		if (st.id === entityUIConfig.DaemonApiKey!.tabId && !hasLegacyDaemonKeys) return false;
		return true;
	}

	// The Bell counts every Issue the summary reports, in the color of the most urgent priority
	// open; the Setup badge counts the steps left. Each entry shows while it has any, and while it
	// is the open tab, so clearing the last one doesn't take the page away. The Bell is the only
	// badge for something to fix.
	const issueSummaryQuery = useIssueSummaryQuery({ enabled: () => homeTabsAvailable });
	let issueCount = $derived(issueSummaryQuery.data?.count ?? 0);
	let topIssuePriority = $derived(issueSummaryQuery.data?.top_priority ?? null);
	const setupQuery = useSetupQuery({ enabled: () => homeTabsAvailable });
	let setupStepsRemaining = $derived(
		setupStepsLeft(setupQuery.data ?? [], organization ? isPlanLapsed(organization) : false)
	);
	// While a first step is open (no daemon, no scan, map never opened), the Setup entry stands out:
	// tinted, with a pulsing badge.
	let setupUrgent = $derived(
		firstStepsOpen(setupQuery.data ?? [], organization ? isPlanLapsed(organization) : false)
	);

	/**
	 * Whether the Issues or Setup entry shows: while it has something in it, or is open, and only
	 * while it can be read.
	 */
	function isHomeTabVisible(id: string): boolean {
		if ((id === 'issues' || id === 'setup') && !homeTabsAvailable) return false;
		if (id === 'issues') return issueCount > 0 || activeTab === 'issues';
		if (id === 'setup') return setupStepsRemaining > 0 || activeTab === 'setup';
		return true;
	}

	// Sync settings modal state from modal registry (for deep-link opens)
	$effect(() => {
		if ($modalState.name === 'settings' && !showSettings) {
			settingsInitialTab = $modalState.tab ?? 'account';
			showSettings = true;
		}
	});

	interface NavItem {
		id: string;
		label: string;
		icon: IconComponent;
		entityType?: EntityDiscriminants; // Links this nav item to an entity type via entityUIConfig
		component?: Component;
		/** The tab fills the content area edge to edge, its own bars set against the frame. */
		fullBleed?: boolean;
		position?: 'main' | 'bottom';
		/** A bottom item drawn as an icon button, in one row with the others, its label the tooltip. */
		iconOnly?: boolean;
		onClick?: () => void | Promise<void>;
		requires?: Resource; // The resource a user has to be able to read to see this item.
		requiresBilling?: boolean; // Whether this requires billing to be enabled
		/** Shown only when the plan's license home tabs list it, never in the open app. */
		licenseHomeTabOnly?: boolean;
		children?: NavItem[]; // Nested child items (displayed indented under parent)
		subTabs?: (SubTab & { requires?: Resource })[]; // Content area sub-tabs
	}

	interface NavSection {
		id: string;
		label: string;
		items: NavItem[];
		position?: 'main' | 'bottom';
	}

	type NavConfig = (NavSection | NavItem)[];

	const SIDEBAR_STORAGE_KEY = 'scanopy-sidebar-collapsed';

	// Base navigation config (before filtering)
	/**
	 * The sidebar item each entity type gets inside its section. Which section it sits in, and where,
	 * comes from the entity metadata (its product area in `category`, and declaration order), the same order the global
	 * search lists its groups in. An entity with no item here (a host's ports, say) has no tab.
	 */
	const entityNavItems: Partial<Record<EntityDiscriminants, NavItem>> = {
		Topology: {
			id: entityUIConfig.Topology!.tabId,
			label: TAB_LABELS[entityUIConfig.Topology!.tabId],
			icon: entities.getIconComponent('Topology'),
			entityType: 'Topology',
			component: TopologyTab,
			fullBleed: true
		},
		Site: {
			id: entityUIConfig.Site!.tabId,
			label: TAB_LABELS[entityUIConfig.Site!.tabId],
			icon: entities.getIconComponent('Site'),
			entityType: 'Site',
			component: SitesTab
		},
		Vlan: {
			id: entityUIConfig.Vlan!.tabId,
			label: TAB_LABELS[entityUIConfig.Vlan!.tabId],
			icon: entities.getIconComponent('Vlan'),
			entityType: 'Vlan',
			component: VlanTab
		},
		Subnet: {
			id: entityUIConfig.Subnet!.tabId,
			label: TAB_LABELS[entityUIConfig.Subnet!.tabId],
			icon: entities.getIconComponent('Subnet'),
			entityType: 'Subnet',
			component: SubnetTab
		},
		Host: {
			id: entityUIConfig.Host!.tabId,
			label: TAB_LABELS[entityUIConfig.Host!.tabId],
			icon: entities.getIconComponent('Host'),
			entityType: 'Host',
			component: HostTab
		},
		Service: {
			id: entityUIConfig.Service!.tabId,
			label: TAB_LABELS[entityUIConfig.Service!.tabId],
			icon: entities.getIconComponent('Service'),
			entityType: 'Service',
			component: ServiceTab
		},
		Discovery: {
			id: 'discovery',
			label: TAB_LABELS['discovery'],
			icon: entities.getIconComponent('Discovery'),
			subTabs: [
				{
					id: entityUIConfig.Discovery!.tabId,
					label: TAB_LABELS[entityUIConfig.Discovery!.tabId],
					icon: entities.getIconComponent('Discovery'),
					component: DiscoveryScheduledTab
				},
				{
					id: 'discovery-history',
					label: TAB_LABELS['discovery-history'],
					icon: History as IconComponent,
					component: DiscoveryHistoryTab
				}
			]
		},
		// Legacy daemon API keys are a sub-tab of Daemons, not an item of their own.
		Daemon: {
			id: 'daemons-group',
			label: TAB_LABELS[entityUIConfig.Daemon!.tabId],
			icon: entities.getIconComponent('Daemon'),
			subTabs: [
				{
					id: entityUIConfig.Daemon!.tabId,
					label: TAB_LABELS[entityUIConfig.Daemon!.tabId],
					icon: entities.getIconComponent('Daemon'),
					component: DaemonTab
				},
				{
					id: entityUIConfig.DaemonApiKey!.tabId,
					label: TAB_LABELS[entityUIConfig.DaemonApiKey!.tabId],
					subtitle: daemons_legacyKeyHelp({
						version: daemonVersionGates.last_without_server_provisioned_identity
					}),
					icon: entities.getIconComponent('DaemonApiKey'),
					component: ApiKeyTab,
					requires: 'DaemonApiKey'
				}
			]
		},
		// Tag groups are a sub-tab of Tags: groups exist to order and scope tags.
		Tag: {
			id: 'tags-group',
			label: TAB_LABELS[entityUIConfig.Tag!.tabId],
			icon: entities.getIconComponent('Tag'),
			subTabs: [
				{
					id: entityUIConfig.Tag!.tabId,
					label: TAB_LABELS[entityUIConfig.Tag!.tabId],
					icon: entities.getIconComponent('Tag'),
					component: TagTab
				},
				{
					id: entityUIConfig.TagGroup!.tabId,
					label: TAB_LABELS[entityUIConfig.TagGroup!.tabId],
					icon: entities.getIconComponent('TagGroup'),
					component: TagGroupTab
				}
			]
		},
		User: {
			id: entityUIConfig.User!.tabId,
			label: TAB_LABELS[entityUIConfig.User!.tabId],
			icon: entities.getIconComponent('User'),
			entityType: 'User',
			component: UserTab,
			requires: 'Member'
		},
		// Shown only where the plan lists it among its license home tabs: a license-plan org on
		// Scanopy Cloud, the only place servers are recorded.
		Server: {
			id: entityUIConfig.Server!.tabId,
			label: TAB_LABELS[entityUIConfig.Server!.tabId],
			icon: entities.getIconComponent('Server'),
			entityType: 'Server',
			component: ServersTab,
			requires: 'Server',
			licenseHomeTabOnly: true
		},
		UserApiKey: {
			id: entityUIConfig.UserApiKey!.tabId,
			label: TAB_LABELS[entityUIConfig.UserApiKey!.tabId],
			icon: entities.getIconComponent('UserApiKey'),
			entityType: 'UserApiKey',
			component: UserApiKeyTab,
			requires: 'UserApiKey'
		},
		Credential: {
			id: entityUIConfig.Credential!.tabId,
			label: TAB_LABELS[entityUIConfig.Credential!.tabId],
			icon: entities.getIconComponent('Credential'),
			entityType: 'Credential',
			component: CredentialsTab
		}
	};

	/**
	 * One section per product area that has items, in area order, items in entity order. An area
	 * with a single item (Topology) shows that item at the top level instead of a one-row section.
	 */
	const entitySections: NavConfig = productAreas
		.getItems()
		.flatMap<NavSection | NavItem>((area) => {
			const items = entities
				.getItems()
				.filter((entity) => entity.category === area.id)
				.flatMap((entity) => entityNavItems[entity.id as EntityDiscriminants] ?? []);
			if (items.length === 1) return items;
			return items.length > 0 ? [{ id: area.id, label: productAreas.getName(area.id), items }] : [];
		});

	// The Setup entry's badge color. Its icon is the entry's own, below.
	const SETUP_BADGE_COLOR = createColorHelper('Blue');

	const baseNavConfig: NavConfig = [
		{
			id: 'setup',
			label: TAB_LABELS['setup'],
			icon: Rocket as IconComponent,
			component: SetupTab
		},
		...entitySections,
		{
			id: 'issues',
			label: TAB_LABELS['issues'],
			icon: Bell as IconComponent,
			component: IssuesTab,
			position: 'bottom',
			iconOnly: true
		},
		{
			id: 'settings',
			label: common_settings(),
			icon: Settings as IconComponent,
			position: 'bottom',
			iconOnly: true,
			onClick: async () => {
				showSettings = true;
			}
		}
	];

	// Extract all tabs with components from the filtered nav config and expose to parent
	// Use navConfig (filtered by permissions) instead of baseNavConfig to prevent
	// instantiating components the user doesn't have permission to access
	$effect(() => {
		const tabs: Array<{
			id: string;
			// eslint-disable-next-line @typescript-eslint/no-explicit-any
			component: any;
			subTabIds?: string[];
			subTabDefs?: SubTab[];
			fullBleed?: boolean;
		}> = [];

		// Helper to extract tabs from an item and its children
		function extractTabsFromItem(item: NavItem) {
			if (item.subTabs && item.subTabs.length > 0) {
				// Emit a single entry with all sub-tab IDs and defs
				const visibleSubTabs = item.subTabs.filter(isSubTabVisible);
				if (visibleSubTabs.length > 0) {
					tabs.push({
						id: item.id,
						component: null,
						subTabIds: visibleSubTabs.map((st) => st.id),
						subTabDefs: visibleSubTabs
					});
				}
			} else if (item.component) {
				tabs.push({ id: item.id, component: item.component, fullBleed: item.fullBleed });
			}
			// Also extract tabs from children
			if (item.children) {
				for (const child of item.children) {
					extractTabsFromItem(child);
				}
			}
		}

		for (const configItem of navConfig) {
			if (isSection(configItem)) {
				// Get tabs from section items
				for (const item of configItem.items) {
					extractTabsFromItem(item);
				}
			} else {
				// Standalone item
				extractTabsFromItem(configItem);
			}
		}

		allTabs = tabs;
	});

	// Helper to check billing requirements
	function meetsBillingRequirement(item: NavItem): boolean {
		// If billing not required, always show
		if (!item.requiresBilling) {
			return true;
		}

		// If billing is required, check if it's enabled
		return isBillingEnabled;
	}

	// Helper to check if item should be visible
	function isItemVisible(item: NavItem): boolean {
		return (
			sidebarEntryOpens(item.id, homeTabs) &&
			(!item.licenseHomeTabOnly || (homeTabs?.includes(item.id) ?? false)) &&
			(!item.requires || can(item.requires, 'Read')) &&
			meetsBillingRequirement(item) &&
			isHomeTabVisible(item.id)
		);
	}

	// Helper to filter an item and its children/subTabs
	function filterItemWithChildren(item: NavItem): NavItem | null {
		if (!isItemVisible(item)) {
			return null;
		}

		// If item has subTabs, filter by permissions + data gates
		if (item.subTabs) {
			const visibleSubTabs = item.subTabs.filter(isSubTabVisible);
			if (visibleSubTabs.length === 0) {
				return null;
			}
			return { ...item, subTabs: visibleSubTabs };
		}

		// If item has children, filter them too
		if (item.children) {
			const visibleChildren = item.children.filter(isItemVisible);
			return {
				...item,
				children: visibleChildren.length > 0 ? visibleChildren : undefined
			};
		}

		return item;
	}

	// Filter nav config based on user permissions and billing status
	let navConfig = $derived.by((): NavConfig => {
		return baseNavConfig
			.map((configItem) => {
				if (isSection(configItem)) {
					// Filter items within the section (including their children)
					const visibleItems = configItem.items
						.map(filterItemWithChildren)
						.filter((item): item is NavItem => item !== null);

					// Only include section if it has visible items
					if (visibleItems.length === 0) {
						return null;
					}

					return {
						...configItem,
						items: visibleItems
					};
				} else {
					// Standalone item - check if it should be visible
					return filterItemWithChildren(configItem);
				}
			})
			.filter((item): item is NavSection | NavItem => item !== null);
	});

	// Track collapsed state for each section
	let sectionStates = $state<Record<string, boolean>>({});

	// Helper to check if item is a section
	function isSection(item: NavSection | NavItem): item is NavSection {
		return 'items' in item;
	}

	// Filter nav items by position
	function filterByPosition(items: NavConfig, position: 'main' | 'bottom'): NavConfig {
		return items.filter((item) => {
			const itemPosition = isSection(item) ? item.position : item.position;
			return itemPosition === position || (position === 'main' && !itemPosition);
		});
	}

	let mainNavItems = $derived(
		mainAppLocked && homeTabs == null ? [] : filterByPosition(navConfig, 'main')
	);
	let bottomNavItems = $derived(
		filterByPosition(navConfig, 'bottom').filter((item): item is NavItem => !isSection(item))
	);
	let labelledBottomItems = $derived(bottomNavItems.filter((item) => !item.iconOnly));
	let iconBottomItems = $derived(bottomNavItems.filter((item) => item.iconOnly));

	onMount(() => {
		if (typeof window !== 'undefined') {
			try {
				const stored = localStorage.getItem(SIDEBAR_STORAGE_KEY);
				if (stored !== null) {
					collapsed = JSON.parse(stored);
				} else {
					// Below `sm` the expanded sidebar takes most of the screen, so a phone starts collapsed.
					collapsed = window.matchMedia('(width < 40rem)').matches;
				}

				// Load section states
				baseNavConfig.forEach((item) => {
					if (isSection(item)) {
						const key = `scanopy-section-${item.id}-collapsed`;
						const sectionStored = localStorage.getItem(key);
						if (sectionStored !== null) {
							sectionStates[item.id] = JSON.parse(sectionStored);
						} else {
							sectionStates[item.id] = false; // Default expanded
						}
					}
				});
			} catch (error) {
				console.warn('Failed to load sidebar state from localStorage:', error);
			}
		}
	});

	function toggleCollapse() {
		collapsed = !collapsed;

		// Save to localStorage
		if (typeof window !== 'undefined') {
			try {
				localStorage.setItem(SIDEBAR_STORAGE_KEY, JSON.stringify(collapsed));
			} catch (error) {
				console.error('Failed to save sidebar state to localStorage:', error);
			}
		}
	}

	function toggleSection(sectionId: string) {
		sectionStates[sectionId] = !sectionStates[sectionId];

		if (typeof window !== 'undefined') {
			try {
				const key = `scanopy-section-${sectionId}-collapsed`;
				localStorage.setItem(key, JSON.stringify(sectionStates[sectionId]));
			} catch (error) {
				console.error('Failed to save section state:', error);
			}
		}
	}

	function handleItemClick(item: NavItem) {
		if (item.onClick) {
			item.onClick();
		} else if (item.subTabs && item.subTabs.length > 0) {
			// Navigate to first visible sub-tab, or stay on current if already on one
			const isAlreadyOnSubTab = item.subTabs.some((st) => activeTab === st.id);
			if (!isAlreadyOnSubTab) {
				activeTab = item.subTabs[0].id;
			}
		} else {
			activeTab = item.id;
		}
	}

	// Helper to check if a nav item (or its sub-tabs) is currently active
	function isItemActive(item: NavItem): boolean {
		if (item.subTabs) {
			return item.subTabs.some((st) => activeTab === st.id);
		}
		return activeTab === item.id;
	}

	// The badge on a nav item, or null for none: one place that maps an item to its badge (Issues →
	// its Issues, counted, in the most urgent priority's color; Setup → its steps left, counted).
	function itemBadge(item: NavItem): { color: string; count?: number; pulse?: boolean } | null {
		if (item.id === 'issues' && issueCount > 0) {
			return { color: issuePriorities.getColorHelper(topIssuePriority).rgb, count: issueCount };
		}
		if (item.id === 'setup' && setupStepsRemaining > 0) {
			return { color: SETUP_BADGE_COLOR.rgb, count: setupStepsRemaining, pulse: setupUrgent };
		}
		return null;
	}

	const inactiveButtonClass =
		'text-tertiary hover:text-secondary hover:bg-gray-100 dark:hover:bg-gray-800 border border-(--color-bg-sidebar)';
	// The Setup entry while a first step is open: tinted blue, the same border width as the
	// inactive style so nothing shifts.
	const urgentButtonClass =
		'border border-blue-500/40 bg-blue-500/10 text-blue-700 hover:bg-blue-500/20 dark:text-blue-300';

	/** The style of an entry that isn't the open tab. */
	function inactiveClass(item: NavItem): string {
		return item.id === 'setup' && setupUrgent ? urgentButtonClass : inactiveButtonClass;
	}

	const sectionHeaderClass =
		'text-secondary hover:text-primary flex w-full items-center rounded-lg text-xs font-semibold uppercase tracking-wide transition-colors hover:bg-gray-100/50 dark:hover:bg-gray-800/50';

	const baseClasses = 'flex w-full items-center rounded-lg font-medium transition-colors';
	const iconButtonClasses =
		'flex items-center justify-center rounded-lg font-medium transition-colors';

	/** The palette's shortcut as this platform spells it. */
	const searchShortcut = GLOBAL_SEARCH_KEY;
</script>

<!-- A bottom entry: a labelled row, or an icon button whose label is its tooltip. -->
{#snippet bottomButton(item: NavItem, iconOnly: boolean)}
	{@const badge = itemBadge(item)}
	<button
		onclick={() => handleItemClick(item)}
		class="{iconOnly ? iconButtonClasses : baseClasses} {activeTab === item.id ||
		(item.id === 'settings' && showSettings)
			? 'border border-blue-500/30 bg-blue-100 text-primary dark:border-blue-600 dark:bg-blue-700'
			: inactiveClass(item)}"
		style="height: 2rem; padding: 0.375rem 0.75rem;"
		title={iconOnly || collapsed ? item.label : ''}
		aria-label={item.label}
	>
		<span class="relative">
			<item.icon class="h-5 w-5 shrink-0" />
			{#if badge}
				<NavBadge {...badge} class="absolute -top-1.5 -right-1.5" />
			{/if}
		</span>
		{#if !iconOnly && !collapsed}
			<span class="ml-3 truncate">{item.label}</span>
		{/if}
	</button>
{/snippet}

<div
	class="sidebar flex shrink-0 flex-col transition-all duration-300"
	class:w-16={collapsed}
	class:w-48={!collapsed}
>
	<!-- Logo/Brand -->
	<div class="flex min-h-0 flex-1 flex-col overflow-y-auto">
		<div class="px-2 py-4">
			<button
				onclick={toggleCollapse}
				class="flex w-full items-center rounded-lg text-tertiary transition-colors hover:bg-gray-100 hover:text-secondary dark:hover:bg-gray-800"
				style="height: 38px; padding: 0.375rem 0.75rem;"
				aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
			>
				<Menu class="h-5 w-5 shrink-0" />
				{#if !collapsed}
					<img src="/logos/scanopy-logo.png" alt="Logo" class="ml-2 h-6 w-auto rounded-sm" />
					<h1 class="ml-1.5 text-sm font-bold text-primary">Scanopy</h1>
				{/if}
			</button>
			<!-- Global search. Collapsed, the bar shrinks to its icon and the shortcut moves to the
			     tooltip, the way every other collapsed sidebar item keeps its label. -->
			{#if mainAppAvailable && !mainAppLocked}
				<!-- Styled as the search input it opens, like every other search box: same border,
				     height and key chip. -->
				<button
					type="button"
					onclick={() => globalSearchOpen.set(true)}
					class="{collapsed
						? `${inactiveButtonClass} justify-center rounded-lg`
						: 'input-field text-muted hover:border-gray-400 dark:hover:border-gray-500'} toolbar-control mt-2 flex w-full items-center gap-2 px-3"
					title={collapsed ? globalSearch_openWithShortcut({ shortcut: searchShortcut }) : ''}
					aria-label={globalSearch_placeholder()}
					aria-keyshortcuts={searchShortcut}
				>
					<Search class="h-4 w-4 shrink-0 text-tertiary" />
					{#if !collapsed}
						<span class="flex-1 truncate text-left">{globalSearch_searchAll()}</span>
						<!-- Dims while a table search has focus: the key types there instead. -->
						<span
							class="inline-flex transition-opacity {$tableSearchFocused ? 'opacity-40' : ''}"
							title={$tableSearchFocused ? common_shortcutsPausedInSearch() : undefined}
						>
							<KbdKey key={searchShortcut} size="sm" />
						</span>
					{/if}
				</button>
			{/if}
		</div>

		<!-- Main Navigation -->
		<nav class="flex-1 overflow-y-auto px-2 py-2">
			<ul class="space-y-3">
				{#each mainNavItems as configItem (configItem.id)}
					{#if isSection(configItem)}
						<!-- Section with items -->
						<li>
							{#if !collapsed}
								<button
									onclick={() => toggleSection(configItem.id)}
									class={sectionHeaderClass}
									style="height: 2rem; padding: 0.25rem 0.75rem;"
								>
									<span class="flex-1 text-left">{configItem.label}</span>
									<ChevronDown
										class="h-4 w-4 shrink-0 transition-transform {sectionStates[configItem.id]
											? '-rotate-90'
											: ''}"
									/>
								</button>
							{/if}

							{#if !sectionStates[configItem.id] || collapsed}
								<ul class="mt-1 space-y-1" class:mt-0={collapsed}>
									{#each configItem.items as item (item.id)}
										{@const badge = itemBadge(item)}
										<li>
											<button
												onclick={() => handleItemClick(item)}
												class="{baseClasses} {isItemActive(item)
													? 'border border-blue-500/30 bg-blue-100 text-primary dark:border-blue-600 dark:bg-blue-700'
													: inactiveClass(item)}"
												style="height: 2rem; padding: 0.375rem 0.75rem;"
												title={collapsed ? item.label : ''}
											>
												<span class="relative">
													<item.icon class="h-4 w-4 shrink-0" />
													{#if badge}
														<NavBadge {...badge} class="absolute -top-1.5 -right-1.5" />
													{/if}
												</span>
												{#if !collapsed}
													<span class="ml-2.5 truncate">{item.label}</span>
													{#if item.id === 'discovery' && runningScans > 0}
														<span
															class="ml-auto shrink-0 rounded-full border border-current px-1.5 text-[10px] leading-4 font-medium whitespace-nowrap"
														>
															{discovery_scansRunning({ count: runningScans })}
														</span>
													{/if}
												{/if}
											</button>
											<!-- Render children if present -->
											{#if item.children && item.children.length > 0}
												<ul class="mt-1 space-y-1" class:ml-4={!collapsed}>
													{#each item.children as child (child.id)}
														<li>
															<button
																onclick={() => handleItemClick(child)}
																class="{baseClasses} {activeTab === child.id
																	? 'border border-blue-500/30 bg-blue-100 text-primary dark:border-blue-600 dark:bg-blue-700'
																	: inactiveButtonClass}"
																style="height: 2.25rem; padding: 0.375rem 0.75rem;"
																title={collapsed ? child.label : ''}
															>
																<child.icon class="h-4 w-4 shrink-0" />
																{#if !collapsed}
																	<span class="ml-3 truncate text-sm">{child.label}</span>
																{/if}
															</button>
														</li>
													{/each}
												</ul>
											{/if}
										</li>
									{/each}
								</ul>
							{/if}
						</li>
					{:else}
						<!-- Standalone item (no section, no indentation) -->
						{@const badge = itemBadge(configItem)}
						<li>
							<button
								onclick={() => handleItemClick(configItem)}
								class="{baseClasses} {activeTab === configItem.id ||
								(configItem.id === 'settings' && showSettings)
									? 'border border-blue-500/30 bg-blue-100 text-primary dark:border-blue-600 dark:bg-blue-700'
									: inactiveClass(configItem)}"
								style="height: 2rem; padding: 0.375rem 0.75rem;"
								title={collapsed ? configItem.label : ''}
							>
								<span class="relative">
									<configItem.icon class="h-4 w-4 shrink-0" />
									{#if badge}
										<NavBadge {...badge} class="absolute -top-1.5 -right-1.5" />
									{/if}
								</span>
								{#if !collapsed}
									<span class="ml-2.5 truncate">{configItem.label}</span>
								{/if}
							</button>
						</li>
					{/if}
				{/each}
			</ul>
		</nav>
	</div>

	<!-- Bottom Navigation -->
	<div class="shrink-0 border-t px-2 py-2" style="border-color: var(--color-border)">
		<ul class="space-y-1">
			{#each labelledBottomItems as item (item.id)}
				<li>
					{@render bottomButton(item, false)}
				</li>
			{/each}
			{#if iconBottomItems.length > 0 || showFreeUpgradeButton}
				<!-- Icon buttons spread evenly across one row (a centered column when collapsed), each label its tooltip. -->
				<li class="flex items-center justify-evenly gap-1 {collapsed ? 'flex-col' : ''}">
					{#if showFreeUpgradeButton}
						<!-- The way to the plans, marked with the paid crown. -->
						<button
							class="{iconButtonClasses} {inactiveButtonClass}"
							style="height: 2rem; padding: 0.375rem 0.75rem;"
							title={common_plans()}
							aria-label={common_plans()}
							onclick={() => triggerUpgrade({ source: 'sidebar', surface: 'sidebar' })}
						>
							<PaidCrown size={20} />
						</button>
					{/if}
					{#each iconBottomItems as item (item.id)}
						{@render bottomButton(item, true)}
					{/each}
				</li>
			{/if}
		</ul>
	</div>
</div>

<SettingsModal
	isOpen={showSettings}
	name="settings"
	onClose={() => (showSettings = false)}
	initialTab={settingsInitialTab}
	dismissible={settingsDismissible}
	{licensedPlanPending}
/>

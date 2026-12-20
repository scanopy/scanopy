/**
 * Unified entity UI configuration module.
 * Single source of truth mapping EntityDiscriminants to tab IDs, modal names, and display components.
 */

import type { EntityDiscriminants } from '#lib/api/entities.ts';
import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
import { InterfaceDisplay } from '#lib/shared/components/forms/selection/display/InterfaceDisplay.svelte';
import { SubnetDisplay } from '#lib/shared/components/forms/selection/display/SubnetDisplay.svelte';
import { DaemonDisplay } from '#lib/shared/components/forms/selection/display/DaemonDisplay.svelte';
import { DependencyDisplay } from '#lib/shared/components/forms/selection/display/DependencyDisplay.svelte';
import { SiteDisplay } from '#lib/shared/components/forms/selection/display/SiteDisplay.svelte';
import { TagGroupDisplay } from '#lib/shared/components/forms/selection/display/TagGroupDisplay.svelte';
import { CredentialDisplay } from '#lib/shared/components/forms/selection/display/CredentialDisplay.svelte';
import { TopologyDisplay } from '#lib/shared/components/forms/selection/display/TopologyDisplay.svelte';
import { DaemonApiKeyDisplay } from '#lib/shared/components/forms/selection/display/DaemonApiKeyDisplay.svelte';
import { BindingDisplay } from '#lib/shared/components/forms/selection/display/BindingDisplay.svelte';
import { UserDisplay } from '#lib/shared/components/forms/selection/display/UserDisplay.svelte';
import { DiscoveryDisplay } from '#lib/shared/components/forms/selection/display/DiscoveryDisplay.svelte';
import { PortDisplay } from '#lib/shared/components/forms/selection/display/PortDisplay.svelte';
import { VlanDisplay } from '#lib/shared/components/forms/selection/display/VlanDisplay.svelte';
import { TagDisplay } from '#lib/shared/components/forms/selection/display/TagDisplay.svelte';
import { UserApiKeyDisplay } from '#lib/shared/components/forms/selection/display/UserApiKeyDisplay.svelte';
import { ServerDisplay } from '#lib/shared/components/forms/selection/display/ServerDisplay.svelte';

export interface EntityUIConfig {
	tabId: string;
	modalName?: string;
	/** The modal the tab's create button opens, when it differs from the editor. */
	createModalName?: string;
	// eslint-disable-next-line @typescript-eslint/no-explicit-any
	displayComponent?: EntityDisplayComponent<any, any>;
	/** For sub-entities: the parent entity type that owns the edit modal */
	parentType?: EntityDiscriminants;
	/** For sub-entities: field name in entity data containing the parent's ID */
	parentIdField?: string;
	/** For sub-entities: which tab to open in the parent's modal */
	modalTab?: string;
	/**
	 * Where one entity of this type opens instead, when it depends on the entity's data: a
	 * discovery run opens in the history tab, a scan configuration in the scans tab.
	 */
	forEntity?: (data: Record<string, unknown>) => EntityUIConfig | undefined;
	/** Every config `forEntity` can return, so the modals it names can be listed without data. */
	variants?: EntityUIConfig[];
}

/** Tab ID → display label. Single source of truth for sidebar and back navigation. */
export const TAB_LABELS: Record<string, string> = {
	setup: 'Setup',
	issues: 'Issues',
	topology: 'Topology',
	discovery: 'Scans',
	'discovery-scans': 'Scans',
	'discovery-history': 'Historical',
	daemons: 'Daemons',
	'daemon-api-keys': 'API Keys',
	sites: 'Sites',
	subnets: 'Subnets',
	vlans: 'VLANs',
	hosts: 'Hosts',
	services: 'Services',
	tags: 'Tags',
	'tag-groups': 'Tag Groups',
	users: 'Users',
	servers: 'Servers',
	'api-keys': 'API Keys',
	credentials: 'Credentials'
};

/** A historical discovery run opens in the history tab's read-only detail modal. */
const HISTORICAL_DISCOVERY: EntityUIConfig = {
	tabId: 'discovery-history',
	modalName: 'discovery-history-detail'
};

export const entityUIConfig: Record<EntityDiscriminants, EntityUIConfig | null> = {
	Host: { tabId: 'hosts', modalName: 'host-editor', displayComponent: HostDisplay },
	Service: { tabId: 'services', modalName: 'service-editor', displayComponent: ServiceDisplay },
	IPAddress: {
		tabId: 'hosts',
		displayComponent: IPAddressDisplay,
		parentType: 'Host',
		parentIdField: 'host_id',
		modalTab: 'ip-addresses'
	},
	Interface: {
		tabId: 'hosts',
		displayComponent: InterfaceDisplay,
		parentType: 'Host',
		parentIdField: 'host_id',
		modalTab: 'interfaces'
	},
	Vlan: { tabId: 'vlans', modalName: 'vlan-editor', displayComponent: VlanDisplay },
	Port: {
		tabId: 'hosts',
		displayComponent: PortDisplay,
		parentType: 'Host',
		parentIdField: 'host_id',
		modalTab: 'ports'
	},
	Binding: {
		tabId: 'hosts',
		parentType: 'Host',
		parentIdField: 'host_id',
		modalTab: 'services',
		displayComponent: BindingDisplay
	},
	Subnet: { tabId: 'subnets', modalName: 'subnet-editor', displayComponent: SubnetDisplay },
	Daemon: { tabId: 'daemons', modalName: 'daemon-editor', displayComponent: DaemonDisplay },
	DaemonApiKey: {
		tabId: 'daemon-api-keys',
		modalName: 'daemon-api-key',
		displayComponent: DaemonApiKeyDisplay
	},
	// No modal opens a dependency by URL.
	Dependency: { tabId: 'dependencies', displayComponent: DependencyDisplay },
	Site: { tabId: 'sites', modalName: 'site-editor', displayComponent: SiteDisplay },
	Credential: {
		tabId: 'credentials',
		modalName: 'credential-editor',
		displayComponent: CredentialDisplay
	},
	Discovery: {
		tabId: 'discovery-scans',
		modalName: 'discovery-editor',
		displayComponent: DiscoveryDisplay,
		forEntity: (data) =>
			(data.run_type as { type?: string } | undefined)?.type === 'Historical'
				? HISTORICAL_DISCOVERY
				: undefined,
		variants: [HISTORICAL_DISCOVERY]
	},
	Tag: { tabId: 'tags', modalName: 'tag-editor', displayComponent: TagDisplay },
	TagGroup: {
		tabId: 'tag-groups',
		modalName: 'tag-group-editor',
		displayComponent: TagGroupDisplay
	},
	// Shares are edited in SharesModal, opened from the topology tab.
	Share: { tabId: 'topology' },
	// No modal opens a topology by URL; it shows in its tab.
	Topology: { tabId: 'topology', displayComponent: TopologyDisplay },
	Snapshot: { tabId: 'topology' },
	User: {
		tabId: 'users',
		modalName: 'user-editor',
		createModalName: 'invite-user',
		displayComponent: UserDisplay
	},
	UserApiKey: {
		tabId: 'api-keys',
		modalName: 'user-api-key',
		displayComponent: UserApiKeyDisplay
	},
	// The setup modal opens one server: its install stages, command and confirmation.
	Server: { tabId: 'servers', modalName: 'server-setup', displayComponent: ServerDisplay },
	Organization: null,
	Invite: null
};

/** Every modal that opens one entity: the modals arrow-key navigation steps between. */
export const entityModalNames: ReadonlySet<string> = new Set(
	Object.values(entityUIConfig)
		.flatMap((config) => (config ? [config, ...(config.variants ?? [])] : []))
		.flatMap((config) => (config.modalName ? [config.modalName] : []))
);

/** The tab whose page opens this modal: an entity's editor, or the modal its create button opens. */
export function modalTabId(modalName: string): string | undefined {
	return Object.values(entityUIConfig)
		.flatMap((config) => (config ? [config, ...(config.variants ?? [])] : []))
		.find((config) => config.modalName === modalName || config.createModalName === modalName)
		?.tabId;
}

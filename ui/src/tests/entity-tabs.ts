import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'svelte/compiler';
import type { components } from '#lib/api/schema';
import { getFieldKey, type FieldConfig } from '#lib/shared/components/data/types.ts';
import type { ServerQuery } from '#lib/shared/components/data/controls/listQuery.ts';

/**
 * What the entity-tab tests share: the committed OpenAPI spec, the tabs that render
 * `<DataControls>`, the columns each one renders, and the schemas its rows come from.
 *
 * Each tab builds its columns with the one function its sibling `<Tab>.columns.ts` exports. The
 * tests call that function, so they see the columns the tab renders, registry fields and omit
 * list included, and no test restates a tab's columns.
 */

export const UI = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const FEATURES = path.join(UI, 'src/lib/features');

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type SchemaNode = any;
export const OPENAPI: SchemaNode = JSON.parse(
	fs.readFileSync(path.join(UI, 'static/openapi.json'), 'utf-8')
);
export const SCHEMAS: Record<string, SchemaNode> = OPENAPI.components.schemas;

type Schemas = components['schemas'];
type SchemaName = keyof Schemas;
/** Every field of a schema, optional ones included. */
type FieldOf<S extends SchemaName> = keyof Required<Schemas[S]>;

/** A field with no column, and why. */
export interface Excluded<Reason extends string = string> {
	excluded: Reason;
}

/** A field with no column. The reason has to meet the bar in `entity-column-coverage.test.ts`. */
export function excluded<const Reason extends string>(reason: Reason): Excluded<Reason> {
	return { excluded: reason };
}

/** Per field: the key of the column that shows it, or why no column does. */
export type FieldDecision = string | Excluded;

/** One decision for every field of `S`. A missing field fails to compile. */
type FieldDecisions<S extends SchemaName> = { [K in FieldOf<S>]-?: FieldDecision };

/**
 * Turns into `never` (so fails to compile) a decision for a field `S` does not have, and an
 * empty column key or reason.
 */
type Checked<S extends SchemaName, D> = {
	[K in keyof D]: K extends FieldOf<S> ? (D[K] extends '' | Excluded<''> ? never : D[K]) : never;
};

export interface SchemaCoverage {
	schema: SchemaName;
	/** Field → the key of the column that shows it, or why no column does. */
	fields: Record<string, FieldDecision>;
}

/**
 * Where every field of one schema is shown. Checked by `npm run check`: a field added to the
 * schema with no decision, a decision for a field the schema no longer has, and an empty reason
 * each fail to compile. The test checks what types cannot: that each column key is one the tab
 * declares.
 */
function decide<S extends SchemaName, const D extends FieldDecisions<S>>(
	schema: S,
	fields: D & Checked<S, D>
): SchemaCoverage {
	return { schema, fields };
}

export interface TabCoverage {
	schemas: SchemaCoverage[];
}

const ID = excluded('Internal identifier; the row itself is the entity');
const ORGANIZATION = excluded("Always the viewer's organization");

/** Bookkeeping on entities that keep version history; the tab lists the current version only. */
const HISTORY = {
	lineage_id: excluded('Links the versions of one entity; the tab lists the current version only'),
	valid_from: excluded('Start of this version; the tab lists the current version only'),
	valid_to: excluded(
		'End of a superseded version; always empty on the current version this tab lists'
	)
};

/** The discovery runs that first and last found an entity. */
const FOUND_BY = {
	first_discovery_id: 'first_found_by',
	last_discovery_id: 'last_found_by'
} as const;

/** Discovery fields on a scan configuration and on a run record alike. */
const DISCOVERY = {
	created_at: 'created_at',
	daemon_id: 'daemon_id',
	discovery_type: 'discovery_type',
	name: 'name',
	site_id: 'site_id',
	updated_at: 'updated_at',
	id: ID,
	// Decided with Maya, 2026-10-04.
	integration_targets: excluded(
		'Transient one-shot targeting, dropped after the next successful scan'
	)
} as const;

/**
 * Which schemas each tab's rows come from, and for every field the column that shows it or why
 * none does. Keyed by tab path relative to `src/lib/features`.
 */
export const COVERAGE: Record<string, TabCoverage> = {
	'vlans/components/VlanTab.svelte': {
		schemas: [
			decide('Vlan', {
				created_at: 'created_at',
				description: 'description',
				last_seen_at: 'last_seen_at',
				name: 'name',
				site_id: 'site_id',
				source: 'source',
				subnet_ids: 'subnet_ids',
				interface_ids: 'interface_ids',
				tags: 'tags',
				updated_at: 'updated_at',
				vlan_number: 'vlan_number',
				name_source: excluded(
					'Which source named the VLAN; it decides whether a scan may rename it, not what the list shows'
				),
				...FOUND_BY,
				id: ID,
				...HISTORY
			})
		]
	},
	'daemons/components/DaemonTab.svelte': {
		schemas: [
			decide('DaemonResponse', {
				created_at: 'created_at',
				host_id: 'host_id',
				interfaced_subnet_ids: 'interfaced_subnet_ids',
				last_seen: 'last_seen',
				mode: 'mode',
				name: 'name',
				site_id: 'site_id',
				os: 'os',
				tags: 'tags',
				updated_at: 'updated_at',
				url: 'url',
				version: 'version',
				user_id: 'maintainer',
				// Status renders one state per daemon, its server-derived `health`: Unsupported, then
				// Unreachable, then Restart needed, then Standby, then the version lifecycle.
				is_unreachable: 'status',
				standby: 'status',
				version_status: 'status',
				health: 'status',
				id: ID,
				// Decided with Maya, 2026-10-04.
				api_key_id: excluded("The daemon's key is not a meaningful entity of its own to users"),
				standby_cleared_at: excluded(
					'Internal: starts the grace window of the nightly inactivity check, and tells a daemon that only a restart wakes'
				),
				listen_port: excluded(
					'Set only behind a reverse proxy; the edit modal shows it, and the URL column shows where the server connects'
				),
				install_report: excluded(
					'Shown as install stages in the daemon setup wizard; a connected daemon reports through its status'
				)
			})
		]
	},
	'discovery/components/tabs/DiscoveryScheduledTab.svelte': {
		schemas: [
			decide('Discovery', {
				...DISCOVERY,
				force_full_scan: 'force_full_scan',
				run_type: 'run_type',
				scan_count: 'scan_count',
				tags: 'tags',
				next_run_is_full_scan: excluded(
					"Shown in the scan editor's Scan Info, and a running full scan says so in the progress cell"
				)
			})
		]
	},
	'discovery/components/tabs/DiscoveryHistoryTab.svelte': {
		schemas: [
			decide('Discovery', {
				...DISCOVERY,
				tags: 'tags',
				// The tab lists `historical: true` rows only (`useDiscoveryHistoryQuery`).
				run_type: excluded(
					'Always Historical here; its results render as Status, Started, Finished, Duration and Warnings'
				),
				// The server writes run records in `dispatch.rs` and `cleanup.rs` with these at their
				// defaults, and the create and update routes refuse Historical payloads.
				scan_count: excluded('Always 0 on run records; the count lives on the scheduled scan'),
				force_full_scan: excluded(
					'Always false on run records; the flag lives on the scheduled scan'
				),
				// Whether the run itself was full is the Scan Mode column.
				next_run_is_full_scan: excluded('Always false on run records; a run has no next run')
			})
		]
	},
	'daemon_api_keys/components/ApiKeyTab.svelte': {
		schemas: [
			decide('DaemonApiKey', {
				created_at: 'created_at',
				expires_at: 'expires_at',
				is_enabled: 'is_enabled',
				last_used: 'last_used',
				name: 'name',
				site_id: 'site_id',
				tags: 'tags',
				updated_at: 'updated_at',
				id: ID,
				key: excluded('Secret'),
				daemon_id: excluded(
					'Always empty: the tab lists only keys not bound to a daemon (`daemon_id == null`)'
				)
			})
		]
	},
	'tags/components/TagTab.svelte': {
		schemas: [
			decide('Tag', {
				color: 'color',
				created_at: 'created_at',
				description: 'description',
				tag_group_id: 'tag_group',
				position: 'tag_group',
				icon: 'icon',
				name: 'name',
				updated_at: 'updated_at',
				id: ID,
				organization_id: ORGANIZATION,
				source: excluded('Whether Scanopy seeded the tag; only the Setup list reads it'),
				...HISTORY
			})
		]
	},
	'tags/components/TagGroupTab.svelte': {
		schemas: [
			decide('TagGroup', {
				name: 'name',
				description: 'description',
				group_type: 'group_type',
				entity_types: 'entity_types',
				ordered: 'ordered',
				scope_computed: excluded(
					"Read-only flag behind the editor's locked scope; the Applies To column shows the list"
				),
				tag_order_fixed: excluded(
					"Read-only flag behind the editor's locked tag order; the Tag order column shows the order"
				),
				created_at: 'created_at',
				updated_at: 'updated_at',
				id: ID,
				organization_id: ORGANIZATION
			})
		]
	},
	'sites/components/SitesTab.svelte': {
		schemas: [
			decide('Site', {
				created_at: 'created_at',
				credential_ids: 'credentials',
				effective_stale_after_hours: 'effective_stale_after_hours',
				name: 'name',
				tags: 'tags',
				updated_at: 'updated_at',
				// Stale after marks the value "(default)" when no override is set.
				stale_after_hours: 'effective_stale_after_hours',
				id: ID,
				organization_id: ORGANIZATION
			})
		]
	},
	'users/components/UserTab.svelte': {
		schemas: [
			decide('User', {
				created_at: 'created_at',
				email: 'email',
				email_verified: 'email_verified',
				site_ids: 'site_ids',
				oidc_linked_at: 'oidc_linked_at',
				oidc_provider: 'oidc_provider',
				permissions: 'permissions',
				updated_at: 'updated_at',
				// Auth method names the provider and/or password sign-in.
				has_password: 'oidc_provider',
				id: ID,
				organization_id: ORGANIZATION,
				// Decided with Maya, 2026-10-04.
				display_settings: excluded("The user's own display preferences, not an account fact"),
				email_settings: excluded("The user's own email preferences, not an account fact"),
				terms_acceptance_required: excluded(
					"Set only on the signed-in user's own record, false in every list"
				),
				email_verification_required: excluded(
					"Set only on the signed-in user's own record, false in every list"
				)
			}),
			decide('Invite', {
				created_at: 'created_at',
				created_by: 'invited_by',
				expires_at: 'expires_at',
				site_ids: 'site_ids',
				permissions: 'permissions',
				send_to: 'email',
				updated_at: 'updated_at',
				url: 'invite_url',
				id: ID,
				organization_id: ORGANIZATION
			})
		]
	},
	'user_api_keys/components/UserApiKeyTab.svelte': {
		schemas: [
			decide('UserApiKey', {
				created_at: 'created_at',
				expires_at: 'expires_at',
				is_enabled: 'is_enabled',
				key_type: 'key_type',
				last_used: 'last_used',
				name: 'name',
				site_ids: 'site_ids',
				permissions: 'permissions',
				tags: 'tags',
				updated_at: 'updated_at',
				id: ID,
				organization_id: ORGANIZATION,
				key: excluded('Secret'),
				user_id: excluded("Always the viewer: the list handler filters to the caller's own keys")
			})
		]
	},
	'hosts/components/HostTab.svelte': {
		schemas: [
			// The response the tab lists, not the stored `Host`: they differ, and a field only the
			// stored type has never reaches the table (the discovery ids once didn't).
			decide('HostResponse', {
				chassis_id: 'chassis_id',
				created_at: 'created_at',
				credential_assignments: 'credentials',
				description: 'description',
				device_type: 'device_type',
				// The Device type tag's hover text.
				device_type_source: 'device_type',
				dismissed_at: excluded(
					'A dismissed host is left out of the list, so every listed row has none'
				),
				reported_by_host_ids: excluded('Shown in the resolve modal, not as a column'),
				found_by_discovery_id: excluded('Shown in the resolve modal, not as a column'),
				firmware_revision: 'firmware_revision',
				hidden: excluded(
					'Always false, kept for older daemons; the Visibility tag group hides a host'
				),
				hostname: 'hostname',
				last_seen_at: 'last_seen_at',
				management_url: 'management_url',
				manufacturer: 'manufacturer',
				model: 'model',
				name: 'name',
				site_id: 'site_id',
				os: 'os_family',
				serial_number: 'serial_number',
				asset_tag: 'asset_tag',
				software_revision: 'software_revision',
				source: 'source',
				sys_contact: 'sys_contact',
				sys_descr: 'sys_descr',
				sys_location: 'sys_location',
				sys_name: 'sys_name',
				sys_object_id: 'sys_object_id',
				tags: 'tags',
				updated_at: 'updated_at',
				virtualization_interface_id: 'presented_by',
				virtualization_service_id: 'virtualized_by',
				// Where the host sits in its virtualization tree: how Virtualized By groups.
				virtualization_parent_host_id: 'virtualized_by',
				virtualization_root_host_id: 'virtualized_by',
				virtualization_depth: 'virtualized_by',
				network_tier_tag_id: 'network_tier_tag_id',
				upstream_host_id: 'upstream_host_id',
				root_bridge_host_id: 'root_bridge_host_id',
				...FOUND_BY,
				// Each source is explained in its value's tooltip (`getSource`, or `OsTag` for OS).
				chassis_id_source: 'chassis_id',
				firmware_revision_source: 'firmware_revision',
				hostname_source: 'hostname',
				management_url_source: 'management_url',
				manufacturer_source: 'manufacturer',
				model_source: 'model',
				name_source: 'name',
				os_source: 'os_family',
				serial_number_source: 'serial_number',
				asset_tag_source: 'asset_tag',
				software_revision_source: 'software_revision',
				sys_contact_source: 'sys_contact',
				sys_descr_source: 'sys_descr',
				sys_location_source: 'sys_location',
				sys_name_source: 'sys_name',
				sys_object_id_source: 'sys_object_id',
				// Name renders `display_name`, the winning rung of the ladder; every other rung is
				// its own column (Hostname, sysName, Chassis ID, IP Addresses), and the rung picks
				// whether Name's tooltip explains its source.
				display_name: 'name',
				display_name_rung: 'name',
				name_ladder: 'name',
				// The children the response nests, each its own column.
				interfaces: 'interfaces',
				ip_addresses: 'interface_ip',
				ports: 'ports',
				services: 'services',
				id: ID,
				// Decided with Maya, 2026-10-04.
				virtualization_metadata: excluded(
					"Nested provider details of a guest; they don't read as one column value"
				)
			})
		]
	},
	'subnets/components/SubnetTab.svelte': {
		schemas: [
			decide('Subnet', {
				cidr: 'cidr',
				created_at: 'created_at',
				description: 'description',
				last_seen_at: 'last_seen_at',
				name: 'name',
				site_id: 'site_id',
				source: 'source',
				subnet_type: 'subnet_type',
				tags: 'tags',
				updated_at: 'updated_at',
				virtualization_service_id: 'managed_by',
				vlan_ids: 'vlan_ids',
				// CIDR renders an assumed range as the "Range assumed" chip.
				cidr_source: 'cidr',
				name_source: excluded(
					'Which source named the subnet; it decides whether a scan may rename it, not what the list shows'
				),
				subnet_type_source: excluded(
					'Which source typed the subnet; it decides whether a scan may retype it, not what the list shows'
				),
				...FOUND_BY,
				id: ID,
				...HISTORY
			})
		]
	},
	'services/components/ServiceTab.svelte': {
		schemas: [
			decide('Service', {
				bindings: 'port_bindings',
				created_at: 'created_at',
				host_id: 'host',
				last_seen_at: 'last_seen_at',
				name: 'name',
				site_id: 'site_id',
				position: 'position',
				service_definition: 'service_definition',
				detected_definition: 'detected_definition',
				source: 'source',
				tags: 'tags',
				updated_at: 'updated_at',
				virtualization_service_id: 'containerized_by',
				...FOUND_BY,
				id: ID,
				...HISTORY,
				// Decided with Maya, 2026-10-04.
				virtualization_metadata: excluded(
					"Nested runtime details of a container; they don't read as one column value"
				)
			})
		]
	},
	'credentials/components/CredentialsTab.svelte': {
		schemas: [
			decide('Credential', {
				assigned_site_ids: 'assignments',
				created_at: 'created_at',
				credential_type: 'credential_type',
				daemon_os: 'daemon_os',
				description: 'description',
				host_assignments: 'assignments',
				name: 'name',
				tags: 'tags',
				updated_at: 'updated_at',
				id: ID,
				organization_id: ORGANIZATION,
				is_default: excluded(
					"A default's description says what it is, and its row has no delete action"
				),
				source: excluded('Whether Scanopy seeded the credential; only the Setup list reads it'),
				// A login's Assignments cell lists the credentials that sign in with it.
				used_by: 'assignments',
				login_credential_id: excluded(
					'The login a credential runs over; its form shows it, and the login counts its users'
				)
			})
		]
	},
	'issues/components/IssuesTable.svelte': {
		schemas: [
			decide('IssueEntry', {
				// The Issue column shows the item: its title, the entities it names, its sentence and
				// its fix.
				item: 'type',
				site_ids: 'site_ids',
				key: excluded("The Issue's identity across loads; the row itself is the Issue"),
				deadline: 'deadline',
				fix_target: excluded("Where the Issue column's fix button leads"),
				title_params: excluded("Fills the Issue column's title"),
				sentence_parts: excluded("The Issue column's sentence"),
				subjects: excluded("The Issue column's chips")
			})
		]
	},
	'servers/ServersTab.svelte': {
		schemas: [
			decide('ServerSummary', {
				created_at: 'created_at',
				entitlement_expires_at: 'entitlement_expires_at',
				first_seen_at: 'first_seen_at',
				key_type: 'key_type',
				last_seen_at: 'last_seen_at',
				last_seen_ip: 'last_seen_ip',
				name: 'name',
				non_production: 'non_production',
				server_version: 'server_version',
				updated_at: 'updated_at',
				// Name falls back to the instance id on a server with no name.
				instance_id: 'name',
				// Status renders one state per server, its server-derived `health` (`ServerHealth::of`):
				// the install report before a check-in, confirmed running on an offline key, and the
				// slot order behind Over limit.
				health: 'status',
				install_report: 'status',
				confirmed_running: 'status',
				active_since: 'status',
				id: ID,
				organization_id: ORGANIZATION,
				install_settings: excluded(
					'Inputs `scanopy server install` reads; the Show install command action opens them'
				)
			})
		]
	}
};

/** A tab's source, by its path relative to `src/lib/features`. */
export function readTab(tab: string): string {
	return fs.readFileSync(path.join(FEATURES, tab), 'utf-8');
}

/** Every `.svelte` file under `src/lib/features` that renders `<DataControls`. */
export function dataControlsTabs(): string[] {
	return (fs.readdirSync(FEATURES, { recursive: true }) as string[])
		.filter((file) => file.endsWith('.svelte'))
		.filter((file) => readTab(file).includes('<DataControls'))
		.map((file) => file.split(path.sep).join('/'))
		.sort();
}

const COLUMN_MODULES = import.meta.glob<Record<string, unknown>>('#lib/features/**/*.columns.ts', {
	eager: true
});

/** The `<Tab>.columns.ts` modules, by the tab path relative to `src/lib/features`. */
export function columnModules(): Map<string, Record<string, unknown>> {
	return new Map(
		Object.entries(COLUMN_MODULES).map(([file, module]) => [
			file
				.slice(file.indexOf('lib/features/') + 'lib/features/'.length)
				.replace(/\.columns\.ts$/, '.svelte'),
			module
		])
	);
}

/**
 * Every member is a getter returning `[]`, so a builder runs with no rows loaded. Column
 * builders read their context lazily, inside `getValue` and `display`, or as lists at build time.
 */
const EMPTY_CONTEXT = new Proxy({}, { get: () => () => [] });

/**
 * The columns a tab renders, built by the one function its sibling `<Tab>.columns.ts` exports,
 * exactly as the tab builds them.
 */
export function tabColumns(tab: string): FieldConfig<unknown>[] {
	const module = columnModules().get(tab);
	if (!module) {
		throw new Error(
			`${tab} has no sibling ${tab.replace(/\.svelte$/, '.columns.ts')}. Move the tab's ` +
				`column definition into one, exporting a single function that returns it.`
		);
	}
	const builders = Object.values(module).filter((value) => typeof value === 'function');
	if (builders.length !== 1) {
		throw new Error(
			`${tab.replace(/\.svelte$/, '.columns.ts')} exports ${builders.length} functions; export ` +
				`exactly one, the builder of the tab's columns.`
		);
	}
	return (builders[0] as (ctx: unknown) => FieldConfig<unknown>[])(EMPTY_CONTEXT);
}

/** The column keys a tab renders, plus `tags` when it passes `getItemTags` to `DataControls`. */
export function columnKeys(tab: string): Set<string> {
	const keys = new Set(tabColumns(tab).map(getFieldKey));
	if (dataControlsProps(tab).has('getItemTags')) keys.add('tags');
	return keys;
}

/**
 * The props a tab passes to `<DataControls>`, from the Svelte compiler's parse of the tab. These
 * are template wiring, not values a test can call, so they are read from the syntax tree.
 */
function dataControlsAttributes(tab: string): SchemaNode[] {
	const elements: SchemaNode[] = [];
	const walk = (node: SchemaNode) => {
		if (!node || typeof node !== 'object') return;
		if (Array.isArray(node)) return node.forEach(walk);
		if (node.type === 'Component' && node.name === 'DataControls') elements.push(node);
		for (const value of Object.values(node)) walk(value);
	};
	walk(parse(readTab(tab), { modern: true }).fragment);
	if (elements.length !== 1) {
		throw new Error(`${tab}: expected one <DataControls> element, found ${elements.length}.`);
	}
	return elements[0].attributes.filter((attribute: SchemaNode) => attribute.type === 'Attribute');
}

export function dataControlsProps(tab: string): Set<string> {
	return new Set(dataControlsAttributes(tab).map((attribute: SchemaNode) => attribute.name));
}

/**
 * What the server applies from the query a tab's list sends: every part, less those its
 * `serverQuery` literal turns off. The same rule `DataControls` applies, read from the template.
 */
export function dataControlsServerQuery(tab: string): ServerQuery {
	const attributes = dataControlsAttributes(tab);
	const server: ServerQuery = { tags: true, stale: true, search: true };
	const literal = attributes.find((attribute: SchemaNode) => attribute.name === 'serverQuery')
		?.value?.expression;
	for (const property of literal?.properties ?? []) {
		const key = property.key?.name as keyof ServerQuery;
		if (key in server && property.value?.value === false) server[key] = false;
	}
	return server;
}

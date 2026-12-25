import { writable, get } from 'svelte/store';
import type { components } from '#lib/api/schema';
import serviceDefinitionsJson from '#lib/data/service-definitions.json';
import subnetTypesJson from '#lib/data/subnet-types.json';
import subnetCreatePurposesJson from '#lib/data/subnet-create-purposes.json';
import useCasesJson from '#lib/data/use-cases.json';
import signupIntentsJson from '#lib/data/signup-intents.json';
import edgeTypesJson from '#lib/data/edge-types.json';
import dependencyTypesJson from '#lib/data/dependency-types.json';
import entitiesJson from '#lib/data/entities.json';
import productAreasJson from '#lib/data/product-areas.json';
import fieldGroupsJson from '#lib/data/field-groups.json';
import entitySourcesJson from '#lib/data/entity-sources.json';
import portsJson from '#lib/data/ports.json';
import discoveryTypesJson from '#lib/data/discovery-types.json';
import discoveryPhasesJson from '#lib/data/discovery-phases.json';
import discoveryTerminalReasonsJson from '#lib/data/discovery-terminal-reasons.json';
import billingPlansJson from '#lib/data/billing-plans-all.json';
import planStatusesJson from '#lib/data/plan-statuses.json';
import emailCategoriesJson from '#lib/data/email-categories.json';
import featuresJson from '#lib/data/features.json';
import permissionsJson from '#lib/data/permissions.json';
import apiKeyTypesJson from '#lib/data/api-key-types.json';
import resourcesJson from '#lib/data/resources.json';
import credentialTypesJson from '#lib/data/credential-types.json';
import credentialIntegrationsJson from '#lib/data/credential-integrations.json';
import conceptsJson from '#lib/data/concepts.json';
import containerTypesJson from '#lib/data/container-types.json';
import inspectorSectionsJson from '#lib/data/inspector-sections.json';
import viewsJson from '#lib/data/views.json';
import serviceCategoriesJson from '#lib/data/service-categories.json';
import attributeSourcesJson from '#lib/data/attribute-sources.json';
import clientProbesJson from '#lib/data/client-probes.json';
import matchConfidencesJson from '#lib/data/match-confidences.json';
import hostVirtualizationsJson from '#lib/data/host-virtualizations.json';
import serviceVirtualizationsJson from '#lib/data/service-virtualizations.json';
import discoveryProtocolsJson from '#lib/data/discovery-protocols.json';
import proxmoxGuestTypesJson from '#lib/data/proxmox-guest-types.json';
import containerNetworkTypesJson from '#lib/data/container-network-types.json';
import ifOperStatusesJson from '#lib/data/if-oper-statuses.json';
import interfaceTypesJson from '#lib/data/interface-types.json';
import guestStatesJson from '#lib/data/guest-states.json';
import daemonHealthsJson from '#lib/data/daemon-healths.json';
import serverHealthsJson from '#lib/data/server-healths.json';
import installStagesJson from '#lib/data/install-stages.json';
import installFailuresJson from '#lib/data/install-failures.json';
import networkProblemsJson from '#lib/data/network-problems.json';
import troubleshootingChecksJson from '#lib/data/troubleshooting-checks.json';
import licenseProblemsJson from '#lib/data/license-problems.json';
import daemonReachProblemsJson from '#lib/data/daemon-reach-problems.json';
import installPrerequisitesJson from '#lib/data/install-prerequisites.json';
import installPurposesJson from '#lib/data/install-purposes.json';
import runStatusesJson from '#lib/data/run-statuses.json';
import setupItemsJson from '#lib/data/setup-items.json';
import issueTypesJson from '#lib/data/issue-types.json';
import issueCategoriesJson from '#lib/data/issue-categories.json';
import issuePrioritiesJson from '#lib/data/issue-priorities.json';
import issueActionsJson from '#lib/data/issue-actions.json';
import issueDetailsJson from '#lib/data/issue-details.json';
import deviceTypesJson from '#lib/data/device-types.json';
import {
	createColorHelper,
	createIconComponent,
	createStyle,
	type ColorStyle
} from '../utils/styling';
import { logoIcon } from '../utils/logos';
import { metaName, metaDescription } from '#lib/i18n/metadata.ts';
import { joinList } from '#lib/i18n/list.ts';
import type { TagProps } from '#lib/shared/components/data/types.ts';

export type Color = components['schemas']['Color'];

// Base metadata types (not in OpenAPI schema — defined from static fixture shape)
export interface EntityMetadata {
	id: string;
	color: Color | null;
	icon: string | null;
}

export interface TypeMetadata extends EntityMetadata {
	name: string | null;
	description: string | null;
	category: string | null;
	metadata: unknown;
}

/**
 * The one form-field shape, generated from the backend `FieldDefinition`. Credential types and
 * discovery scan settings both build these, so both are rendered from the same declared
 * `field_type` — never inferred from a label, an id or a placeholder.
 */
export type FieldDefinition = components['schemas']['FieldDefinition'];
export type FieldType = components['schemas']['FieldType'];

export interface CredentialTypeMetadata {
	fields: FieldDefinition[];
	/** Where this credential type can apply. Union derived from the backend
	 *  `IntegrationTarget` scope discriminant, never hand-written. */
	targets?: components['schemas']['IntegrationTarget']['scope'][];
	/** Whether the user must provide config/fields (false ⇒ rendered as a toggle, not a form) */
	requires_config?: boolean;
	/** Single service instance per host ⇒ access methods at a target are mutually exclusive */
	single_endpoint_per_host?: boolean;
	/** Name of the associated ServiceDefinition (e.g. "SNMP", "Docker") */
	associated_service?: string;
	/** The integration this type is a transport of; keys `credentialIntegrations`. */
	integration?: components['schemas']['CredentialIntegration'];
	/** How this type connects, without its integration's discovery text (shown under an
	 *  integration row). Translated via `metaTransportNote`. */
	transport_note?: string;
	/** Which fields depend on the daemon's and the scanned host's OS, computed by the backend; the
	 *  form places each OS picker from it. */
	os_fields?: components['schemas']['CredentialOsFields'];
	/** The last daemon version (semver) that cannot receive this credential type. The
	 *  discovery credential picker compares the selected daemon's `version` against
	 *  this to disable too-new types (and to build the requirement tooltip). */
	last_unsupported_daemon_version?: string;
	/** Release maturity of this type's integration. Beta types render a "Beta" tag in the
	 *  picker but stay selectable. Union derived from the backend enum, never hand-written. */
	stability?: components['schemas']['Stability'];
	/** Whether the vendor publishes the API this type talks to. Undocumented types render an
	 *  "Unofficial API" tag but stay selectable. A separate axis from `stability`: an integration
	 *  can be fully validated and still ride an endpoint the vendor never published. */
	upstream_support?: components['schemas']['UpstreamSupport'];
	/** `Login` for an SSH login, which other credentials run over and which is never assigned;
	 *  `Dispatched` for everything else. */
	role?: components['schemas']['CredentialRole'];
	/** Whether a credential of this type names the login it runs over (`login_credential_id`). */
	requires_login?: boolean;
	/** The plan feature needed to create this type, or null when every plan can. The type picker
	 *  shows an upgrade badge when the organization's plan lacks it; existing credentials of the
	 *  type keep working on any plan. */
	required_feature?: FeatureId | null;
	/** Guide for this type's integration, root-relative and trailing-slashed
	 *  (`/docs/guides/integrations/snmp/`). Compose onto the docs origin with `docsUrl`. */
	docs_path?: string;
	/** The associated service's logo id (`logos.json`). */
	logo?: string | null;
}

export interface MetadataRegistry {
	service_definitions: TypeMetadata[];
	subnet_types: TypeMetadata[];
	subnet_create_purposes: TypeMetadata[];
	use_cases: TypeMetadata[];
	signup_intents: TypeMetadata[];
	edge_types: TypeMetadata[];
	dependency_types: TypeMetadata[];
	entities: TypeMetadata[];
	product_areas: TypeMetadata[];
	field_groups: TypeMetadata[];
	entity_sources: TypeMetadata[];
	ports: TypeMetadata[];
	discovery_types: TypeMetadata[];
	discovery_phases: TypeMetadata[];
	discovery_terminal_reasons: TypeMetadata[];
	billing_plans: TypeMetadata[];
	plan_statuses: TypeMetadata[];
	email_categories: TypeMetadata[];
	features: TypeMetadata[];
	permissions: TypeMetadata[];
	api_key_types: TypeMetadata[];
	resources: TypeMetadata[];
	concepts: EntityMetadata[];
	credential_types: TypeMetadata[];
	credential_integrations: TypeMetadata[];
	container_types: TypeMetadata[];
	inspector_sections: TypeMetadata[];
	views: TypeMetadata[];
	service_categories: TypeMetadata[];
	attribute_sources: TypeMetadata[];
	client_probes: TypeMetadata[];
	match_confidences: TypeMetadata[];
	host_virtualizations: TypeMetadata[];
	service_virtualizations: TypeMetadata[];
	discovery_protocols: TypeMetadata[];
	proxmox_guest_types: TypeMetadata[];
	container_network_types: TypeMetadata[];
	if_oper_statuses: TypeMetadata[];
	interface_types: TypeMetadata[];
	guest_states: TypeMetadata[];
	daemon_healths: TypeMetadata[];
	server_healths: TypeMetadata[];
	install_stages: TypeMetadata[];
	install_failures: TypeMetadata[];
	network_problems: TypeMetadata[];
	troubleshooting_checks: TypeMetadata[];
	license_problems: TypeMetadata[];
	daemon_reach_problems: TypeMetadata[];
	install_prerequisites: TypeMetadata[];
	install_purposes: TypeMetadata[];
	run_statuses: TypeMetadata[];
	setup_items: TypeMetadata[];
	issue_types: TypeMetadata[];
	issue_categories: TypeMetadata[];
	issue_priorities: TypeMetadata[];
	issue_actions: TypeMetadata[];
	issue_details: TypeMetadata[];
	device_types: TypeMetadata[];
}

// Utility type to add proper typing to the metadata field
export type TypedTypeMetadata<TMetadata> = Omit<TypeMetadata, 'metadata'> & {
	metadata: TMetadata;
};

/** Plan feature flags, derived from the generated plan fixture. */
export type BillingPlanFeatures = (typeof billingPlansJson)[number]['metadata']['features'];

export type FeatureId = keyof BillingPlanFeatures;

/** Feature IDs plus resource-based upgrade reasons */
export type UpgradeFeature = FeatureId | 'seats' | 'sites' | 'hosts' | 'plan_usage' | 'snapshots';

export interface BillingPlanMetadata {
	/** The name where the deployment is already clear: "Plus" for Self-Hosted Plus. */
	short_name: string;
	features: BillingPlanFeatures;
	/** The plan includes the topology view (all three map features). */
	includes_topology: boolean;
	is_commercial: boolean;
	is_stripe_managed: boolean;
	is_free: boolean;
	is_demo: boolean;
	is_enterprise: boolean;
	hosting: string;
	custom_price: string | null;
	incremental_features: string[];
	/** Discovery integrations the plan can create credentials for, itemized on the plan cards. */
	integrations: components['schemas']['CredentialIntegration'][];
	/** The integrations this plan adds over `previous_tier`. */
	incremental_integrations: components['schemas']['CredentialIntegration'][];
	previous_tier: string | null;
	/** How the plan is obtained: 'stripe' (in-app checkout), 'contact' (inquiry), 'none'. */
	purchase_flow: string;
	/** License tier minted for this plan; non-null only for licensed self-hosted plans. */
	license_plan: string | null;
	/** The app tabs a license-plan org opens on Scanopy Cloud; null opens the whole app. */
	license_home_tabs: components['schemas']['LicenseHomeTab'][] | null;
	/** The org scopes people to sites. False on a license plan on Scanopy Cloud, which has none. */
	has_sites: boolean;
	/** Production servers one online key covers; null is no cap. */
	included_instances: number | null;
	/** Servers started with SCANOPY_NON_PRODUCTION one online key covers; null is no cap. */
	included_non_production_instances: number | null;
	/** Days of free trial a new subscription to this plan starts with. */
	trial_days: number;
}

export interface HostVirtualizationMetadata {
	/** The Host `Virtualization` filter value a host of this type carries. */
	virtualization_state: components['schemas']['HostVirtualizationState'];
}

export interface ServicedDefinitionMetadata {
	can_be_added: boolean;
	/**
	 * The manager's `VirtualizationRole`, as its strum serialization. The backend sends it as a
	 * plain string in fixture metadata (the role is not an OpenAPI schema type), so these are the
	 * backend's strings verbatim: Hypervisor is 'vms', ContainerRuntime 'containers' and
	 * IdentityHost 'identities'.
	 */
	manages_virtualization: 'vms' | 'containers' | 'identities';
	/**
	 * Serde discriminant the manual-assignment UI must use when associating
	 * VMs/containers with this manager (e.g. 'Proxmox', 'VCenter', 'Podman').
	 * null for services that don't manage virtualization.
	 */
	virtualization_variant:
		| components['schemas']['HostVirtualization']['type']
		| components['schemas']['ServiceVirtualization']['type']
		| null;
	/** The logo id (`logos.json`), or null for the category glyph. */
	logo: string | null;
	/** Whether `probe_raw_socket_ports` being off would stop this service being detected — it drops
	 *  9100-9107 from the scan entirely, so it governs any definition referencing one, endpoint or
	 *  bare port alike. */
	gated_by_raw_socket_scanning: boolean;
	/** Whether this service is only ever matched by a port being open, with no protocol exchange
	 *  behind it. A middlebox that completes TCP handshakes can manufacture one of these, so on a
	 *  subnet reached through a router these need `trust_port_only_detections`. */
	connect_only: boolean;
	is_gateway: boolean;
	is_generic: boolean;
}

export interface PermissionsMetadata {
	/** Permission levels this user can assign to API keys (own level or below) */
	grantable_api_key_permissions: string[];
	/** Permission levels this user can assign to other users (Owners can grant all, Admins can grant Member/Viewer) */
	grantable_user_permissions: string[];
	/** A person holding this role reaches every site, whatever their site list says. */
	reaches_all_sites: boolean;
}

export interface ResourceMetadata {
	/** Grants on each site answer for this resource, rather than the organization role. */
	per_site: boolean;
	/** What each role can do here; empty for no access. A site-keyed row reads the site role the role maps to. */
	display_actions: Record<
		components['schemas']['UserOrgPermissions'],
		components['schemas']['DisplayAction'][]
	>;
	/** A lapsed org can still write this. */
	writable_when_lapsed: boolean;
	/** The deployments the resource exists on. */
	deployments: components['schemas']['DeploymentType'][];
}

export interface SubnetTypeMetadata {
	network_scan_discovery_eligible: boolean;
	is_for_containers: boolean;
	is_container_bridge: boolean;
	show_label: boolean;
	/**
	 * A category Scanopy fabricates rows in. Half a verdict — a user may pick the
	 * same category for a subnet they created, and that one is still theirs.
	 * Use `isUserManagedSubnet` rather than reading this directly.
	 */
	is_synthetic_category: boolean;
	/** Internet and Remote: every site is seeded with one, so users can't create another. */
	is_seeded_per_site: boolean;
}

/**
 * What a click on an edge highlights. An edge is one segment of a relation — a dependency's
 * chain, a host's addresses, a runtime's bridges — and a click either lights up the whole
 * relation (every segment sharing the edge's `relation_key`) or only the clicked segment.
 */
export type EdgeSelectionScope = { type: 'connected_nodes' } | { type: 'segment' };

export interface EdgeTypeMetadata {
	has_start_marker: boolean;
	has_end_marker: boolean;
	edge_style: 'Straight' | 'Smoothstep' | 'Bezier' | 'Simplebezier' | 'Step';
	is_dependency_edge: boolean;
	is_host_edge: boolean;
	is_physical_edge: boolean;
	selection_scope: EdgeSelectionScope;
	/** The entity the edge is, and the key on its data naming it (a dependency edge's
	 *  `dependency_id`). `null` for an edge drawn between entities without being one. */
	entity: { entity: components['schemas']['EntityDiscriminants']; key: string } | null;
	/** What an edge of this type is described by, read from its own data. */
	fields: components['schemas']['EntityField'][];
}

// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface DependencyTypeMetadata {}

export interface FeatureMetadata {
	is_coming_soon: boolean;
	/** Beta features carry a Beta tag that links to the beta program sign-up. */
	stability: components['schemas']['Stability'];
	minimum_plan: string | null;
	/** A credential type needs this feature; plan cards list the integration instead of it. */
	gates_integration: boolean;
	/** Plan cards and the comparison list this feature. */
	listed_on_plans: boolean;
	/** The format a diagram export writes; plan cards list these under one Exports line. */
	export_format: string | null;
	/** The feature a sub-feature extends; plan cards list it under that feature. */
	parent: string | null;
}

export interface PortTypeMetadata {
	is_management: boolean;
	is_dns: boolean;
	is_custom: boolean;
	can_be_added: boolean;
	number: number;
	protocol: 'Tcp' | 'Udp';
}

export interface DiscoveryTypeMetadata {
	is_legacy: boolean;
}

export interface EmailCategoryMetadata {
	/** The recipient can switch this category off in Settings → Email. */
	pausable: boolean;
	/** The cloud app still sends it to an org locked out by a self-hosted license plan. */
	sent_while_self_hosted_plan_locked: boolean;
}

export interface DiscoveryPhaseMetadata {
	/** A run ends in this phase: complete, failed or cancelled. */
	is_terminal: boolean;
}

/**
 * How a value that drives an Issue (a daemon's health, a scan's ending, a warning's code) reads on
 * the Issue, each overriding its type's own value. Absent where it doesn't override it, and on a
 * value that raises no Issue. The server reads the same (`IssueOverrides`).
 */
export interface IssueOverridesMetadata {
	issue_name?: string;
	issue_sentence?: string;
	issue_priority?: components['schemas']['IssuePriority'];
	/** An `IssueCategory` id. */
	issue_category?: string;
	issue_fix?: components['schemas']['IssueFix'];
}

export interface DiscoveryTerminalReasonMetadata extends IssueOverridesMetadata {
	/** The run stopped making progress rather than failing outright. */
	is_stall: boolean;
	/** The daemon's own log lines for the run say what happened. */
	explained_by_daemon_logs: boolean;
}

/** What `IssueDiscriminants` metadata carries. */
export interface IssueTypeMetadata {
	/** How urgent an Issue of this type is, unless the value that drives it says otherwise. */
	priority: components['schemas']['IssuePriority'];
	/** What clears an Issue of this type, unless the value that drives it names its own
	 *  (`IssueOverridesMetadata`). */
	fix: components['schemas']['IssueFix'];
	/** Whether the sweep emails an Issue of this type once it crosses its priority's threshold. */
	emails: boolean;
}

/** What `DaemonHealth` metadata carries: how the Issue the status raises reads. */
export type DaemonHealthMetadata = IssueOverridesMetadata;

export interface ContainerTypeMetadata {
	title_style: 'External' | 'Inline';
	is_subcontainer: boolean;
	is_collapsible: boolean;
	collapsed_by_default: boolean;
	has_border: boolean;
	fill_icon: boolean;
	padding: { top: number; left: number; bottom: number; right: number };
	collapsed_size: { width: number; height: number };
	/** The entity type a container of this type stands for, named by its `entity_id`; null for groupings. */
	entity_type: components['schemas']['EntityDiscriminants'] | null;
}

export const metadata = writable<MetadataRegistry>({
	service_definitions: serviceDefinitionsJson,
	subnet_types: subnetTypesJson,
	subnet_create_purposes: subnetCreatePurposesJson,
	use_cases: useCasesJson,
	signup_intents: signupIntentsJson,
	edge_types: edgeTypesJson,
	dependency_types: dependencyTypesJson,
	entities: entitiesJson,
	product_areas: productAreasJson,
	field_groups: fieldGroupsJson,
	entity_sources: entitySourcesJson,
	ports: portsJson,
	discovery_types: discoveryTypesJson,
	discovery_phases: discoveryPhasesJson,
	discovery_terminal_reasons: discoveryTerminalReasonsJson,
	billing_plans: billingPlansJson,
	plan_statuses: planStatusesJson,
	email_categories: emailCategoriesJson,
	features: featuresJson,
	permissions: permissionsJson,
	api_key_types: apiKeyTypesJson,
	resources: resourcesJson,
	concepts: conceptsJson,
	credential_types: credentialTypesJson,
	credential_integrations: credentialIntegrationsJson,
	container_types: containerTypesJson,
	inspector_sections: inspectorSectionsJson,
	views: viewsJson,
	service_categories: serviceCategoriesJson,
	attribute_sources: attributeSourcesJson,
	client_probes: clientProbesJson,
	match_confidences: matchConfidencesJson,
	host_virtualizations: hostVirtualizationsJson,
	service_virtualizations: serviceVirtualizationsJson,
	discovery_protocols: discoveryProtocolsJson,
	proxmox_guest_types: proxmoxGuestTypesJson,
	container_network_types: containerNetworkTypesJson,
	if_oper_statuses: ifOperStatusesJson,
	interface_types: interfaceTypesJson,
	guest_states: guestStatesJson,
	daemon_healths: daemonHealthsJson,
	server_healths: serverHealthsJson,
	install_stages: installStagesJson,
	install_failures: installFailuresJson,
	troubleshooting_checks: troubleshootingChecksJson,
	license_problems: licenseProblemsJson,
	network_problems: networkProblemsJson,
	daemon_reach_problems: daemonReachProblemsJson,
	install_prerequisites: installPrerequisitesJson,
	install_purposes: installPurposesJson,
	run_statuses: runStatusesJson,
	setup_items: setupItemsJson,
	issue_types: issueTypesJson,
	issue_categories: issueCategoriesJson,
	issue_priorities: issuePrioritiesJson,
	issue_actions: issueActionsJson,
	issue_details: issueDetailsJson,
	device_types: deviceTypesJson
} as unknown as MetadataRegistry);

// Shared color helper functions that work for both TypeMetadata and EntityMetadata
function createSharedHelpers<T extends keyof MetadataRegistry>(category: T) {
	return {
		getColorString: (id: string | null): Color => {
			const $registry = get(metadata);
			const item = $registry?.[category]?.find((i: EntityMetadata) => i.id === id);
			return item?.color || 'Gray';
		},

		getColorHelper: (id: string | null): ColorStyle => {
			const $registry = get(metadata);
			const item = $registry?.[category]?.find((i: EntityMetadata) => i.id === id);
			const baseColor = item?.color || null;
			return createColorHelper(baseColor);
		},

		getIcon: (id: string | null) => {
			const $registry = get(metadata);
			return (
				($registry?.[category] as EntityMetadata[])?.find((item) => item.id === id)?.icon ||
				'HelpCircle'
			);
		},

		getIconComponent: (id: string | null) => {
			const $registry = get(metadata);
			const item = ($registry?.[category] as EntityMetadata[])?.find((item) => item.id === id);
			const iconName = item?.icon || null;
			return createIconComponent(iconName);
		},

		getStyle: (id: string | null) => {
			const $registry = get(metadata);
			const item = ($registry?.[category] as EntityMetadata[])?.find((item) => item.id === id);
			const color = item?.color || null;
			const icon = item?.icon || null;
			return createStyle(color, icon);
		}
	};
}

// Type helpers to constrain generic types
type TypeMetadataKeys = {
	[K in keyof MetadataRegistry]: MetadataRegistry[K][number] extends TypeMetadata ? K : never;
}[keyof MetadataRegistry];

type EntityMetadataKeys = {
	[K in keyof MetadataRegistry]: MetadataRegistry[K][number] extends EntityMetadata ? K : never;
}[keyof MetadataRegistry];

/** The logo id an entry names in `metadata.logo`, which its icon falls back from. */
function metadataLogo(meta: unknown): string | null {
	return meta && typeof meta === 'object' && 'logo' in meta && typeof meta.logo === 'string'
		? meta.logo
		: null;
}

// Full TypeMetadata helpers (includes color methods + other methods)
function createTypeMetadataHelpers<T extends TypeMetadataKeys, M = unknown>(category: T) {
	const sharedHelpers = createSharedHelpers(category);

	const helpers = {
		...sharedHelpers,

		getIconComponent: (id: string | null) => {
			const $registry = get(metadata);
			const item = ($registry?.[category] as TypeMetadata[])?.find((item) => item.id === id);
			return logoIcon(metadataLogo(item?.metadata), createIconComponent(item?.icon || null));
		},

		getItems: (): TypedTypeMetadata<M>[] => {
			const $registry = get(metadata);
			return $registry?.[category] as TypedTypeMetadata<M>[];
		},

		getItem: (id: string | null): TypedTypeMetadata<M> | null => {
			const $registry = get(metadata);
			return (
				(($registry?.[category] as TypedTypeMetadata<M>[])?.find((item) => item.id === id) as
					TypedTypeMetadata<M> | undefined) || null
			);
		},

		getName: (id: string | null) => {
			const $registry = get(metadata);
			const fallback =
				($registry?.[category] as TypeMetadata[])?.find((item) => item.id === id)?.name || id || '';
			return metaName(category, id, fallback);
		},

		getDescription: (id: string | null) => {
			const $registry = get(metadata);
			const fallback =
				($registry?.[category] as TypeMetadata[])?.find((item) => item.id === id)?.description ||
				'';
			return metaDescription(category, id, fallback);
		},

		/** A tag for this value: its name and colour, with its description as the tooltip. */
		getTag: (id: string | null): TagProps & { label: string } => {
			const description = helpers.getDescription(id);
			return {
				label: helpers.getName(id),
				color: helpers.getColorHelper(id).color,
				title: description || undefined
			};
		},

		getCategory: (id: string | null) => {
			const $registry = get(metadata);
			return (
				($registry?.[category] as TypeMetadata[])?.find((item) => item.id === id)?.category || ''
			);
		},

		getMetadata: (id: string | null): M => {
			const $registry = get(metadata);
			return (
				(($registry?.[category] as TypeMetadata[])?.find((item) => item.id === id)?.metadata as
					M | undefined) || ({} as M)
			);
		}
	};

	return helpers;
}

// EntityMetadata helpers (only color methods)
function createEntityMetadataHelpers<T extends EntityMetadataKeys>(category: T) {
	const sharedHelpers = createSharedHelpers(category);

	const helpers = {
		getItems: () => {
			const $registry = get(metadata);
			return $registry?.[category] as EntityMetadata[];
		},

		getItem: (id: string | null) => {
			const $registry = get(metadata);
			return ($registry?.[category] as EntityMetadata[])?.find((item) => item.id === id) || null;
		},

		// Only include the shared color methods
		...sharedHelpers
	};

	return helpers;
}

// Create all the helpers with typed metadata
export const serviceDefinitions = createTypeMetadataHelpers<
	'service_definitions',
	ServicedDefinitionMetadata
>('service_definitions');
export const subnetTypes = createTypeMetadataHelpers<'subnet_types', SubnetTypeMetadata>(
	'subnet_types'
);
/** The create flow's first question: what the subnet is for. */
export const subnetCreatePurposes = createTypeMetadataHelpers<'subnet_create_purposes', object>(
	'subnet_create_purposes'
);
/** What `UseCase` metadata carries. */
export interface UseCaseMetadata {
	/** A sign-up can pick it. Orgs that stored one that isn't still show it. */
	offered: boolean;
}
/** The signup's first question: whose network the org documents. */
export const useCases = createTypeMetadataHelpers<'use_cases', UseCaseMetadata>('use_cases');
export interface SignupIntentMetadata {
	/** The credential categories (`credential-types.json` `category`) the daemon wizard lists first. */
	credential_categories: string[];
}
/** The signup's second question: what the org wants Scanopy to do. */
export const signupIntents = createTypeMetadataHelpers<'signup_intents', SignupIntentMetadata>(
	'signup_intents'
);
export const edgeTypes = createTypeMetadataHelpers<'edge_types', EdgeTypeMetadata>('edge_types');
export const dependencyTypes = createTypeMetadataHelpers<
	'dependency_types',
	DependencyTypeMetadata
>('dependency_types');
export interface EntityTypeMetadata {
	parent_taggable_entity?: string;
	/** The entity whose editor edits this one, for an entity with no editor of its own. */
	edited_through?: string;
	is_taggable?: boolean;
	/** Carries a status of its own, so the Status tag group never applies to it. */
	has_status?: boolean;
	entity_name_singular?: string;
	entity_name_plural?: string;
	/** What this entity type is described by; see `shared/entity-fields`. */
	fields: components['schemas']['EntityField'][];
	/** Fields that name one entity in text, tried in order. */
	display_fields: string[];
}
export const entities = createTypeMetadataHelpers<'entities', EntityTypeMetadata>('entities');
/** The parts of the product entities and features belong to, in display order: the sidebar's sections and the plan cards' headings. */
export const productAreas = createTypeMetadataHelpers<'product_areas', object>('product_areas');
/** Headings a field is listed under, in display order: the column menu's sections. */
export const fieldGroups = createTypeMetadataHelpers<'field_groups', object>('field_groups');
/** How an entity came to exist, keyed by `source.type`. */
export const entitySources = createTypeMetadataHelpers<'entity_sources', object>('entity_sources');
/**
 * Per-source labels, keyed by the source's variant. `Probe` and `Authored` are templates: read
 * them through `attributeSourceLabel`, not `getName`.
 */
export const attributeSources = createTypeMetadataHelpers<'attribute_sources', object>(
	'attribute_sources'
);
/** The probe names that fill `attributeSources`' `{probe}` slot. */
export const clientProbes = createTypeMetadataHelpers<'client_probes', object>('client_probes');
export const ports = createTypeMetadataHelpers<'ports', PortTypeMetadata>('ports');
/** How confidently discovery matched a service to its definition, keyed by `MatchConfidence`. */
export const matchConfidences = createTypeMetadataHelpers<'match_confidences', object>(
	'match_confidences'
);
export interface InspectorSectionMetadata {
	/** The entity type whose cards the section draws; null for the selection itself or counts. */
	shown_entity: components['schemas']['EntityDiscriminants'] | null;
}

/** Inspector section headings (name, description, icon, colour), keyed by `InspectorSection`. */
export const inspectorSections = createTypeMetadataHelpers<
	'inspector_sections',
	InspectorSectionMetadata
>('inspector_sections');
/** The hypervisor platform a guest runs on, keyed by `virtualization_metadata.type`. */
export const hostVirtualizations = createTypeMetadataHelpers<
	'host_virtualizations',
	HostVirtualizationMetadata
>('host_virtualizations');
/** The container runtime a service runs in, keyed by a service's `virtualization_metadata.type`. */
export const serviceVirtualizations = createTypeMetadataHelpers<'service_virtualizations', object>(
	'service_virtualizations'
);
/** The neighbor protocol that reported a physical link, keyed by `DiscoveryProtocol`. */
export const discoveryProtocols = createTypeMetadataHelpers<'discovery_protocols', object>(
	'discovery_protocols'
);
/** A Proxmox guest's type (VM or LXC container), keyed by `ProxmoxGuestType`. */
export const proxmoxGuestTypes = createTypeMetadataHelpers<'proxmox_guest_types', object>(
	'proxmox_guest_types'
);
/** A container host's LAN network driver (macvlan or ipvlan), keyed by `ContainerNetworkType`. */
export const containerNetworkTypes = createTypeMetadataHelpers<'container_network_types', object>(
	'container_network_types'
);
/** A port's ifOperStatus (label, colour, icon), keyed by `IfOperStatus`. */
export const ifOperStatuses = createTypeMetadataHelpers<'if_oper_statuses', object>(
	'if_oper_statuses'
);
/** The interface types a person can add to a host, keyed by `InterfaceType`. */
export interface InterfaceTypeMetadata {
	/** The IANAifType an interface of this type records. */
	if_type: number;
}
export const interfaceTypes = createTypeMetadataHelpers<'interface_types', InterfaceTypeMetadata>(
	'interface_types'
);
/** A container's or VM's run state at the last scan (label, colour, icon), keyed by `GuestState`. */
export const guestStates = createTypeMetadataHelpers<'guest_states', object>('guest_states');
/** A daemon's health, the most severe status that applies, keyed by `DaemonHealth`. Fixture order
 *  is severity order, most severe first. */
export const daemonHealths = createTypeMetadataHelpers<'daemon_healths', DaemonHealthMetadata>(
	'daemon_healths'
);
/** A licensed server's status, the most severe that applies, keyed by `ServerHealth`. Fixture
 *  order is severity order, most severe first. */
export const serverHealths = createTypeMetadataHelpers<'server_healths', IssueOverridesMetadata>(
	'server_healths'
);
export interface InstallStageMetadata {
	/** The targets that pass through the stage. */
	targets: components['schemas']['InstallTarget'][];
}
/** The stages an install passes through, in order, keyed by `InstallStage`. */
export const installStages = createTypeMetadataHelpers<'install_stages', InstallStageMetadata>(
	'install_stages'
);
export interface InstallFailureMetadata {
	/** The stage the failure stops. */
	stage: components['schemas']['InstallStage'];
	/** The docs section with the fix, for each install that can fail this way. */
	docs_urls: Partial<Record<components['schemas']['InstallTarget'], string>>;
	/** The command that saves the host's records for a bug report, for a failure that is a bug. */
	diagnose_commands: Partial<Record<components['schemas']['InstallTarget'], string>>;
	/** The failure is Scanopy's fault, so its fix is a bug report. */
	bug: boolean;
}
/** The coded causes that stop an install, keyed by `InstallFailure`'s type. */
export const installFailures = createTypeMetadataHelpers<
	'install_failures',
	InstallFailureMetadata
>('install_failures');
/** Why an install couldn't reach something, keyed by `NetworkProblem`: the fix an install view shows. */
export const networkProblems = createTypeMetadataHelpers<'network_problems'>('network_problems');
export interface TroubleshootingCheckMetadata {
	/** What the check is about. */
	target: components['schemas']['InstallTarget'];
	/** The daemon mode the check is for, or null when it fits both. */
	daemon_mode: components['schemas']['DaemonMode'] | null;
	steps: components['schemas']['CheckStep'][];
	/** A last remark on the check. */
	note: string | null;
	/** The errors the check can turn up, with their fixes. */
	errors: components['schemas']['CheckError'][];
}
/** The rows of the daemon and server troubleshooting checklists, keyed by `TroubleshootingCheck`. */
export const troubleshootingChecks = createTypeMetadataHelpers<
	'troubleshooting_checks',
	TroubleshootingCheckMetadata
>('troubleshooting_checks');
/** Why a self-hosted server has no working license, keyed by `LicenseProblem`. */
export const licenseProblems = createTypeMetadataHelpers<'license_problems'>('license_problems');
/** Why the server couldn't reach a daemon's URL, keyed by `DaemonReachProblem`. */
export const daemonReachProblems = createTypeMetadataHelpers<
	'daemon_reach_problems',
	{ is_proxy: boolean; is_proxy_certificate: boolean }
>('daemon_reach_problems');
/** What a setup command needs installed first, keyed by `InstallPrerequisite`. */
export const installPrerequisites = createTypeMetadataHelpers<
	'install_prerequisites',
	{ docs_url: string; docs_label: string }
>('install_prerequisites');
/** What a prerequisite is for in an install, keyed by `InstallPurpose`. */
export const installPurposes = createTypeMetadataHelpers<'install_purposes'>('install_purposes');

export interface RunStatusMetadata {
	/** A plan change clears the status: its tag carries the paid-plan crown and opens the plans. */
	upgrade: boolean;
}
/** How a scan configuration runs (the Scans table's run type tag), keyed by `RunStatus`. */
export const runStatuses = createTypeMetadataHelpers<'run_statuses', RunStatusMetadata>(
	'run_statuses'
);
export interface SetupItemMetadata {
	/** The user can dismiss an Open step, which reads as done for the whole org from then on. */
	dismissable: boolean;
	/** One of the first steps, without which Scanopy maps nothing. The sidebar's Setup entry
	 * stands out while one is Open. */
	first_step: boolean;
	/** The step asks about the user rather than the network. */
	question: boolean;
	/** The label of the button on the step's row, which the Setup digest's link reads too. */
	action_label: string;
}
/** The Setup list's step types (copy, icon), keyed by `SetupItemDiscriminants`. */
export const setupItems = createTypeMetadataHelpers<'setup_items', SetupItemMetadata>(
	'setup_items'
);
/** The Issue types (copy, icon, category, priority, fix), keyed by `IssueDiscriminants`. */
export const issueTypes = createTypeMetadataHelpers<'issue_types', IssueTypeMetadata>(
	'issue_types'
);
/** What an Issue's fix is about, in display order, keyed by `IssueCategory`. */
export const issueCategories = createTypeMetadataHelpers<'issue_categories', object>(
	'issue_categories'
);
/** How urgent an Issue is (name, color, icon), most urgent first, keyed by `IssuePriority`. */
export const issuePriorities = createTypeMetadataHelpers<'issue_priorities', object>(
	'issue_priorities'
);
/** What clears an Issue: each action's button label (name), keyed by `IssueAction`'s `type`. */
export const issueActions = createTypeMetadataHelpers<'issue_actions', object>('issue_actions');
/** The sentences that name one Issue's dates, counts and versions, keyed by `IssueDetail`. */
export const issueDetails = createTypeMetadataHelpers<'issue_details', object>('issue_details');
export const deviceTypes = createTypeMetadataHelpers<'device_types', object>('device_types');
export const discoveryTypes = createTypeMetadataHelpers<'discovery_types', DiscoveryTypeMetadata>(
	'discovery_types'
);
export const discoveryPhases = createTypeMetadataHelpers<
	'discovery_phases',
	DiscoveryPhaseMetadata
>('discovery_phases');
export const discoveryTerminalReasons = createTypeMetadataHelpers<
	'discovery_terminal_reasons',
	DiscoveryTerminalReasonMetadata
>('discovery_terminal_reasons');
export const billingPlans = createTypeMetadataHelpers<'billing_plans', BillingPlanMetadata>(
	'billing_plans'
);
export const planStatuses = createTypeMetadataHelpers<'plan_statuses', object>('plan_statuses');
export const emailCategories = createTypeMetadataHelpers<'email_categories', EmailCategoryMetadata>(
	'email_categories'
);
export const features = createTypeMetadataHelpers<'features', FeatureMetadata>('features');
export const apiKeyTypes = createTypeMetadataHelpers<'api_key_types', object>('api_key_types');
export const permissions = createTypeMetadataHelpers<'permissions', PermissionsMetadata>(
	'permissions'
);
/** What a role grants access to, with each role's level, keyed by `Resource`. */
export const resources = createTypeMetadataHelpers<'resources', ResourceMetadata>('resources');
export const concepts = createEntityMetadataHelpers('concepts');
export const credentialTypes = createTypeMetadataHelpers<
	'credential_types',
	CredentialTypeMetadata
>('credential_types');
export interface CredentialIntegrationMetadata {
	/** Guide for this integration, root-relative and trailing-slashed. */
	docs_path?: string;
	/** The integration's service (e.g. "UniFi Controller"). */
	associated_service?: string;
	/** The service's logo id (`logos.json`). */
	logo?: string | null;
	/** Whether a successful collection adds interfaces to the hosts it reaches. */
	reports_interfaces?: boolean;
}
export const credentialIntegrations = createTypeMetadataHelpers<
	'credential_integrations',
	CredentialIntegrationMetadata
>('credential_integrations');
/** The integrations that report interfaces, by translated name, as an "A, B, or C" list. */
export const interfaceIntegrationsList = () =>
	joinList(
		(credentialIntegrations.getItems() ?? [])
			.filter((i) => i.metadata.reports_interfaces)
			.map((i) => credentialIntegrations.getName(i.id)),
		'disjunction'
	);
export const containerTypes = createTypeMetadataHelpers<'container_types', ContainerTypeMetadata>(
	'container_types'
);
/** A topology view's metadata, as `TopologyView::metadata()` writes it into the views fixture. */
export interface ViewMetadata {
	/** Short token naming the view in export filenames. */
	slug: string;
	element_config: components['schemas']['ViewElementConfig'];
	edge_view_configs: Record<
		components['schemas']['EdgeTypeDiscriminants'],
		components['schemas']['EdgeViewConfig']
	>;
	inspector_config: components['schemas']['ViewInspectorConfig'];
	layout: components['schemas']['ViewLayoutConfig'];
}
export const views = createTypeMetadataHelpers<'views', Partial<ViewMetadata>>('views');

export interface ServiceCategoryMetadata {
	application_relevant_use_cases: string[];
}
export const serviceCategories = createTypeMetadataHelpers<
	'service_categories',
	ServiceCategoryMetadata
>('service_categories');

/**
 * Get service categories that are NOT application-relevant for the given use case.
 * Used by the infra service grouping rule and workloads container sorting.
 */
export function getIrrelevantServiceCategories(useCase: string): Set<string> {
	const categories = new Set<string>();
	for (const cat of serviceCategoriesJson) {
		const meta = cat.metadata as ServiceCategoryMetadata | null;
		if (meta && !meta.application_relevant_use_cases.includes(useCase)) {
			categories.add(cat.id);
		}
	}
	return categories;
}

/** Map service definition name → category */
const svcDefToCategoryMap = new Map<string, string>(
	serviceDefinitionsJson.map((d) => [d.id, d.category])
);

/** Get the service category for a service definition name */
export function getServiceDefinitionCategory(serviceDefinition: string): string | undefined {
	return svcDefToCategoryMap.get(serviceDefinition);
}

/**
 * Generic metadata item structure for static fixtures.
 * Looser than TypeMetadata to allow JSON imports without strict color types.
 */
interface StaticMetadataItem {
	id: string;
	name: string | null;
	description: string | null;
	category: string | null;
	icon: string | null;
	color: string | null;
	metadata: unknown;
}

/**
 * Create metadata helpers from a static metadata array.
 * Used for billing page to avoid runtime API calls by using static JSON fixtures.
 * `fixtureKey` namespaces the meta_* i18n lookups (e.g. 'billing_plans').
 */
export function createStaticHelpers<M>(fixtureKey: string, items: StaticMetadataItem[]) {
	const map = new Map(items.map((i) => [i.id, i]));
	return {
		/** Every id, in fixture order. */
		getIds: () => items.map((i) => i.id),
		getMetadata: (id: string | null): M => (map.get(id ?? '')?.metadata as M) ?? ({} as M),
		getName: (id: string | null) => metaName(fixtureKey, id, map.get(id ?? '')?.name ?? id ?? ''),
		getDescription: (id: string | null) =>
			metaDescription(fixtureKey, id, map.get(id ?? '')?.description ?? ''),
		getCategory: (id: string | null) => map.get(id ?? '')?.category ?? '',
		getIconComponent: (id: string | null) => {
			const item = map.get(id ?? '');
			return logoIcon(metadataLogo(item?.metadata), createIconComponent(item?.icon ?? null));
		},
		getColorHelper: (id: string | null) => {
			const item = map.get(id ?? '');
			// Cast to Color type - static fixtures may have string color values
			return createColorHelper((item?.color as Color) ?? null);
		}
	};
}

/**
 * The display name of `id` in any type-metadata fixture, chosen at runtime: the entity field
 * registry names the fixture that names an enum-valued field (`MetadataFixture`).
 */
export function metadataName(category: TypeMetadataKeys, id: string): string {
	const $registry = get(metadata);
	const fallback =
		($registry?.[category] as TypeMetadata[] | undefined)?.find((item) => item.id === id)?.name ||
		id;
	return metaName(category, id, fallback);
}

/**
 * `id` in any type-metadata fixture as the tag the UI draws for it everywhere else: its name,
 * colour and icon, with its description as the tooltip. Chosen at runtime as `metadataName` is.
 */
export function metadataTag(category: TypeMetadataKeys, id: string): TagProps & { label: string } {
	const helpers = createTypeMetadataHelpers(category);
	return { ...helpers.getTag(id), icon: helpers.getIconComponent(id) };
}

/** The colour of `id` in any type-metadata fixture, chosen at runtime as `metadataName` is. */
export function metadataColor(category: TypeMetadataKeys, id: string): Color {
	const $registry = get(metadata);
	const item = ($registry?.[category] as TypeMetadata[] | undefined)?.find((i) => i.id === id);
	return createColorHelper(item?.color || null).color;
}

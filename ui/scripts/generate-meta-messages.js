#!/usr/bin/env node

/**
 * Syncs backend-metadata fixture strings into messages/en.json as meta_* keys.
 *
 * This script:
 * 1. Reads the covered fixture files from ui/src/lib/data/
 * 2. Builds meta_<fixtureKey>_<id>_name / _description keys (plus field
 *    label/placeholder/helpText keys for field-definition fixtures) with the
 *    fixture strings as English values
 * 3. Reads the existing messages/en.json
 * 4. Replaces all meta_* keys with the freshly generated set (adds missing,
 *    updates changed, removes stale)
 * 5. Preserves manual translations and other keys
 * 6. Skips all of it when the covered fixtures, this script and en.json are unchanged since the
 *    last run (build-cache.js)
 *
 * The English fixture strings remain the runtime fallback; these keys are the
 * translated path (resolved dynamically in ui/src/lib/i18n/metadata.ts).
 *
 * Run via: make generate-fixtures
 */

import { readFileSync, existsSync } from 'fs';
import { join, dirname } from 'path';
import { fileURLToPath } from 'url';
import { cachedOutput, fingerprint } from './build-cache.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const UI_DIR = join(__dirname, '..');
const PROJECT_ROOT = join(UI_DIR, '..');

export const DATA_DIR = join(UI_DIR, 'src/lib/data');
export const MESSAGES_FILE = join(PROJECT_ROOT, 'messages/en.json');

/**
 * Covered fixture files and their fixture keys (used as the key namespace:
 * meta_<fixtureKey>_<id>_*). service-definitions/service-categories are
 * deliberately excluded (proper nouns).
 *
 * kind:
 * - 'typeMetadata': entries are {id, name, description, ...}, plus metadata.issue_name and
 *   metadata.issue_sentence where a value names the Issue it drives (as
 *   meta_<fixtureKey>_<id>_issueName and _issueSentence, when they differ from its name and
 *   description)
 * - 'fieldDefinitions': entries are flat field definitions {id, label, placeholder, help_text}
 * - 'credentialTypes': typeMetadata plus nested metadata.fields[] field definitions and
 *   metadata.transport_note (as meta_<fixtureKey>_<id>_transportNote)
 * - 'troubleshootingChecks': typeMetadata plus metadata.steps[] texts (_step_<type>),
 *   metadata.note (_note) and metadata.errors[] (_error_<type>_name, _cause and _fix)
 * - 'registryFields': only the entity field registry labels in metadata.fields[], as
 *   meta_<fixtureKey>_<id>_field_<fieldId>_label (names and descriptions of these fixtures are
 *   translated elsewhere)
 */
export const COVERED_FIXTURES = [
	{ file: 'credential-types.json', key: 'credential_types', kind: 'credentialTypes' },
	{ file: 'credential-integrations.json', key: 'credential_integrations', kind: 'typeMetadata' },
	// billing-plans.json is a strict subset of billing-plans-all.json; both resolve
	// through the billing_plans namespace.
	{ file: 'billing-plans-all.json', key: 'billing_plans', kind: 'typeMetadata' },
	{ file: 'features.json', key: 'features', kind: 'typeMetadata' },
	// The parts of the product entities and features belong to: sidebar sections, plan card headings.
	{ file: 'product-areas.json', key: 'product_areas', kind: 'typeMetadata' },
	{ file: 'discovery-types.json', key: 'discovery_types', kind: 'typeMetadata' },
	// Why a scan ended. The description is the sentence a customer reads on a failed or stalled
	// run and pastes into a support request, so it has to be translatable.
	{
		file: 'discovery-terminal-reasons.json',
		key: 'discovery_terminal_reasons',
		kind: 'typeMetadata'
	},
	{ file: 'dependency-types.json', key: 'dependency_types', kind: 'typeMetadata' },
	{ file: 'permissions.json', key: 'permissions', kind: 'typeMetadata' },
	{ file: 'api-key-types.json', key: 'api_key_types', kind: 'typeMetadata' },
	{ file: 'resources.json', key: 'resources', kind: 'typeMetadata' },
	{ file: 'scan-settings.json', key: 'scan_settings', kind: 'fieldDefinitions' },
	{ file: 'subnet-types.json', key: 'subnet_types', kind: 'typeMetadata' },
	{ file: 'subnet-create-purposes.json', key: 'subnet_create_purposes', kind: 'typeMetadata' },
	{ file: 'container-types.json', key: 'container_types', kind: 'typeMetadata' },
	{ file: 'container-rule-types.json', key: 'container_rule_types', kind: 'typeMetadata' },
	{ file: 'element-rule-types.json', key: 'element_rule_types', kind: 'typeMetadata' },
	{ file: 'element-sorts.json', key: 'element_sorts', kind: 'typeMetadata' },
	{ file: 'edge-colorings.json', key: 'edge_colorings', kind: 'typeMetadata' },
	{ file: 'link-speed-tiers.json', key: 'link_speed_tiers', kind: 'typeMetadata' },
	{ file: 'views.json', key: 'views', kind: 'typeMetadata' },
	{ file: 'inspector-sections.json', key: 'inspector_sections', kind: 'typeMetadata' },
	{ file: 'ports.json', key: 'ports', kind: 'typeMetadata' },
	{ file: 'cancel-reasons.json', key: 'cancel_reasons', kind: 'typeMetadata' },
	// The signup's two questions: whose network (`UseCase`) and what Scanopy should do.
	{ file: 'use-cases.json', key: 'use_cases', kind: 'typeMetadata' },
	{ file: 'signup-intents.json', key: 'signup_intents', kind: 'typeMetadata' },
	{ file: 'save-offers.json', key: 'save_offers', kind: 'typeMetadata' },
	{ file: 'plan-statuses.json', key: 'plan_statuses', kind: 'typeMetadata' },
	{ file: 'plan-limits.json', key: 'plan_limits', kind: 'typeMetadata' },
	// Provenance tiers. The `metadata.sources` list under each is data the UI looks values up in,
	// not copy — only the name and description are translated.
	{ file: 'attribute-methods.json', key: 'attribute_methods', kind: 'typeMetadata' },
	// Per-source labels. `Probe` and `Authored` carry a `{probe}` slot filled from the next file,
	// so their names compile to functions taking an inputs object (see `metaNameWith`).
	{ file: 'attribute-sources.json', key: 'attribute_sources', kind: 'typeMetadata' },
	{ file: 'client-probes.json', key: 'client_probes', kind: 'typeMetadata' },
	// How an entity came to exist, keyed by its `source.type`. The descriptions are operator-facing
	// explanations (the Inferred one is the notice on an inferred host), not internal notes.
	{ file: 'entity-sources.json', key: 'entity_sources', kind: 'typeMetadata' },
	// Headings a field is listed under in the column menu, keyed by `EntityField.group`.
	{ file: 'field-groups.json', key: 'field_groups', kind: 'typeMetadata' },
	// How confidently discovery matched a service to its definition, keyed by `MatchConfidence`.
	{ file: 'match-confidences.json', key: 'match_confidences', kind: 'typeMetadata' },
	// The hypervisor platform a guest runs on, keyed by `virtualization_metadata.type`.
	{ file: 'host-virtualizations.json', key: 'host_virtualizations', kind: 'typeMetadata' },
	// The container runtime a service runs in, keyed by a service's `virtualization_metadata.type`.
	{ file: 'service-virtualizations.json', key: 'service_virtualizations', kind: 'typeMetadata' },
	// The neighbor protocol that reported a physical link, keyed by `DiscoveryProtocol`.
	{ file: 'discovery-protocols.json', key: 'discovery_protocols', kind: 'typeMetadata' },
	// The interface types a person can add to a host, keyed by `InterfaceType`.
	{ file: 'interface-types.json', key: 'interface_types', kind: 'typeMetadata' },
	// A Proxmox guest's type (VM or LXC container), keyed by `ProxmoxGuestType`.
	{ file: 'proxmox-guest-types.json', key: 'proxmox_guest_types', kind: 'typeMetadata' },
	// A container host's LAN network driver (macvlan or ipvlan), keyed by `ContainerNetworkType`.
	{ file: 'container-network-types.json', key: 'container_network_types', kind: 'typeMetadata' },
	// A container's or VM's run state at the last scan, keyed by `GuestState`.
	{ file: 'guest-states.json', key: 'guest_states', kind: 'typeMetadata' },
	// A daemon's health, the most severe status that applies, keyed by `DaemonHealth`.
	{ file: 'daemon-healths.json', key: 'daemon_healths', kind: 'typeMetadata' },
	// How a scan configuration runs (the Scans table's run type tag), keyed by `RunStatus`.
	{ file: 'run-statuses.json', key: 'run_statuses', kind: 'typeMetadata' },
	// The Setup list's step types, keyed by `SetupItemDiscriminants`.
	{ file: 'setup-items.json', key: 'setup_items', kind: 'typeMetadata' },
	// The Issues list: each Issue type, keyed by `IssueDiscriminants`, its category and priority
	// (group headings, the Bell's color), and each action's button label (name) and fix sentence
	// (description), keyed by `IssueActionDiscriminants`.
	{ file: 'issue-types.json', key: 'issue_types', kind: 'typeMetadata' },
	{ file: 'issue-categories.json', key: 'issue_categories', kind: 'typeMetadata' },
	{ file: 'issue-priorities.json', key: 'issue_priorities', kind: 'typeMetadata' },
	{ file: 'issue-actions.json', key: 'issue_actions', kind: 'typeMetadata' },
	// The sentences that name one Issue's dates, counts and versions.
	{ file: 'issue-details.json', key: 'issue_details', kind: 'typeMetadata' },
	{ file: 'device-types.json', key: 'device_types', kind: 'typeMetadata' },
	// Scan warnings. Descriptions here are templates with `{named}` slots, unlike every other
	// entry above: the values are copied through verbatim, paraglide compiles them into functions
	// that take an inputs object, and `metaDescriptionWith` in src/lib/i18n/metadata.ts is what
	// calls them with one. The slot names come from the same `metadata.slots` the backend test
	// checks the template against.
	{ file: 'warning-codes.json', key: 'warning_codes', kind: 'typeMetadata' },
	// The rung each code's `category` names. Heading and sub-line for a section of the list.
	{ file: 'warning-remedies.json', key: 'warning_remedies', kind: 'typeMetadata' },
	{ file: 'snmp-walk-groups.json', key: 'snmp_walk_groups', kind: 'typeMetadata' },
	{ file: 'snmp-walk-causes.json', key: 'snmp_walk_causes', kind: 'typeMetadata' },
	{ file: 'claim-sources.json', key: 'claim_sources', kind: 'typeMetadata' },
	{ file: 'desktop-vms.json', key: 'desktop_vms', kind: 'typeMetadata' },
	// Keyed by the credential-query discriminant a warning carries, which credential-types.json
	// cannot resolve — it is keyed by CredentialType.
	{ file: 'discovery-integrations.json', key: 'discovery_integrations', kind: 'typeMetadata' },
	// The OS a credential's daemon runs, named in the credential form's picker and in the
	// CredentialDaemonOsMismatch warning. `example_file_path` is a path, not copy.
	{ file: 'os-families.json', key: 'os_families', kind: 'typeMetadata' },
	{
		file: 'malformed-neighbour-consequences.json',
		key: 'malformed_neighbour_consequences',
		kind: 'typeMetadata'
	},
	// The rows of the daemon and server troubleshooting checklists, keyed by `TroubleshootingCheck`.
	{
		file: 'troubleshooting-checks.json',
		key: 'troubleshooting_checks',
		kind: 'troubleshootingChecks'
	},
	// Why a self-hosted server has no working license, keyed by `LicenseProblem`.
	{ file: 'license-problems.json', key: 'license_problems', kind: 'typeMetadata' },
	{ file: 'entities.json', key: 'entities', kind: 'registryFields' },
	{ file: 'edge-types.json', key: 'edge_types', kind: 'registryFields' }
];

/**
 * @typedef {Object} FieldDefinitionJson
 * @property {string} id
 * @property {string} [label]
 * @property {string} [placeholder]
 * @property {string} [help_text]
 * @property {{ value: string, label: string }[]} [options]
 * @property {{ depends_on: string, value: string, placeholder: string }[] | null} [placeholder_by]
 */

/**
 * Build the meta_* keys for one field definition under the given prefix.
 * Mirrors the runtime lookup in ui/src/lib/i18n/metadata.ts.
 *
 * A dependent placeholder is keyed by the field it depends on as well as that field's value, so
 * two dependencies sharing a value (`daemon_os` and `target_os` both `Windows`) stay apart.
 *
 * @param {string} prefix
 * @param {FieldDefinitionJson} field
 * @returns {Record<string, string>}
 */
function fieldMessages(prefix, field) {
	/** @type {Record<string, string>} */
	const messages = {};
	if (field.label) messages[`${prefix}_${field.id}_label`] = field.label;
	if (field.placeholder) messages[`${prefix}_${field.id}_placeholder`] = field.placeholder;
	for (const dependent of field.placeholder_by ?? []) {
		if (dependent.placeholder) {
			messages[`${prefix}_${field.id}_placeholderBy_${dependent.depends_on}_${dependent.value}`] =
				dependent.placeholder;
		}
	}
	if (field.help_text) messages[`${prefix}_${field.id}_helpText`] = field.help_text;
	for (const option of field.options ?? []) {
		if (option.label) {
			messages[`${prefix}_${field.id}_option_${option.value}`] = option.label;
		}
	}
	return messages;
}

/**
 * Build the full meta_* message map from the covered fixture files.
 *
 * @param {string} [dataDir]
 * @returns {Record<string, string>}
 */
export function buildMetaMessages(dataDir = DATA_DIR) {
	/** @type {Record<string, string>} */
	const messages = {};
	for (const { file, key, kind } of COVERED_FIXTURES) {
		const items = JSON.parse(readFileSync(join(dataDir, file), 'utf-8'));
		for (const item of items) {
			const prefix = `meta_${key}_${item.id}`;
			if (kind === 'fieldDefinitions') {
				Object.assign(messages, fieldMessages(`meta_${key}`, item));
				continue;
			}
			if (kind === 'registryFields') {
				for (const field of item.metadata?.fields ?? []) {
					messages[`${prefix}_field_${field.id}_label`] = field.label;
				}
				continue;
			}
			if (item.name) messages[`${prefix}_name`] = item.name;
			if (item.description) messages[`${prefix}_description`] = item.description;
			// The name and sentence of the Issue a value drives (a daemon's health, a scan's ending, a
			// warning's code), when they differ from its own name and description, which the UI
			// falls back to.
			const issueName = item.metadata?.issue_name;
			if (issueName && issueName !== item.name) messages[`${prefix}_issueName`] = issueName;
			const issueSentence = item.metadata?.issue_sentence;
			if (issueSentence && issueSentence !== item.description) {
				messages[`${prefix}_issueSentence`] = issueSentence;
			}
			if (kind === 'troubleshootingChecks') {
				for (const step of item.metadata.steps) {
					if (step.text) messages[`${prefix}_step_${step.type}`] = step.text;
				}
				if (item.metadata.note) messages[`${prefix}_note`] = item.metadata.note;
				for (const error of item.metadata.errors) {
					messages[`${prefix}_error_${error.type}_name`] = error.name;
					messages[`${prefix}_error_${error.type}_cause`] = error.cause;
					messages[`${prefix}_error_${error.type}_fix`] = error.fix;
				}
			}
			if (kind === 'credentialTypes') {
				if (item.metadata?.transport_note) {
					messages[`${prefix}_transportNote`] = item.metadata.transport_note;
				}
				for (const field of item.metadata?.fields ?? []) {
					Object.assign(messages, fieldMessages(prefix, field));
				}
			}
		}
	}
	// The message format reads `\\` as one backslash, so a Windows path copied through verbatim
	// loses one from every doubled pair (`\\.\pipe\docker_engine` compiled to `\.\pipe\…`).
	for (const [key, value] of Object.entries(messages)) {
		messages[key] = value.replaceAll('\\', '\\\\');
	}
	return messages;
}

/**
 * `en.json` with its meta_* keys replaced by `metaMessages`, every other key kept, sorted.
 *
 * @param {Record<string, string>} existing
 * @param {Record<string, string>} metaMessages
 */
function mergeMetaMessages(existing, metaMessages) {
	/** @type {Record<string, string>} */
	const merged = {};
	for (const [key, value] of Object.entries(existing)) {
		if (!key.startsWith('meta_')) merged[key] = value;
	}
	Object.assign(merged, metaMessages);
	/** @type {Record<string, string>} */
	const sorted = {};
	for (const key of Object.keys(merged).sort()) sorted[key] = merged[key];
	return sorted;
}

function main() {
	// The covered fixtures and this script decide the meta_* keys. en.json is the output, so an
	// edit to it is caught by its recorded hash.
	const inputHash = fingerprint(
		readFileSync(fileURLToPath(import.meta.url)),
		...COVERED_FIXTURES.flatMap(({ file }) => [file, readFileSync(join(DATA_DIR, file))])
	);
	cachedOutput({
		step: 'meta-messages',
		output: MESSAGES_FILE,
		inputHash,
		label: 'meta_* keys in en.json',
		build: () => {
			const metaMessages = buildMetaMessages();
			/** @type {Record<string, string>} */
			const existing = existsSync(MESSAGES_FILE)
				? JSON.parse(readFileSync(MESSAGES_FILE, 'utf-8'))
				: {};
			const oldKeys = Object.keys(existing).filter((key) => key.startsWith('meta_'));
			const added = Object.keys(metaMessages).filter((key) => !(key in existing)).length;
			const removed = oldKeys.filter((key) => !(key in metaMessages)).length;
			const changed = oldKeys.filter(
				(key) => key in metaMessages && existing[key] !== metaMessages[key]
			).length;
			console.log(
				added + removed + changed === 0
					? `meta_* keys in en.json unchanged (${oldKeys.length} keys)`
					: `meta_* keys in en.json: ${added} added, ${changed} changed, ${removed} removed`
			);
			return JSON.stringify(mergeMetaMessages(existing, metaMessages), null, '\t') + '\n';
		}
	});
}

// Only run when executed directly (the drift-guard test imports the builders)
if (process.argv[1] === fileURLToPath(import.meta.url)) {
	main();
}

/**
 * The map a plan without the topology view draws behind its plan prompt: the real graph, with
 * every name, address and label swapped for random letters.
 */

import type { components } from '#lib/api/schema';

type TopologyData = components['schemas']['TopologyData'];

/** Fields whose text the map shows, wherever they sit in the bundle. */
const TEXT_KEYS = new Set([
	'name',
	'display_name',
	'hostname',
	'description',
	'sys_name',
	'ip_address',
	'mac_address',
	'cidr',
	'if_name',
	'if_descr',
	'if_alias',
	'header',
	'label',
	'endpoint_labels',
	'vm_name',
	'container_name',
	'image',
	'project'
]);

/** A random string of letters, as long as `text`. */
export function fillerText(text: string): string {
	return Array.from(text, () => String.fromCharCode(97 + Math.floor(Math.random() * 26))).join('');
}

function fill(value: unknown, textKey: boolean): unknown {
	if (typeof value === 'string') return textKey ? fillerText(value) : value;
	if (Array.isArray(value)) return value.map((item) => fill(item, textKey));
	if (value && typeof value === 'object') {
		return Object.fromEntries(
			Object.entries(value).map(([key, item]) => [key, fill(item, TEXT_KEYS.has(key))])
		);
	}
	return value;
}

/** `data` with every text the map shows replaced by filler. Ids, types and the graph stay. */
export function withFillerText(data: TopologyData): TopologyData {
	return fill(data, false) as TopologyData;
}

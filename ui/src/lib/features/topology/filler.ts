/**
 * The map a plan without the topology view draws behind its plan prompt: the real graph, with
 * every name, address and label swapped for random text of the same shape.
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

/** cyrb53-style seed for one string, so the same value gets the same filler on every load. */
function seedOf(text: string): number {
	let h = 0x811c9dc5;
	for (let i = 0; i < text.length; i++) {
		h = Math.imul(h ^ text.charCodeAt(i), 16777619);
	}
	return h >>> 0;
}

/** `text` with each letter and digit swapped for a random one of its class. */
export function fillerText(text: string): string {
	let state = seedOf(text) || 1;
	const next = () => {
		state ^= state << 13;
		state ^= state >>> 17;
		state ^= state << 5;
		return (state >>> 0) / 4294967296;
	};
	return text.replace(/[A-Za-z0-9]/g, (c) => {
		if (c >= '0' && c <= '9') return String(Math.floor(next() * 10));
		const letter = String.fromCharCode(97 + Math.floor(next() * 26));
		return c === c.toUpperCase() ? letter.toUpperCase() : letter;
	});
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

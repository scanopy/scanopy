import { describe, it, expect } from 'vitest';
import { computeElkLayout, type ElkLayoutInput } from '#lib/features/topology/layout/elk-layout.ts';
import { buildTopologyParentIndex } from '#lib/features/topology/topology-parent-index.ts';
import type { components } from '#lib/api/schema';

type TopologyNode = components['schemas']['Node'];
type TopologyEdge = components['schemas']['Edge'];
type HostTier = components['schemas']['HostTier'];

const IF_SIZE = { x: 250, y: 54 };

/** An L2 graph: one card per host, one interface element per link end, tiers as the server sends them. */
class L2Graph {
	nodes: TopologyNode[] = [];
	edges: TopologyEdge[] = [];
	sizes = new Map<string, { x: number; y: number }>();
	tiers: Record<string, HostTier> = {};
	private ports = new Map<string, number>();

	host(id: string, rank: number, parent?: string): string {
		this.nodes.push({
			id: `c-${id}`,
			node_type: 'Container',
			container_type: 'Host',
			entity_id: id,
			position: { x: 0, y: 0 },
			size: { x: 300, y: 200 }
		} as unknown as TopologyNode);
		this.tiers[id] = {
			rank,
			parent_host_id: parent ?? null,
			source: { type: 'LinkDistance' },
			tag_id: null
		} as HostTier;
		if (parent) this.link(id, parent);
		return id;
	}

	private port(host: string): string {
		const n = (this.ports.get(host) ?? 0) + 1;
		this.ports.set(host, n);
		const id = `if-${host}-${n}`;
		this.nodes.push({
			id,
			node_type: 'Element',
			element_type: 'Interface',
			host_id: host,
			container_id: `c-${host}`,
			position: { x: 0, y: 0 },
			size: IF_SIZE
		} as unknown as TopologyNode);
		this.sizes.set(id, IF_SIZE);
		return id;
	}

	link(a: string, b: string) {
		this.edges.push({
			edge_type: 'PhysicalLink',
			source: this.port(a),
			target: this.port(b),
			source_handle: 'Bottom',
			target_handle: 'Top',
			view_config: {
				type: 'active' as const,
				affects_layout: true,
				default_visibility: 'visible',
				stroke: 'solid',
				highlight_behavior: 'when_visible',
				will_target_container: false
			}
		} as TopologyEdge);
	}

	input(aspect: number): ElkLayoutInput {
		const { nodes, edges } = this;
		return {
			nodes,
			edges,
			view: 'L2Physical',
			aspect,
			collapsedContainers: new Set(),
			parentIndex: buildTopologyParentIndex(nodes),
			elementNodeSizes: this.sizes,
			topology: {
				id: 'topology',
				nodes,
				edges,
				subnets: [],
				hosts: [],
				ip_addresses: [],
				interfaces: [],
				services: [],
				dependencies: [],
				entity_tags: [],
				ports: [],
				bindings: [],
				tags: [],
				host_tiers: this.tiers,
				options: {
					local: { hide_edge_types: {}, no_fade_edges: false, hide_resize_handles: false },
					request: {
						hide_ports: false,
						hide_service_categories: [],
						container_rules: [],
						element_rules: []
					}
				}
			} as unknown as ElkLayoutInput['topology']
		};
	}
}

function hostBounds(
	graph: L2Graph,
	result: Awaited<ReturnType<typeof computeElkLayout>>
): { width: number; height: number } {
	let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];
	for (const host of Object.keys(graph.tiers)) {
		const id = `c-${host}`;
		const p = result.nodePositions.get(id)!;
		const s = result.containerSizes.get(id)!;
		minX = Math.min(minX, p.x);
		minY = Math.min(minY, p.y);
		maxX = Math.max(maxX, p.x + s.width);
		maxY = Math.max(maxY, p.y + s.height);
	}
	return { width: maxX - minX, height: maxY - minY };
}

/**
 * GH #865: a small office with its endpoints filtered out. A firewall over a core switch, with
 * 15 access points, a few servers and two access switches with a handful of hosts each. Laid out
 * left to right this was a few tall columns on a 2560x1440 screen.
 */
function smallOffice(): L2Graph {
	const g = new L2Graph();
	g.host('core', 0);
	g.host('firewall', 1, 'core');
	for (let i = 0; i < 15; i++) g.host(`ap${i}`, 1, 'core');
	for (let i = 0; i < 4; i++) g.host(`srv${i}`, 1, 'core');
	for (const sw of ['sw1', 'sw2']) {
		g.host(sw, 1, 'core');
		for (let i = 0; i < 5; i++) g.host(`${sw}-h${i}`, 2, sw);
	}
	return g;
}

describe('tiered L2 layout', () => {
	for (const [name, aspect] of [
		['16:9', 16 / 9],
		['16:10', 16 / 10]
	] as const) {
		it(`fills a ${name} screen with the #865 network`, async () => {
			const g = smallOffice();
			const result = await computeElkLayout(g.input(aspect));
			const { width, height } = hostBounds(g, result);
			expect(Math.abs(width / height / aspect - 1)).toBeLessThan(0.3);
		});
	}

	it('draws each row below the one above, with no two cards overlapping', async () => {
		const g = smallOffice();
		const result = await computeElkLayout(g.input(16 / 9));
		const box = (host: string) => {
			const p = result.nodePositions.get(`c-${host}`)!;
			const s = result.containerSizes.get(`c-${host}`)!;
			return { x: p.x, y: p.y, w: s.width, h: s.height };
		};
		const core = box('core');
		for (const host of Object.keys(g.tiers)) {
			if (host !== 'core') expect(box(host).y).toBeGreaterThanOrEqual(core.y + core.h);
		}
		for (const sw of ['sw1', 'sw2']) {
			const top = box(sw);
			for (let i = 0; i < 5; i++) {
				expect(box(`${sw}-h${i}`).y).toBeGreaterThanOrEqual(top.y + top.h);
			}
		}
		const boxes = Object.keys(g.tiers).map(box);
		for (let i = 0; i < boxes.length; i++) {
			for (let j = i + 1; j < boxes.length; j++) {
				const [a, b] = [boxes[i], boxes[j]];
				const overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
				expect(overlap).toBe(false);
			}
		}
	});

	/**
	 * About the Plant demo's switch estate: 2 cores, 24 distribution switches, 240 access
	 * switches with 8 hosts each. Logs the layout time.
	 */
	it('lays out a plant-sized estate', async () => {
		const g = new L2Graph();
		g.host('core1', 0);
		g.host('core2', 0);
		g.link('core1', 'core2');
		for (let d = 0; d < 24; d++) {
			g.host(`dist${d}`, 1, d % 2 ? 'core2' : 'core1');
			for (let a = 0; a < 10; a++) {
				const access = g.host(`acc${d}-${a}`, 2, `dist${d}`);
				for (let h = 0; h < 8; h++) g.host(`${access}-h${h}`, 3, access);
			}
		}
		const started = performance.now();
		const result = await computeElkLayout(g.input(16 / 9));
		const ms = performance.now() - started;
		console.log(`[bench] tiered L2, ${Object.keys(g.tiers).length} hosts: ${ms.toFixed(0)} ms`);
		expect(result.nodePositions.size).toBeGreaterThan(Object.keys(g.tiers).length);
	}, 120_000);
});

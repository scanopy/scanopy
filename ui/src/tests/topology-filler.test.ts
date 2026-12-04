import { describe, expect, it } from 'vitest';
import { fillerText, withFillerText } from '#lib/features/topology/filler.ts';

describe('topology filler text', () => {
	it('replaces the map text and keeps ids and types', () => {
		const data = {
			hosts: [{ id: 'host-id', name: 'db-01.acme.lan', device_type: 'Server' }],
			ip_addresses: [{ id: 'ip-id', ip_address: '192.168.1.10', mac_address: 'AA:BB:CC:00:11:22' }],
			nodes: { L3Logical: [{ id: 'node-id', header: 'Office: 192.168.1.0/24' }] },
			edges: { L3Logical: [{ id: 'edge-id', endpoint_labels: ['eth0', 'port 7'] }] }
		} as unknown as Parameters<typeof withFillerText>[0];

		const json = JSON.stringify(withFillerText(data));

		for (const real of ['db-01.acme.lan', '192.168.1.10', 'AA:BB:CC:00:11:22', 'Office', 'eth0']) {
			expect(json).not.toContain(real);
		}
		for (const kept of ['host-id', 'ip-id', 'node-id', 'edge-id', 'Server']) {
			expect(json).toContain(kept);
		}
	});

	it('gives the same filler of the same length on every load', () => {
		const text = 'Core Switch 01.lan';
		expect(fillerText(text)).toBe(fillerText(text));
		expect(fillerText(text)).toHaveLength(text.length);
		expect(fillerText(text)).not.toBe(text);
	});
});

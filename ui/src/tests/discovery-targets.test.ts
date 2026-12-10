import { describe, it, expect } from 'vitest';
import {
	liveUnifiedScans,
	replacedDaemonNetworks,
	scansTargeting,
	withRoutedTarget,
	withTargetReplaced
} from '#lib/features/discovery/utils/targets.ts';
import type { Discovery } from '#lib/features/discovery/types/base.ts';

const HQ = 'site-hq';

function scan(
	id: string,
	subnet_ids: string[] | null,
	{
		site_id = HQ,
		historical = false,
		type = 'Unified'
	}: { site_id?: string; historical?: boolean; type?: 'Unified' | 'Network' } = {}
): Discovery {
	return {
		id,
		name: id,
		site_id,
		daemon_id: 'daemon',
		run_type: historical ? { type: 'Historical', results: {} } : { type: 'AdHoc', last_run: null },
		discovery_type: { type, subnet_ids, host_id: 'host' }
	} as unknown as Discovery;
}

describe('scan targets', () => {
	it('names the live Unified scans that sweep a subnet as routed', () => {
		const scans = [
			scan('routes-it', ['branch']),
			scan('interfaced-only', null),
			scan('past-run', ['branch'], { historical: true }),
			scan('legacy', ['branch'], { type: 'Network' })
		];

		expect(scansTargeting('branch', scans).map((d) => d.id)).toEqual(['routes-it']);
	});

	it('lists the live Unified scans on a site', () => {
		const scans = [scan('hq', null), scan('dc', null, { site_id: 'site-dc' })];

		expect(liveUnifiedScans(scans, HQ).map((d) => d.id)).toEqual(['hq']);
		expect(liveUnifiedScans(scans)).toHaveLength(2);
	});

	it('adds a routed network to a scan once, keeping the ones it had', () => {
		const interfacedOnly = withRoutedTarget(scan('s', null), 'branch');
		const again = withRoutedTarget(interfacedOnly, 'branch');
		const second = withRoutedTarget(again, 'annex');

		expect(again.discovery_type).toMatchObject({ subnet_ids: ['branch'] });
		expect(second.discovery_type).toMatchObject({ subnet_ids: ['branch', 'annex'] });
	});

	it('replaces a parent target with the range inside it, keeping the others in order', () => {
		const replaced = withTargetReplaced(
			scan('s', ['dmz', 'branch', 'annex']),
			'branch',
			'branch-east'
		);

		expect(replaced.discovery_type).toMatchObject({ subnet_ids: ['dmz', 'branch-east', 'annex'] });
	});
});

describe('daemon networks a scan replaces', () => {
	const net = (id: string, cidr: string) => ({ id, cidr });
	const campus = net('campus', '10.1.0.0/16');
	const lan = net('lan', '192.168.1.0/24');

	it('replaces a daemon network with the routed targets inside it, and keeps the rest', () => {
		const clients = net('clients', '10.1.2.0/23');
		const printers = net('printers', '10.1.9.0/24');
		const remote = net('remote', '172.16.0.0/24');

		const replaced = replacedDaemonNetworks([campus, lan], [clients, remote, printers]);

		expect([...replaced.keys()]).toEqual(['campus']);
		expect(replaced.get('campus')).toEqual([clients, printers]);
	});

	it('never replaces a network with a target of the other IP family', () => {
		const v4 = net('v4', '0.0.0.0/1');
		const v6 = net('v6', '::/64');

		expect(replacedDaemonNetworks([v4], [v6]).size).toBe(0);
	});
});

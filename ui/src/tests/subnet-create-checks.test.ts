import { describe, it, expect } from 'vitest';
import { checkNewCidr, parentReach } from '#lib/features/subnets/create-checks.ts';
import type { Daemon } from '#lib/features/daemons/types/base.ts';
import type { Discovery } from '#lib/features/discovery/types/base.ts';
import type { SubnetResponse } from '#lib/features/subnets/types/base.ts';
import type { components } from '#lib/api/schema';

type EntitySource = components['schemas']['EntitySource'];

const HQ = 'site-hq';
const DC = 'site-dc';

function subnet(
	id: string,
	cidr: string,
	site_id = HQ,
	source: EntitySource = { type: 'Discovery' }
): SubnetResponse {
	return {
		id,
		name: id,
		cidr,
		site_id,
		source,
		subnet_type: 'Lan',
		virtualization_service_id: null
	} as SubnetResponse;
}

const assumed: EntitySource = { type: 'Inferred', via: 'ReportedAddress' };

describe('checkNewCidr', () => {
	it('finds the subnet a range duplicates on the same site, and only there', () => {
		const lan = subnet('lan', '10.0.50.0/24');
		const dc = subnet('dc', '10.0.50.0/24', DC);

		const checks = checkNewCidr('10.0.50.0/24', HQ, [lan, dc]);

		expect(checks.sameHere?.id).toBe('lan');
		expect(checks.sameElsewhere.map((s) => s.id)).toEqual(['dc']);
	});

	it('treats an assumed range with the same CIDR as absorbed, not duplicated', () => {
		const guess = subnet('guess', '10.0.50.0/24', HQ, assumed);

		const checks = checkNewCidr('10.0.50.0/24', HQ, [guess]);

		expect(checks.sameHere).toBeNull();
		expect(checks.assumedInside.map((s) => s.id)).toEqual(['guess']);
	});

	it('splits the ranges inside the new one into assumed and settled, on this site only', () => {
		const subnets = [
			subnet('office', '10.0.10.0/24'),
			subnet('annex', '10.0.50.0/24', HQ, assumed),
			subnet('outside', '10.1.0.0/24'),
			subnet('other-site', '10.0.20.0/24', DC)
		];

		const checks = checkNewCidr('10.0.0.0/16', HQ, subnets);

		expect(checks.inside.map((s) => s.id)).toEqual(['office']);
		expect(checks.assumedInside.map((s) => s.id)).toEqual(['annex']);
	});

	it('ignores the organizational rows, which hold every address', () => {
		const internet = subnet('internet', '0.0.0.0/0', HQ, { type: 'System' });

		const checks = checkNewCidr('0.0.0.0/0', HQ, [internet]);

		expect(checks.sameHere).toBeNull();
	});
});

describe('checkNewCidr within', () => {
	it('lists the settled subnets on this site that hold the range, smallest first', () => {
		const subnets = [
			subnet('campus', '10.0.0.0/16'),
			subnet('lan', '10.0.1.0/24'),
			subnet('same', '10.0.1.0/26'),
			subnet('guess', '10.0.1.0/25', HQ, assumed),
			subnet('dc-lan', '10.0.1.0/24', DC),
			subnet('beside', '10.0.2.0/24')
		];

		const checks = checkNewCidr('10.0.1.0/26', HQ, subnets);

		expect(checks.within.map((s) => s.id)).toEqual(['lan', 'campus']);
	});
});

describe('parentReach', () => {
	const daemon = { id: 'gateway', name: 'gateway' } as Daemon;
	const scanOf = (id: string, daemon_id: string, subnet_ids: string[] | null) =>
		({
			id,
			name: id,
			site_id: HQ,
			daemon_id,
			run_type: { type: 'AdHoc', last_run: null },
			discovery_type: { type: 'Unified', subnet_ids, host_id: 'host' }
		}) as unknown as Discovery;
	const interfaced = {
		...subnet('lan', '192.168.1.0/24'),
		cidr_lock: { type: 'DaemonInterface', daemon_id: 'gateway' }
	} as SubnetResponse;
	const routed = subnet('branch', '10.20.0.0/16');

	it("offers an interfaced parent's daemon scans, and only that daemon's", () => {
		const scans = [scanOf('nightly', 'gateway', null), scanOf('other', 'remote', ['branch'])];

		const reach = parentReach(interfaced, [daemon], scans);

		expect(reach.type).toBe('Interfaced');
		expect(reach.type === 'Interfaced' && reach.scans.map((d) => d.id)).toEqual(['nightly']);
	});

	it('reaches an interfaced parent with no scans to add the range to', () => {
		const reach = parentReach(interfaced, [daemon], [scanOf('other', 'remote', null)]);

		expect(reach).toMatchObject({ type: 'Interfaced', scans: [] });
	});

	it('offers the scans that sweep a routed parent', () => {
		const scans = [scanOf('sweeps', 'remote', ['branch']), scanOf('elsewhere', 'remote', null)];

		const reach = parentReach(routed, [daemon], scans);

		expect(reach.type === 'Swept' && reach.scans.map((d) => d.id)).toEqual(['sweeps']);
	});

	it('leaves a parent no scan sweeps, and no parent, unswept', () => {
		const scans = [scanOf('elsewhere', 'remote', null)];

		expect(parentReach(routed, [daemon], scans).type).toBe('Unswept');
		expect(parentReach(null, [daemon], scans).type).toBe('Unswept');
	});
});

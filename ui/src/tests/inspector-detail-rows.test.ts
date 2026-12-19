import { describe, expect, it } from 'vitest';
import { collectionLookup, type EntityField } from '#lib/shared/entity-fields/index.ts';
import { detailRows } from '#lib/features/topology/components/panel/inspectors/shared/detail-rows.ts';

/** A host's addresses: the IP address entities under it, drawn as copyable identifiers. */
const addresses: EntityField = {
	id: 'ip_addresses',
	label: 'IP Addresses',
	group: 'identity',
	path: [{ type: 'Children', entity: 'IPAddress', key: 'host_id' }],
	field: 'ip_address',
	format: { type: 'Identifier' },
	summary: true,
	detail: false,
	tooltip: false,
	many: true,
	searchable: false,
	table: true,
	inspector: true
};

describe('inspector detail rows', () => {
	it('lists an address once when the host has two IP address rows for it (GH #906)', () => {
		const host = { id: 'h1', name: 'docker-prod01' };
		// Two subnet rows for one range each hold a row for 10.0.20.20.
		const lookup = collectionLookup({
			Host: [host],
			IPAddress: [
				{ id: 'ip1', host_id: 'h1', subnet_id: 'n1', ip_address: '10.0.20.20' },
				{ id: 'ip2', host_id: 'h1', subnet_id: 'n2', ip_address: '10.0.20.20' },
				{ id: 'ip3', host_id: 'h1', subnet_id: 'n3', ip_address: '172.17.0.5' }
			]
		});

		const [row] = detailRows((field) => field.label, host, [addresses], lookup);

		expect(row).toMatchObject({ type: 'identifiers', values: ['10.0.20.20', '172.17.0.5'] });
	});
});

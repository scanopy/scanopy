import { describe, expect, it } from 'vitest';
import { QueryClient } from '@tanstack/svelte-query';
import { queryKeys } from '#lib/api/query-client.ts';
import {
	formDataToHostPrimitive,
	getHostByIdFromCache,
	hydrateHostToFormData,
	toHostPrimitive,
	writeHostsToLists,
	type PaginatedResult
} from '#lib/features/hosts/queries.ts';
import type { Host, HostResponse } from '#lib/features/hosts/types/base.ts';

const BEFORE = '2026-11-27T14:20:15.432808Z';
const AFTER = '2026-11-28T05:23:39.398641Z';

function response(fields: Partial<HostResponse>): HostResponse {
	return {
		id: 'host-id',
		site_id: 'site-id',
		source: { type: 'Inferred', via: 'Neighbour' },
		updated_at: BEFORE,
		ip_addresses: [],
		ports: [],
		services: [],
		interfaces: [],
		...fields
	} as unknown as HostResponse;
}

describe('Confirm and label, then Update', () => {
	// The editor opens on the host the Hosts list holds for that id, and sends its `updated_at`
	// back as `expected_updated_at`. Confirming bumps `updated_at`, so a list still holding the
	// pre-confirm host made the first save fail as a conflict.
	it('the editor submits the updated_at the confirm returned', () => {
		const client = new QueryClient();
		const listKey = queryKeys.hosts.list({ limit: 50, offset: 0 });
		client.setQueryData<PaginatedResult<Host>>(listKey, {
			items: [toHostPrimitive(response({}))],
			pagination: null
		});

		const confirmed = response({
			source: { type: 'Manual' },
			updated_at: AFTER
		} as Partial<HostResponse>);
		writeHostsToLists(client, [confirmed]);

		const editing = getHostByIdFromCache(client, confirmed.id);
		expect(editing).not.toBeNull();
		const submitted = formDataToHostPrimitive(hydrateHostToFormData(editing!, client));
		expect(submitted.updated_at).toBe(AFTER);
	});
});

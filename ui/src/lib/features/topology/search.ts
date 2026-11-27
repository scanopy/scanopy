/**
 * Where the topology search asks for matches. The server matches the searchable fields
 * (`EntityField.searchable`) the global search matches, on the entity set the viewer draws; the
 * viewer resolves each matched id to the nodes standing for it in the view on screen.
 *
 * The app searches its site, live or as of the open snapshot. The share and embed viewers provide
 * their own searcher, which searches through the share.
 */

import { getContext, setContext } from 'svelte';
import { apiClient } from '#lib/api/client.ts';
import { unwrapData } from '#lib/api/query-helpers.ts';
import type { components } from '#lib/api/schema';

export type TopologySearchMatches = components['schemas']['TopologySearchMatches'];

export interface TopologySearcher {
	/** What the results depend on besides the text, for the query key. */
	scope: () => readonly unknown[];
	search: (q: string) => Promise<TopologySearchMatches>;
}

const CONTEXT_KEY = 'topology:searcher';

export function provideTopologySearcher(searcher: TopologySearcher) {
	setContext(CONTEXT_KEY, searcher);
}

/** The searcher a viewer provided, or `undefined` in the app, which searches its own site. */
export function providedTopologySearcher(): TopologySearcher | undefined {
	return getContext<TopologySearcher | undefined>(CONTEXT_KEY);
}

/** The app's searcher: `siteId`'s topology, as of `snapshotId` when one is open. */
export function siteTopologySearcher(
	siteId: () => string | undefined,
	snapshotId: () => string | null | undefined
): TopologySearcher {
	return {
		scope: () => [siteId(), snapshotId() ?? null],
		search: async (q) => {
			const site_id = siteId();
			if (!site_id) return { groups: [] };
			return unwrapData(
				await apiClient.GET('/api/v1/topologies/search', {
					params: { query: { site_id, snapshot_id: snapshotId() ?? undefined, q } }
				})
			);
		}
	};
}

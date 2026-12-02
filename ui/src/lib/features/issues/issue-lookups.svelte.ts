import { useDaemonsQuery } from '#lib/features/daemons/queries.ts';
import { useHostsByIds } from '#lib/features/hosts/queries.ts';
import { useSitesQuery } from '#lib/features/sites/queries.ts';
import { useCredentialsQuery } from '#lib/features/credentials/queries.ts';
import { useDiscoveriesByIds } from '#lib/features/discovery/queries.ts';
import { hostIdsOf } from '#lib/features/discovery/utils/warnings.ts';
import type { IssueLookups } from './issue-row-view';
import type { IssueEntry } from './issue-list';

/**
 * The loaded entities Issues list rows name and open. Hosts load for the rows given: an uncovered
 * integration's hosts, the daemon hosts a credential got no answer on, and the hosts a scan
 * warning concerns, one chip each. Scans load for the failed scans the rows name. Call during
 * component init. The daemons, credentials and sites load only while `networkReadable`: a
 * license-plan org on Scanopy Cloud can't read them, and its Issues name none.
 */
export function issueLookups(
	entries: () => IssueEntry[],
	networkReadable: () => boolean
): IssueLookups {
	const daemonsQuery = useDaemonsQuery({ enabled: networkReadable });
	const credentialsQuery = useCredentialsQuery({ enabled: networkReadable });
	const sitesQuery = useSitesQuery({ enabled: networkReadable });
	const hostIds = $derived([
		// eslint-disable-next-line svelte/prefer-svelte-reactivity
		...new Set(
			entries().flatMap(({ item }) =>
				item.type === 'UncoveredIntegration'
					? item.host_ids
					: item.type === 'CredentialUnansweredOnDaemonHost'
						? item.daemon_host_ids
						: item.type === 'RunWarnings'
							? hostIdsOf(item)
							: []
			)
		)
	]);
	const hostsQuery = useHostsByIds(() => hostIds);
	const scanIds = $derived([
		// eslint-disable-next-line svelte/prefer-svelte-reactivity
		...new Set(
			entries().flatMap(({ item }) =>
				item.type === 'FailedScans' ? item.scans.map((s) => s.scan_id) : []
			)
		)
	]);
	const scansQuery = useDiscoveriesByIds(() => scanIds);
	return {
		daemon: (id) => (daemonsQuery.data ?? []).find((d) => d.id === id),
		host: (id) => (hostsQuery.data ?? []).find((h) => h.id === id),
		site: (id) => (sitesQuery.data ?? []).find((s) => s.id === id),
		credential: (id) => (credentialsQuery.data ?? []).find((c) => c.id === id),
		scan: (id) => (scansQuery.data ?? []).find((d) => d.id === id)
	};
}

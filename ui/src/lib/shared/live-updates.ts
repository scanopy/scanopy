import { queryClient, queryKeys } from '#lib/api/query-client.ts';
import type { components } from '#lib/api/schema';
import { discoveryStream } from '#lib/features/discovery/queries.ts';
import { invalidateAllLiveTopology, topologyStream } from '#lib/features/topology/queries.ts';
import { discoveryPhases } from '#lib/shared/stores/metadata.ts';
import { BaseSSEManager, type SSEConfig } from '#lib/shared/utils/sse.ts';

type LiveUpdate = components['schemas']['LiveUpdate'];

/**
 * The app's one live-update stream: discovery progress, daemon check-ins, licensed server changes
 * and topology changes. The server sends topology events only when the plan includes the topology
 * view, reading the plan at connect.
 */
class LiveUpdatesSSEManager extends BaseSSEManager<LiveUpdate> {
	protected createConfig(): SSEConfig<LiveUpdate> {
		return {
			url: '/api/v1/live-updates/stream',
			onMessage: async (update) => {
				switch (update.type) {
					case 'Discovery':
						await discoveryStream.handleUpdate(update.data);
						// A run that ended can raise or clear Issues: a failed scan, its warnings.
						if (discoveryPhases.getMetadata(update.data.phase).is_terminal) {
							queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
						}
						// A finished run can also record the first scan and change site counts.
						if (update.data.phase === 'Complete') {
							queryClient.invalidateQueries({ queryKey: queryKeys.dashboard.all });
							queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
							queryClient.invalidateQueries({ queryKey: queryKeys.organizations.current() });
						}
						break;
					case 'Topology':
						topologyStream.handleUpdate(update.data);
						break;
					// A daemon checked in on a new version or health: its row, its upgrade modal, Setup and Issues.
					case 'Daemon':
						queryClient.invalidateQueries({ queryKey: queryKeys.daemons.all });
						queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
						queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
						queryClient.invalidateQueries({ queryKey: queryKeys.organizations.current() });
						break;
					// A licensed server's install reported a stage, it checked in, or its settings changed: the
					// Servers tab, the setup modal watching its install, Setup and Issues.
					case 'Server':
						queryClient.invalidateQueries({ queryKey: queryKeys.servers.all });
						queryClient.invalidateQueries({ queryKey: queryKeys.setup.all });
						queryClient.invalidateQueries({ queryKey: queryKeys.issues.all });
						break;
				}
			},
			onError: () => discoveryStream.lost(),
			onOpen: () => discoveryStream.opened()
		};
	}

	/** Updates sent while the stream was closed were missed, so refetch what they refresh. */
	protected override onReconnected() {
		for (const queryKey of [
			queryKeys.discovery.all,
			queryKeys.hosts.all,
			queryKeys.services.all,
			queryKeys.subnets.all,
			queryKeys.daemons.all,
			queryKeys.servers.all,
			queryKeys.dashboard.all,
			queryKeys.setup.all,
			queryKeys.issues.all,
			queryKeys.organizations.current()
		]) {
			queryClient.invalidateQueries({ queryKey });
		}
		invalidateAllLiveTopology();
	}

	protected override onPaused() {
		discoveryStream.reset();
		topologyStream.reset();
	}

	override disconnect() {
		super.disconnect();
		this.onPaused();
	}
}

export const liveUpdatesSSEManager = new LiveUpdatesSSEManager();

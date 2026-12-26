<script lang="ts">
	import type { components } from '#lib/api/schema';
	import { connectionChecklist } from '#lib/shared/components/setup/connection-status.ts';
	import GenericModal from './GenericModal.svelte';
	import TroubleshootingChecklist from '#lib/features/daemons/components/TroubleshootingChecklist.svelte';
	import InstallStages from '#lib/shared/components/setup/InstallStages.svelte';
	import { diagnoseCommands } from '#lib/shared/components/setup/setup-method.ts';
	import { useCan } from '#lib/features/auth/access.ts';
	import {
		useDaemonUpgradeCommandQuery,
		useRetryDaemonConnectionMutation,
		useTestReachabilityMutation
	} from '#lib/features/daemons/queries.ts';
	import type { Daemon } from '#lib/features/daemons/types/base.ts';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { daemons_troubleshootingTitle } from '#lib/paraglide/messages.js';

	let {
		daemon,
		isOpen = false,
		onClose
	}: {
		/** The daemon that isn't connecting. Its mode, OS and URL pick the checks shown. */
		daemon: Daemon | null | undefined;
		isOpen?: boolean;
		onClose: () => void;
	} = $props();

	const configQuery = useConfigQuery();
	const can = useCan();
	const commandsQuery = useDaemonUpgradeCommandQuery(
		() => daemon?.id ?? '',
		() => false,
		{
			enabled: () =>
				isOpen && daemon?.version != null && can('DaemonApiKey', 'Read', daemon.site_id)
		}
	);
	const healthCheckMutation = useTestReachabilityMutation();
	const retryConnectionMutation = useRetryDaemonConnectionMutation();

	let healthResult = $state<components['schemas']['TestReachabilityResponse'] | null>(null);
	let isCheckingHealth = $state(false);

	// A result belongs to the daemon it was taken for.
	$effect(() => {
		void daemon?.id;
		healthResult = null;
	});

	async function handleHealthCheck() {
		if (!daemon?.url) return;
		const id = daemon.id;
		isCheckingHealth = true;
		try {
			const result = await healthCheckMutation.mutateAsync({ daemon_id: id, check_health: true });
			healthResult = result;
			// Reachable and healthy: clear the unreachable flag so the server polls it again.
			if (result.reachable && result.health) retryConnectionMutation.mutate(id);
		} catch {
			healthResult = { reachable: false };
		} finally {
			isCheckingHealth = false;
		}
	}
</script>

<GenericModal
	title={daemons_troubleshootingTitle()}
	isOpen={isOpen && !!daemon}
	{onClose}
	size="xl"
>
	{#if daemon}
		<div class="min-h-0 flex-1 space-y-4 overflow-auto p-6">
			<!-- A daemon that never connected may still have reported how far its install got, and
			     why it stopped. Each stage's failure carries its own fix, so the connection
			     checklist shows only when the install stopped at connecting, or never reported. -->
			{#if daemon.last_seen == null && daemon.install_report}
				<InstallStages
					target="daemon"
					report={daemon.install_report}
					diagnose={diagnoseCommands('daemon', daemon.os ?? null, null)}
				/>
			{/if}
			{#if daemon.last_seen != null || connectionChecklist(daemon.install_report) !== 'none'}
				<TroubleshootingChecklist
					scope={daemon.last_seen != null ? 'all' : connectionChecklist(daemon.install_report)}
					mode={daemon.mode}
					serverUrl={configQuery.data?.public_url ?? ''}
					daemonUrl={daemon.url}
					daemonName={daemon.name}
					selectedOS={daemon.os ?? 'linux'}
					restartCommand={commandsQuery.data?.restart[daemon.os ?? 'linux']}
					daemonId={daemon.id}
					onHealthCheck={handleHealthCheck}
					{isCheckingHealth}
					{healthResult}
				/>
			{/if}
		</div>
	{/if}
</GenericModal>

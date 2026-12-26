<script lang="ts">
	import type { DiagnoseCommands } from '#lib/shared/components/setup/setup-method.ts';
	import TroubleshootingCheckRow from '#lib/shared/components/setup/TroubleshootingCheckRow.svelte';
	import TroubleshootingPanel from '#lib/shared/components/setup/TroubleshootingPanel.svelte';
	import {
		checksFor,
		type CheckHost,
		type CheckSlots,
		type TroubleshootingCheck
	} from '#lib/shared/components/setup/troubleshooting-checks.ts';
	import InlineSuccess from '#lib/shared/components/feedback/InlineSuccess.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import { Loader2 } from '@lucide/svelte';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import { metaCheckText } from '#lib/i18n/metadata.ts';
	import type { components } from '#lib/api/schema';
	import { daemonReachProblems, troubleshootingChecks } from '#lib/shared/stores/metadata.ts';
	import { daemonLogCommand, daemonLogPath, type DaemonOS } from '../utils';
	import type { DaemonMode } from '../types/base';
	import type { ConnectionChecklist } from '#lib/shared/components/setup/connection-status.ts';
	import {
		daemons_troubleshoot_commonErrors,
		daemons_troubleshoot_healthReachable,
		daemons_troubleshoot_healthReachableDesc,
		daemons_troubleshoot_healthPartial,
		daemons_troubleshoot_healthPartialDesc,
		daemons_troubleshoot_healthUnreachable,
		daemons_troubleshoot_healthUnreachableDesc,
		daemons_troubleshoot_testReachability,
		daemons_troubleshoot_reviewInstallCommand,
		daemons_troubleshoot_enableSelfSigned,
		common_error,
		support_reportBugNotListedBelow,
		common_cause,
		common_fix
	} from '#lib/paraglide/messages.js';

	type LinuxMethod = 'binary' | 'docker';

	interface Props {
		mode: DaemonMode;
		serverUrl: string;
		daemonUrl?: string;
		daemonName?: string;
		selectedOS: DaemonOS;
		linuxMethod?: LinuxMethod;
		logFilePath?: string;
		/** Restarts this daemon. Left out until the daemon has reported a version. */
		restartCommand?: string;
		onHealthCheck?: () => void;
		isCheckingHealth?: boolean;
		healthResult?: components['schemas']['TestReachabilityResponse'] | null;
		onReviewCommands?: () => void;
		onEnableSelfSigned?: () => void;
		/** The daemon, once it exists, so a bug report names it. */
		daemonId?: string | null;
		/** `reach` shows only whether the daemon can reach the server: the install established the rest. */
		scope?: ConnectionChecklist;
		/** The install wizard's checklist: its first row points at the install's terminal. */
		install?: { diagnose: DiagnoseCommands | null };
	}

	let {
		mode,
		serverUrl,
		daemonUrl = '',
		daemonName = 'scanopy-daemon',
		selectedOS,
		linuxMethod = 'binary',
		logFilePath = '',
		restartCommand,
		onHealthCheck,
		isCheckingHealth = false,
		healthResult = null,
		onReviewCommands,
		onEnableSelfSigned,
		daemonId = null,
		scope = 'all',
		install
	}: Props = $props();

	let reportingBug = $state(false);

	let isDocker = $derived(selectedOS === 'linux' && linuxMethod === 'docker');
	let host = $derived<CheckHost>(isDocker ? 'docker' : selectedOS);

	// A daemon that started and timed out already printed its log.
	let checks = $derived(
		checksFor('daemon', mode).filter(
			(check) =>
				scope === 'all' ||
				(mode === 'server_poll' ? check !== 'daemon_logs' : check === 'daemon_reaches_server')
		)
	);

	// Checklist state (local, not persisted)
	let checked = $state<Partial<Record<TroubleshootingCheck, boolean>>>({});

	let logCommand = $derived(
		daemonLogCommand(selectedOS, { daemonName, logFilePath, docker: isDocker })
	);

	let server = $derived.by(() => {
		try {
			const url = new URL(serverUrl);
			const standardPort = url.protocol === 'https:' ? 'port 443 (HTTPS)' : 'port 80 (HTTP)';
			return { host: url.hostname, port: url.port ? `port ${url.port}` : standardPort };
		} catch {
			return { host: serverUrl, port: 'port 443 (HTTPS)' };
		}
	});

	let slots = $derived.by((): CheckSlots => {
		const logPath = daemonLogPath(selectedOS, daemonName, logFilePath);
		const hasCustomLogPath = !!logFilePath && logFilePath !== 'none';
		return {
			daemon_name: daemonName || 'scanopy-daemon',
			daemon_url: daemonUrl,
			[hasCustomLogPath ? 'custom_log_path' : 'log_path']: logPath,
			log_command: logCommand,
			restart_command: restartCommand,
			server_url: serverUrl,
			server_host: server.host,
			server_port: server.port
		};
	});
</script>

<TroubleshootingPanel onReportBug={() => (reportingBug = true)} {install}>
	{#each checks as check (check)}
		<TroubleshootingCheckRow
			{check}
			{host}
			{slots}
			stepsAsHeadings={check === 'daemon_logs'}
			checked={!!checked[check]}
			onToggle={() => (checked[check] = !checked[check])}
		>
			{#if check === 'daemon_running' && onReviewCommands}
				<button type="button" class="btn-secondary text-xs" onclick={onReviewCommands}>
					{daemons_troubleshoot_reviewInstallCommand()}
				</button>
			{:else if check === 'server_reaches_daemon' && daemonUrl && onHealthCheck}
				{@render reachability(onHealthCheck)}
			{:else if check === 'daemon_logs'}
				{@render logErrors()}
			{/if}
		</TroubleshootingCheckRow>
	{/each}
</TroubleshootingPanel>

<ReportBugModal
	context={{ type: 'Daemon', daemonId, log: { os: selectedOS, print: logCommand } }}
	isOpen={reportingBug}
	onClose={() => (reportingBug = false)}
/>

{#snippet reachability(onCheck: () => void)}
	{#if healthResult}
		{#if healthResult.reachable && healthResult.health}
			<InlineSuccess
				title={daemons_troubleshoot_healthReachable()}
				body={daemons_troubleshoot_healthReachableDesc()}
			/>
		{:else if healthResult.reachable}
			<InlineWarning
				title={daemons_troubleshoot_healthPartial()}
				body={daemons_troubleshoot_healthPartialDesc()}
			/>
		{:else}
			<InlineDanger
				title={healthResult.error ?? daemons_troubleshoot_healthUnreachable()}
				body={healthResult.problem
					? daemonReachProblems.getDescription(healthResult.problem)
					: daemons_troubleshoot_healthUnreachableDesc()}
			/>
		{/if}
	{/if}
	<button type="button" class="btn-primary text-sm" disabled={isCheckingHealth} onclick={onCheck}>
		{#if isCheckingHealth}
			<Loader2 class="h-4 w-4 animate-spin" />
		{/if}
		{daemons_troubleshoot_testReachability()}
	</button>
{/snippet}

{#snippet logErrors()}
	<div class="mt-3">
		<p class="text-sm font-medium text-secondary">{daemons_troubleshoot_commonErrors()}</p>
		<!-- Scrolls sideways on a phone rather than squeezing the mono error column. -->
		<div class="mt-1 overflow-x-auto">
			<table class="w-full min-w-md text-xs text-tertiary">
				<thead>
					<tr class="border-b border-gray-200 text-left text-secondary dark:border-gray-700">
						<th class="pr-3 pb-1 font-medium">{common_error()}</th>
						<th class="pr-3 pb-1 font-medium">{common_cause()}</th>
						<th class="pb-1 font-medium">{common_fix()}</th>
					</tr>
				</thead>
				<tbody class="[&>tr:nth-child(even)]:bg-gray-50 dark:[&>tr:nth-child(even)]:bg-gray-800/30">
					{#each troubleshootingChecks.getMetadata('daemon_logs').errors as error (error.type)}
						{@const text = (part: 'name' | 'cause' | 'fix') =>
							metaCheckText('daemon_logs', `error_${error.type}_${part}`, slots, error[part])}
						<tr>
							<td class="py-1.5 pr-3 font-mono">{text('name')}</td>
							<td class="py-1.5 pr-3">{text('cause')}</td>
							<td class="py-1.5">
								{text('fix')}
								{#if error.type === 'certificate' && onEnableSelfSigned}
									{@render fixButton(daemons_troubleshoot_enableSelfSigned(), onEnableSelfSigned)}
								{:else if error.type === 'key_rejected' && onReviewCommands}
									{@render fixButton(daemons_troubleshoot_reviewInstallCommand(), onReviewCommands)}
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</div>
	<p class="mt-3 text-sm text-tertiary">{support_reportBugNotListedBelow()}</p>
{/snippet}

{#snippet fixButton(label: string, onclick: () => void)}
	<button type="button" class="ml-1 text-blue-400 underline hover:text-blue-300" {onclick}>
		{label}
	</button>
{/snippet}

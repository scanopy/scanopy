<script lang="ts">
	import { AlertTriangle, CheckCircle2, ExternalLink, Loader2 } from '@lucide/svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import AgentTroubleshooting from '#lib/shared/components/setup/AgentTroubleshooting.svelte';
	import {
		diagnoseCommands,
		type AgentInstaller,
		type CliSource
	} from '#lib/shared/components/setup/setup-method.ts';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import InstallStages from '#lib/shared/components/setup/InstallStages.svelte';
	import {
		connectionChecklist,
		type ConnectionStatus
	} from '#lib/shared/components/setup/connection-status.ts';
	import { closeModal } from '#lib/shared/stores/modal-registry.ts';
	import { openTab } from '#lib/shared/stores/url-state.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import type { InstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
	import type { Server } from '#lib/features/servers/queries.ts';
	import ServerTroubleshootingChecklist from '../ServerTroubleshootingChecklist.svelte';
	import { checkSteps } from '#lib/shared/components/setup/troubleshooting-checks.ts';
	import {
		settings_servers_manage,
		settings_serverSetup_connectedDesc,
		settings_serverSetup_connectedTitle,
		settings_serverSetup_nextStepsMaintenance,
		settings_serverSetup_nextStepsQuickStart,
		settings_serverSetup_openServer,
		settings_serverSetup_runningTitle,
		settings_serverSetup_serverAddressUnknown,
		settings_serverSetup_troubleTitle,
		settings_serverSetup_verifyDesc,
		settings_serverSetup_verifyTitle,
		settings_serverSetup_verifyTroubleTitle,
		settings_serverSetup_waitingDesc,
		settings_serverSetup_waitingTitle,
		common_troubleshoot,
		installWait_terminalHint,
		setupWithAi_airGappedWaitingDesc,
		setupWithAi_serverWaitingDesc
	} from '#lib/paraglide/messages.js';

	/**
	 * What follows the copied command: for an air-gapped server, the user's own check that it runs;
	 * for an online one, the wait for its first check-in, with the stages it reported.
	 */
	interface Props {
		verifyResult: 'asking' | 'running' | 'trouble' | null;
		status: ConnectionStatus;
		/**
		 * Who runs the install, and how. An agent picks the method itself, and asks the user questions
		 * first, so its wait has no limit.
		 */
		installer: { type: 'user'; method: InstallMethod } | AgentInstaller;
		os: ServerOs;
		/** Where the install got the CLI from, or null when that isn't known. */
		cli: CliSource | null;
		/** Where the server is, when the setup set its address. */
		publicUrl: string | null;
		/** The latest stage the server this setup saved reported. */
		report: Server['install_report'];
		/** Ends the wait: when it runs out, or with `troubleshoot` when the user asks to troubleshoot. */
		onTimeout: (reason?: 'troubleshoot') => void;
	}

	let { verifyResult, status, installer, os, cli, publicUrl, report, onTimeout }: Props = $props();

	// An agent picks the OS and the method itself.
	let diagnose = $derived(
		installer.type === 'user'
			? diagnoseCommands('server', os, cli)
			: diagnoseCommands('server', null, null)
	);

	// A first install downloads the server's images or binary before it starts, which took about two
	// minutes in testing, and the command then waits up to three more for the server to come up. The
	// daemon's 45 seconds would show the troubleshooting steps while the command is still running.
	const SERVER_CONNECTION_WAIT_MS = 5 * 60_000;
	const QUICK_START = '/docs/quick-start/?hosting=self-hosted';
	const MAINTENANCE_GUIDE = '/docs/self-hosted-server/maintenance/?edition=commercial';
</script>

<!-- Where the server is: the address the user set, or how to find it. -->
{#snippet serverAddress()}
	{#if publicUrl}
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		<a
			href={publicUrl}
			target="_blank"
			rel="external noopener noreferrer"
			class="mt-2 inline-flex items-center gap-1 text-sm text-link font-medium hover:underline"
			>{settings_serverSetup_openServer({ url: publicUrl })}<ExternalLink class="h-3 w-3" /></a
		>
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	{:else}
		<p class="mt-2 text-sm text-secondary">{settings_serverSetup_serverAddressUnknown()}</p>
	{/if}
{/snippet}

<!-- Where to go once the server runs: first use, then keeping it running. -->
{#snippet nextSteps()}
	<div class="flex flex-col items-center gap-1 text-sm">
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		{#each [{ href: QUICK_START, label: settings_serverSetup_nextStepsQuickStart() }, { href: MAINTENANCE_GUIDE, label: settings_serverSetup_nextStepsMaintenance() }] as link (link.href)}
			<a
				href={docsUrl(link.href)}
				target="_blank"
				rel="external noopener noreferrer"
				class="inline-flex items-center gap-1 text-link hover:underline"
				>{link.label}<ExternalLink class="h-3 w-3" /></a
			>
		{/each}
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	</div>
{/snippet}

{#if verifyResult === 'running'}
	<div class="flex flex-col items-center gap-4 py-8 text-center">
		<CheckCircle2 class="h-10 w-10 text-green-400" />
		<div>
			<h3 class="text-base font-semibold text-primary">
				{settings_serverSetup_runningTitle()}
			</h3>
			{@render serverAddress()}
			<p class="mt-1 text-sm text-secondary">{settings_serverSetup_connectedDesc()}</p>
		</div>
		{@render nextSteps()}
	</div>
{:else if verifyResult === 'trouble'}
	<div class="flex items-center gap-3">
		<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
		<h3 class="text-base font-semibold text-primary">
			{settings_serverSetup_verifyTroubleTitle()}
		</h3>
	</div>
	{#if installer.type === 'user'}
		<ServerTroubleshootingChecklist method={installer.method} {os} {cli} airGapped={true} />
	{/if}
{:else if verifyResult === 'asking'}
	<div>
		<h3 class="text-base font-semibold text-primary">
			{settings_serverSetup_verifyTitle()}
		</h3>
		<p class="mt-1 text-sm text-secondary">{settings_serverSetup_verifyDesc()}</p>
	</div>
	<CodeContainer
		language={os === 'windows' ? 'powershell' : 'bash'}
		expandable={false}
		maxHeight=""
		showLineNumbers={false}
		code={checkSteps('server_edition', os).find((step) => step.command)?.command ?? ''}
	/>
{:else if status !== 'idle'}
	<ConnectionWait
		{status}
		progressing={installer.type === 'user'}
		durationMs={SERVER_CONNECTION_WAIT_MS}
		{report}
		onTimeout={() => onTimeout()}
	>
		{#snippet waiting()}
			<Loader2 class="h-10 w-10 animate-spin text-secondary" />
			<div>
				<h3 class="text-base font-semibold text-primary">
					{settings_serverSetup_waitingTitle()}
				</h3>
				{#if installer.type === 'agent'}
					<p class="mt-1 text-sm text-secondary">{setupWithAi_serverWaitingDesc()}</p>
					<p class="mt-1 text-sm text-secondary">{setupWithAi_airGappedWaitingDesc()}</p>
				{:else}
					<p class="mt-1 text-sm text-secondary">{settings_serverSetup_waitingDesc()}</p>
					<p class="mt-1 text-sm text-secondary">{installWait_terminalHint()}</p>
				{/if}
			</div>
			<button type="button" class="btn-secondary text-sm" onclick={() => onTimeout('troubleshoot')}>
				{common_troubleshoot()}
			</button>
			<!-- Install reports paused until the Terms of Service update that allows install reports.
			     With them back, restore the stages in place of the spinner and terminal hint.
			<div class="w-full max-w-xs text-left">
				<InstallStages target="server" {report} {diagnose} />
			</div>
			-->
		{/snippet}
		{#snippet connected()}
			<CheckCircle2 class="h-10 w-10 text-green-400" />
			<div>
				<h3 class="text-base font-semibold text-primary">
					{settings_serverSetup_connectedTitle()}
				</h3>
				{@render serverAddress()}
				<p class="mt-1 text-sm text-secondary">{settings_serverSetup_connectedDesc()}</p>
			</div>
			{@render nextSteps()}
			<button
				type="button"
				class="text-sm text-link hover:underline"
				onclick={() => {
					closeModal();
					openTab('servers', new URLSearchParams());
				}}
			>
				{settings_servers_manage()}
			</button>
		{/snippet}
		{#snippet trouble()}
			<div class="flex items-center gap-3">
				<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
				<h3 class="text-base font-semibold text-primary">
					{settings_serverSetup_troubleTitle()}
				</h3>
			</div>
			<!-- A reported stage says how far the install got and, if it stopped, why. With none, the
			     install couldn't reach Scanopy Cloud, so the checklist and its logs command take over. -->
			{#if report}
				<InstallStages target="server" {report} {diagnose} />
			{/if}
			{#if installer.type === 'agent'}
				<AgentTroubleshooting step="agent-install" target="server" onManual={installer.onManual} />
			{:else if connectionChecklist(report) !== 'none'}
				<ServerTroubleshootingChecklist method={installer.method} {os} {cli} airGapped={false} />
			{/if}
		{/snippet}
	</ConnectionWait>
{/if}

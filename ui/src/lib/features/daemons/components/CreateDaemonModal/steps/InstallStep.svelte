<script lang="ts">
	import { connectionChecklist } from '#lib/shared/components/setup/connection-status.ts';
	import type { Snippet } from 'svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import { daemonReachProblems } from '#lib/shared/stores/metadata.ts';
	import InlineSuccess from '#lib/shared/components/feedback/InlineSuccess.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import TroubleshootingChecklist from '../../TroubleshootingChecklist.svelte';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { downloadDaemonMsi, type DaemonOS } from '../../../utils';
	import type { InstallArtifacts, InstallStepCommand } from '../../../types/base';
	import type { SubnetResponse } from '#lib/features/subnets/types/base.ts';
	import type { DaemonMode } from '../../../types/base';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { useTestReachabilityMutation, useRetryDaemonConnectionMutation } from '../../../queries';
	import AgentTroubleshooting from '#lib/shared/components/setup/AgentTroubleshooting.svelte';
	import InstallCliSwitch from '#lib/shared/components/setup/InstallCliSwitch.svelte';
	import {
		diagnoseCommand,
		type AgentInstaller,
		type CliSource
	} from '#lib/shared/components/setup/setup-method.ts';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import InstallStages from '#lib/shared/components/setup/InstallStages.svelte';
	import type { components } from '#lib/api/schema';
	import OsSelector from '../../OsSelector.svelte';
	import OfflineInstallChoice, {
		offlineCommandsReady,
		type DaemonBundleStatus
	} from '../../OfflineInstallChoice.svelte';
	import InternetAccessControl from '../../InternetAccessControl.svelte';
	import CopiedFolderSteps from '#lib/shared/components/setup/CopiedFolderSteps.svelte';
	import {
		Download,
		Loader2,
		CheckCircle2,
		AlertTriangle,
		SlidersHorizontal
	} from '@lucide/svelte';
	import type { DaemonConnectionStatus } from '../../../stores/daemon-setup';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import {
		common_advanced,
		daemons_advancedTooltip,
		// common_ossign and daemons_docsMsiSigning: hidden with the Windows signing note below.
		daemons_docsMultiVlan,
		daemons_docsMultiVlanLinkText,
		daemons_fixValidationErrors,
		daemons_fixValidationErrorsBody,
		daemons_installCommandDescription,
		daemons_msiDownloadButton,
		daemons_msiOmittedConfigBody,
		daemons_msiOmittedConfigTitle,
		daemons_msiRenameHint,
		daemons_dockerInstallCommandDescription,
		daemons_offline_dockerInstallCommandDescription,
		daemons_offline_installCommandDescription,
		daemons_windowsRunAsAdministrator,
		common_firstDiscoveryEmailHint,
		common_viewTopology,
		daemons_troubleshoot_waitingTitle,
		daemons_troubleshoot_waitingTitleServerPoll,
		daemons_troubleshoot_waitingDesc,
		daemons_troubleshoot_waitingDescServerPoll,
		daemons_troubleshoot_troubleTitle,
		daemons_troubleshoot_troubleTitleServerPoll,
		daemons_troubleshoot_connectedTitle,
		daemons_connectedCoversCidr,
		daemons_connectedMissesCidr,
		daemons_troubleshoot_connectedDesc,
		daemons_troubleshoot_testingConnection,
		daemons_troubleshoot_reachablePolling,
		daemons_troubleshoot_connectionTestFailed,
		daemons_troubleshoot_testReachability,
		daemons_troubleshoot_healthPartial,
		daemons_troubleshoot_healthPartialDesc,
		daemons_troubleshoot_healthUnreachable,
		daemons_troubleshoot_healthUnreachableDesc,
		daemons_copiedFolder_copyStep,
		daemons_copiedFolder_installDescription,
		daemons_copiedFolder_installLabel,
		daemons_copiedFolder_installLabelWindows,
		common_troubleshoot,
		installWait_terminalHint,
		setupWithAi_daemonWaitingDesc
	} from '#lib/paraglide/messages.js';

	type LinuxMethod = 'binary' | 'docker';
	type WindowsMethod = 'exe' | 'msi';

	interface Props {
		selectedOS: DaemonOS;
		onOsSelect: (os: DaemonOS) => void;
		linuxMethod?: LinuxMethod;
		onLinuxMethodChange?: (method: LinuxMethod) => void;
		windowsMethod?: WindowsMethod;
		onWindowsMethodChange?: (method: WindowsMethod) => void;
		/** The server's install command for the selected OS and method, key filled. */
		install: InstallStepCommand | null;
		onCliSwitch?: (cli: CliSource) => void;
		/** Server-assembled install artifacts (single source of truth), key already filled. */
		artifacts?: InstallArtifacts | null;
		hasErrors: boolean;
		isFirstDaemon?: boolean;
		connectionStatus?: DaemonConnectionStatus;
		/** The subnets its host has an interface with. Empty until the daemon reports them. */
		daemonNetworks?: SubnetResponse[];
		/** The network this daemon is being installed for, from subnet create. */
		expectedCidr?: string | null;
		onViewDiscovery?: () => void;
		onAdvanced?: (() => void) | null;
		daemonMode?: DaemonMode;
		daemonName?: string;
		logFilePath?: string;
		daemonUrl?: string;
		provisionedDaemonId?: string;
		/** The latest stage the install reported for the provisioned daemon. */
		installReport?: components['schemas']['InstallReport'] | null;
		/** Whether the connection wait runs. ServerPoll holds it until the server reaches the daemon. */
		waitProgressing?: boolean;
		onStartWaitingTimeout?: () => void;
		/** Ends the wait: when it runs out, or with `troubleshoot` when the user asks to troubleshoot. */
		onProgressComplete?: (reason?: 'troubleshoot') => void;
		onReviewCommands?: () => void;
		onEnableSelfSigned?: () => void;
		onCopied?: () => void;
		/** The daemon host has no internet access. */
		offline?: boolean;
		onOfflineChange?: (offline: boolean) => void;
		/** The host makes no outbound connections: it installs from a copied folder. */
		copiedFolder?: boolean;
		/** Offers the copied folder. Server Poll only. */
		onCopiedFolderChange?: (copiedFolder: boolean) => void;
		/** The copied-folder download was copied, so its reports are worth fetching. */
		onCopiedFolderDownloadCopied?: () => void;
		/** The server's daemon bundle. `null` on Scanopy Cloud. */
		bundle?: DaemonBundleStatus | null;
		/** Shown under the install command, such as why emailing it was refused. */
		belowCommand?: Snippet;
		/** Who runs the install. An agent asks the user questions first, so its wait has no limit. */
		installer?: { type: 'user' } | AgentInstaller;
	}

	let {
		selectedOS,
		onOsSelect,
		linuxMethod = 'binary',
		onLinuxMethodChange,
		windowsMethod = 'exe',
		onWindowsMethodChange,
		install,
		onCliSwitch,
		artifacts = null,
		hasErrors,
		isFirstDaemon = false,
		connectionStatus = 'idle',
		daemonNetworks = [],
		expectedCidr = null,
		onViewDiscovery,
		onAdvanced = null,
		daemonMode = 'daemon_poll',
		daemonName = 'scanopy-daemon',
		logFilePath = '',
		daemonUrl = '',
		provisionedDaemonId = '',
		installReport = null,
		waitProgressing = true,
		onStartWaitingTimeout,
		onProgressComplete,
		onReviewCommands,
		onEnableSelfSigned,
		onCopied,
		offline = false,
		onOfflineChange,
		copiedFolder = false,
		onCopiedFolderChange,
		onCopiedFolderDownloadCopied,
		bundle = null,
		belowCommand,
		installer = { type: 'user' }
	}: Props = $props();

	let command = $derived(install?.command ?? '');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	let serverUrl = $derived(configQuery.data?.public_url ?? '');
	let publicUrlConfigured = $derived(configQuery.data?.public_url_configured ?? false);
	// Offline with no bundle (or no address to reach it at): the choice explains how to add one,
	// and no command shows, since any command here would download from the internet.
	let offlineBlocked = $derived(offline && !offlineCommandsReady(bundle, publicUrlConfigured));
	// The bundle version the commands download, when they come from this server.
	let serverBundleVersion = $derived(
		offline && !offlineBlocked && bundle?.contents.type === 'present'
			? bundle.contents.version
			: null
	);
	let installDescription = $derived(
		copiedFolder
			? daemons_copiedFolder_installDescription()
			: serverBundleVersion
				? daemons_offline_installCommandDescription({ version: serverBundleVersion })
				: daemons_installCommandDescription()
	);

	// MSI support is hidden for now (revisit later) — flip this back on to restore the
	// Windows exe/msi toggle. Nothing else is removed; this just stops OsSelector from
	// rendering the toggle, so windowsMethod stays 'exe' and the MSI download UI is unreachable.
	const WINDOWS_MSI_ENABLED = false;

	// ServerPoll health check
	const healthCheckMutation = useTestReachabilityMutation();
	const retryConnectionMutation = useRetryDaemonConnectionMutation();
	let healthResult = $state<components['schemas']['TestReachabilityResponse'] | null>(null);
	let isCheckingHealth = $state(false);
	let isServerPoll = $derived(installer.type === 'user' && daemonMode === 'server_poll');
	// ServerPoll with no install report: the server's own attempt names why it can't reach the
	// daemon, which replaces the checklist.
	let reachProblem = $derived(
		isServerPoll && !installReport ? (healthResult?.problem ?? null) : null
	);

	async function handleHealthCheck() {
		if (!daemonUrl) return;
		isCheckingHealth = true;
		try {
			const result = await healthCheckMutation.mutateAsync({
				...(provisionedDaemonId ? { daemon_id: provisionedDaemonId } : { url: daemonUrl }),
				check_health: true
			});
			healthResult = result;
			// If reachable and healthy, reset unreachable flag so server resumes polling
			if (result.reachable && result.health && provisionedDaemonId) {
				retryConnectionMutation.mutate(provisionedDaemonId);
				// Start the 60s timeout now that we know the daemon is reachable
				onStartWaitingTimeout?.();
			} else if (!result.reachable) {
				// Health check failed — transition to trouble state for full troubleshooting
				onProgressComplete?.();
			}
		} catch {
			healthResult = { reachable: false, error: 'Failed to test reachability' };
			onProgressComplete?.();
		} finally {
			isCheckingHealth = false;
		}
	}

	// Clear health result when transitioning to connected
	$effect(() => {
		if (connectionStatus === 'connected') {
			healthResult = null;
		}
	});

	// ServerPoll: on entering the wait, ask the server to poll this daemon every few seconds while
	// it is installed, so the install's reports, which the server collects, arrive as they happen.
	let prevConnectionStatus = $state<DaemonConnectionStatus>('idle');
	$effect(() => {
		if (
			prevConnectionStatus !== 'waiting' &&
			connectionStatus === 'waiting' &&
			isServerPoll &&
			provisionedDaemonId
		) {
			retryConnectionMutation.mutate(provisionedDaemonId);
		}
		// Also auto-run on trouble entry (user hit 60s timeout)
		if (
			prevConnectionStatus !== 'trouble' &&
			connectionStatus === 'trouble' &&
			isServerPoll &&
			daemonUrl
		) {
			handleHealthCheck();
		}
		prevConnectionStatus = connectionStatus;
	});

	// ServerPoll waiting state: health check passed = show progress bar
	let serverPollReachable = $derived(
		isServerPoll && healthResult?.reachable === true && healthResult?.health === true
	);

	function handleOsSelect(os: DaemonOS) {
		onOsSelect(os);
		trackEvent('daemon_install_os_selected', { os });
	}

	// MSI download: fetched through our own server so the browser can save it under the
	// per-daemon filename (see downloadDaemonMsi). Falls back to the direct GitHub link (which
	// needs a manual rename) if our server can't reach GitHub.
	let isDownloadingMsi = $state(false);
	let msiNeedsRename = $state(false);

	async function handleDownloadMsi(filename: string) {
		isDownloadingMsi = true;
		try {
			const savedUnderFilename = await downloadDaemonMsi(
				filename,
				artifacts?.msi.download_path ?? null
			);
			msiNeedsRename = !savedUnderFilename;
			trackEvent('daemon_install_msi_downloaded', { renamed: !savedUnderFilename });
		} finally {
			isDownloadingMsi = false;
		}
	}

	function handleCopy() {
		onCopied?.();
	}

	// The `scanopy` CLI saves the host's logs for a bug report. Only an online install that isn't
	// Docker runs the CLI, from npm or its script: Docker runs the daemon image, and an install from the
	// server's bundle runs the daemon binary itself.
	let diagnose = $derived(
		!offline && !(selectedOS === 'linux' && linuxMethod === 'docker')
			? diagnoseCommand('daemon', selectedOS)
			: null
	);

	// Show waiting UI when connection status is not idle
	let showWaitingUI = $derived(connectionStatus !== 'idle');
</script>

<div class="space-y-4">
	{#if showWaitingUI}
		<ConnectionWait
			report={installReport}
			status={connectionStatus}
			progressing={waitProgressing && installer.type === 'user'}
			onTimeout={() => onProgressComplete?.()}
		>
			{#snippet waiting()}
				{#if isServerPoll && (isCheckingHealth || healthResult)}
					<!-- ServerPoll: the result of a reachability test the user ran. -->
					{#if isCheckingHealth}
						<Loader2 class="h-10 w-10 animate-spin text-primary" />
						<p class="text-sm text-secondary">{daemons_troubleshoot_testingConnection()}</p>
					{:else if serverPollReachable}
						<div class="max-w-md text-left">
							<InlineSuccess title={daemons_troubleshoot_reachablePolling()} />
						</div>
					{:else if healthResult}
						<!-- Health check failed -->
						<h3 class="text-base font-semibold text-primary">
							{daemons_troubleshoot_connectionTestFailed()}
						</h3>
						<div class="max-w-md text-left">
							{#if healthResult.reachable}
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
						</div>
						<button
							type="button"
							class="btn-primary text-sm"
							disabled={isCheckingHealth}
							onclick={handleHealthCheck}
						>
							{daemons_troubleshoot_testReachability()}
						</button>
					{/if}
				{:else}
					<Loader2 class="h-10 w-10 animate-spin text-secondary" />
					<div>
						<h3 class="text-base font-semibold text-primary">
							{isServerPoll
								? daemons_troubleshoot_waitingTitleServerPoll()
								: daemons_troubleshoot_waitingTitle()}
						</h3>
						{#if installer.type === 'agent'}
							<p class="mt-1 text-sm text-secondary">{setupWithAi_daemonWaitingDesc()}</p>
						{:else}
							<p class="mt-1 text-sm text-secondary">
								{isServerPoll
									? daemons_troubleshoot_waitingDescServerPoll()
									: daemons_troubleshoot_waitingDesc()}
							</p>
							<p class="mt-1 text-sm text-secondary">{installWait_terminalHint()}</p>
						{/if}
					</div>
					<button
						type="button"
						class="btn-secondary text-sm"
						onclick={() => onProgressComplete?.('troubleshoot')}
					>
						{common_troubleshoot()}
					</button>
				{/if}
				<!-- Install reports paused until the Terms of Service update that allows install reports.
				     With them back, restore the stages in place of the spinner and terminal hint above.
				<div class="w-full max-w-xs text-left">
					<InstallStages target="daemon" report={installReport} {diagnose} />
				</div>
				-->
			{/snippet}
			{#snippet connected()}
				<CheckCircle2 class="h-10 w-10 text-green-400" />
				<div>
					<h3 class="text-base font-semibold text-primary">
						{daemons_troubleshoot_connectedTitle()}
					</h3>
					<p class="mt-1 text-sm text-secondary">
						{daemons_troubleshoot_connectedDesc()}
					</p>
				</div>
				<!-- Once the daemon reports its interfaces, whether it covers the range asked for from
				     subnet create. -->
				{#if expectedCidr && daemonNetworks.length > 0}
					<div class="w-full max-w-md text-left">
						{#if daemonNetworks.some((n) => n.cidr === expectedCidr)}
							<p class="text-sm text-secondary">
								{daemons_connectedCoversCidr({ cidr: expectedCidr })}
							</p>
						{:else}
							<p class="text-sm text-secondary">
								{daemons_connectedMissesCidr({ cidr: expectedCidr })}
							</p>
						{/if}
					</div>
				{/if}
				<div class="flex flex-wrap justify-center gap-2">
					<button type="button" class="btn-primary" onclick={() => onViewDiscovery?.()}>
						{common_viewTopology()}
					</button>
				</div>
				{#if hasEmail && isFirstDaemon}
					<p class="text-sm text-secondary">
						{common_firstDiscoveryEmailHint()}
					</p>
				{/if}
			{/snippet}
			{#snippet trouble()}
				<div class="flex items-center gap-3">
					<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
					<h3 class="text-base font-semibold text-primary">
						{#if isServerPoll}
							{daemons_troubleshoot_troubleTitleServerPoll()}
						{:else}
							{daemons_troubleshoot_troubleTitle()}
						{/if}
					</h3>
				</div>
				<!-- A reported stage says how far the install got and, if it stopped, why. With none, the
				     install couldn't reach the server, so the checklist and its logs command take over. -->
				{#if installReport}
					<InstallStages
						target="daemon"
						report={installReport}
						diagnose={installer.type === 'user' ? diagnose : diagnoseCommand('daemon', null)}
					/>
				{/if}
				{#if installer.type === 'agent'}
					<AgentTroubleshooting
						step="agent-install"
						target="daemon"
						onManual={installer.onManual}
					/>
				{:else if isServerPoll && !installReport && isCheckingHealth && !healthResult}
					<!-- The reachability test that entering this state runs: its answer replaces the
					     checklist, so the checklist would only flash until it lands. -->
					<div class="flex items-center gap-2">
						<Loader2 class="h-4 w-4 animate-spin text-primary" />
						<p class="text-sm text-secondary">{daemons_troubleshoot_testingConnection()}</p>
					</div>
				{:else if reachProblem}
					<InlineDanger
						title={daemonReachProblems.getName(reachProblem)}
						body={daemonReachProblems.getDescription(reachProblem)}
					/>
					<button
						type="button"
						class="btn-secondary self-start text-sm"
						disabled={isCheckingHealth}
						onclick={handleHealthCheck}
					>
						{daemons_troubleshoot_testReachability()}
					</button>
					<!-- The daemon answered a test: the server connects at its next poll, so the checklist would
				     only flash until it does. -->
				{:else if serverPollReachable}
					<InlineSuccess title={daemons_troubleshoot_reachablePolling()} />
				{:else if connectionChecklist(installReport) !== 'none'}
					<TroubleshootingChecklist
						scope={connectionChecklist(installReport)}
						install={{ diagnose }}
						mode={isServerPoll ? 'server_poll' : 'daemon_poll'}
						{serverUrl}
						{daemonUrl}
						{daemonName}
						{selectedOS}
						{linuxMethod}
						{logFilePath}
						onHealthCheck={handleHealthCheck}
						{isCheckingHealth}
						{healthResult}
						{onReviewCommands}
						{onEnableSelfSigned}
					/>
				{/if}
			{/snippet}
		</ConnectionWait>
	{:else}
		<!-- Normal install commands view -->
		{#if hasErrors}
			<InlineWarning
				title={daemons_fixValidationErrors()}
				body={daemons_fixValidationErrorsBody()}
			/>
		{:else}
			{#snippet internetAccess()}
				{#if onOfflineChange}
					<InternetAccessControl
						{offline}
						{onOfflineChange}
						airGappedOffered={!!bundle}
						{copiedFolder}
						{onCopiedFolderChange}
					/>
				{/if}
			{/snippet}
			<OsSelector
				{selectedOS}
				onOsSelect={handleOsSelect}
				showOs={false}
				controls={onOfflineChange && (bundle || onCopiedFolderChange) ? internetAccess : undefined}
				{linuxMethod}
				onLinuxMethodChange={(method) => onLinuxMethodChange?.(method)}
				{windowsMethod}
				onWindowsMethodChange={WINDOWS_MSI_ENABLED
					? (method) => onWindowsMethodChange?.(method)
					: undefined}
			>
				{#snippet afterLabel()}
					<DocsHint
						text={daemons_docsMultiVlan()}
						href="https://scanopy.net/docs/plan-your-deployment/daemons/"
						linkText={daemons_docsMultiVlanLinkText()}
					/>
				{/snippet}
				{#snippet afterButtons()}
					<div class="flex items-center gap-2">
						{#if onAdvanced}
							<button
								type="button"
								class="btn-secondary h-10 shrink-0 text-sm"
								data-tooltip={daemons_advancedTooltip()}
								use:tooltip
								onclick={onAdvanced}
							>
								<SlidersHorizontal class="h-4 w-4" />
								<span class="hidden sm:inline">{common_advanced()}</span>
							</button>
						{/if}
					</div>
				{/snippet}
				{#if onOfflineChange}
					<OfflineInstallChoice {offline} {bundle} publicUrl={serverUrl} {publicUrlConfigured} />
				{/if}
				{#if copiedFolder && artifacts?.copied_folder}
					<CopiedFolderSteps
						download={selectedOS === 'windows'
							? artifacts.copied_folder.windows
							: artifacts.copied_folder.unix}
						windows={selectedOS === 'windows'}
						installRequires={[]}
						copyStep={daemons_copiedFolder_copyStep()}
						installLabel={selectedOS === 'windows'
							? daemons_copiedFolder_installLabelWindows()
							: daemons_copiedFolder_installLabel()}
						target="daemon"
						report={installReport}
						onDownloadCopied={onCopiedFolderDownloadCopied}
					/>
				{/if}
				{#if offlineBlocked}
					<!-- OfflineInstallChoice says how to add the bundle. -->
				{:else if !command}
					<!-- The command for a new Internet access choice is on its way. -->
					<Loading />
				{:else if selectedOS === 'linux'}
					{#if linuxMethod === 'binary'}
						<p class="text-sm text-secondary">
							{installDescription}
						</p>
						<CodeContainer
							showLineNumbers={false}
							language="bash"
							expandable={false}
							maxHeight=""
							code={command}
							onCopy={() => handleCopy()}
							preventSelect={true}
						/>
					{:else if linuxMethod === 'docker'}
						<p class="text-sm text-secondary">
							{serverBundleVersion
								? daemons_offline_dockerInstallCommandDescription({
										version: serverBundleVersion
									})
								: daemons_dockerInstallCommandDescription()}
						</p>
						<CodeContainer
							showLineNumbers={false}
							language="bash"
							expandable={false}
							maxHeight=""
							code={command}
							onCopy={() => handleCopy()}
							preventSelect={true}
						/>
					{/if}
				{:else if selectedOS === 'macos'}
					<p class="text-sm text-secondary">
						{installDescription}
					</p>
					<CodeContainer
						showLineNumbers={false}
						language="bash"
						expandable={false}
						maxHeight=""
						code={command}
						onCopy={() => handleCopy()}
						preventSelect={true}
					/>
				{:else if selectedOS === 'windows'}
					<!-- Hidden until OSSign signing is provisioned in the release workflow (release.yml).
					<DocsHint
						text={daemons_docsMsiSigning()}
						href="https://ossign.org"
						linkText={common_ossign()}
					/>
					-->
					{#if windowsMethod === 'exe'}
						<!-- Every command registers a service, which needs administrator rights. With a copied
						     folder, the label of step 3 says so. -->
						<p class="text-sm text-secondary">
							{copiedFolder ? '' : daemons_windowsRunAsAdministrator()}
							{installDescription}
						</p>
						<CodeContainer
							showLineNumbers={false}
							language="powershell"
							expandable={false}
							maxHeight=""
							code={command}
							onCopy={() => handleCopy()}
							preventSelect={true}
						/>
					{:else if artifacts?.msi.filename}
						<div class="flex flex-wrap items-center gap-2">
							<button
								type="button"
								class="btn-secondary inline-flex items-center gap-1"
								disabled={isDownloadingMsi}
								onclick={() => handleDownloadMsi(artifacts.msi.filename)}
							>
								{#if isDownloadingMsi}
									<Loader2 class="h-4 w-4 animate-spin" />
								{:else}
									<Download class="h-4 w-4" />
								{/if}
								{daemons_msiDownloadButton()}
							</button>
							<span class="font-mono text-xs text-secondary">{artifacts.msi.filename}</span>
						</div>
						{#if msiNeedsRename}
							<p class="text-xs text-tertiary">
								{daemons_msiRenameHint({ filename: artifacts.msi.filename })}
							</p>
						{/if}
						{#if artifacts.msi.omitted_config_keys.length > 0}
							<InlineWarning
								title={daemons_msiOmittedConfigTitle()}
								body={daemons_msiOmittedConfigBody({
									keys: artifacts.msi.omitted_config_keys.join(', ')
								})}
							/>
						{/if}
					{/if}
				{:else if selectedOS === 'freebsd'}
					<p class="text-sm text-secondary">
						{installDescription}
					</p>
					<CodeContainer
						showLineNumbers={false}
						language="bash"
						expandable={false}
						maxHeight=""
						code={command}
						onCopy={() => handleCopy()}
						preventSelect={true}
					/>
				{/if}
				{#if install?.canSwitch && !offlineBlocked}
					<InstallCliSwitch cli={install.cli} os={selectedOS} onSwitch={onCliSwitch} />
				{/if}
				{@render belowCommand?.()}
			</OsSelector>
		{/if}
	{/if}
</div>

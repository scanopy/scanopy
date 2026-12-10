<script lang="ts" module>
	import type { ServerOs } from '#lib/features/billing/queries.ts';

	/** Asks the running server which edition it runs as and why its last check-in failed. */
	const VERIFY_COMMAND =
		'curl -s http://localhost:60072/api/config | grep -oE \'"(deployment_type|license_status|license_problem)":("[^"]*"|null)\'';
	/** The same check in PowerShell, as the Windows install command ends with it. */
	const WINDOWS_VERIFY_COMMAND =
		'[regex]::Matches((Invoke-WebRequest -UseBasicParsing -Uri http://127.0.0.1:60072/api/config).Content, \'"(deployment_type|license_status|license_problem)":("[^"]*"|null)\') | ForEach-Object Value';

	export function verifyCommand(os: ServerOs): string {
		return os === 'windows' ? WINDOWS_VERIFY_COMMAND : VERIFY_COMMAND;
	}
</script>

<script lang="ts">
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import TroubleshootingPanel from '#lib/shared/components/setup/TroubleshootingPanel.svelte';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import { Bug } from '@lucide/svelte';
	import {
		LICENSE_PROBLEMS,
		licenseProblemExternalLinks,
		licenseProblemMessage
	} from '../license-problem';
	import MessageWithSlots from '#lib/shared/components/data/MessageWithSlots.svelte';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import type { ServerInstallMethod } from '#lib/features/billing/queries.ts';
	import {
		common_error,
		common_fix,
		common_troubleshooting,
		support_reportBug,
		support_reportBugNotListed,
		license_problem_licenseLinkText,
		license_problem_plansLinkText,
		settings_serverSetup_checkEditionCompose,
		settings_serverSetup_checkEditionWindows,
		settings_serverSetup_checkEditionBinary,
		settings_serverSetup_checkEditionLabel,
		settings_serverSetup_checkKeyDesc,
		settings_serverSetup_checkKeyLabel,
		settings_serverSetup_checkLogsDesc,
		settings_serverSetup_checkLogsLabel,
		settings_serverSetup_checkReachDesc,
		settings_serverSetup_checkReachLabel,
		settings_serverSetup_problemsIntro,
		settings_serverSetup_troubleshootingHint,
		support_serverGuideDesc
	} from '#lib/paraglide/messages.js';

	/**
	 * Why a server hasn't checked in. Cloud sees nothing until a check-in arrives, so the checks
	 * ask the server: its public config reports the edition it runs as and the problem its last
	 * check-in hit, which the table below explains.
	 */
	// An air-gapped server never checks in and can't reach Scanopy Cloud, so that check is left out.
	let { method, os, airGapped }: { method: ServerInstallMethod; os: ServerOs; airGapped: boolean } =
		$props();

	const COMPOSE = 'docker compose -f docker-compose.commercial.yml';
	const WINDOWS_ENV_FILE = '$env:ProgramData\\Scanopy\\server.env';

	let compose = $derived(method === 'compose');
	let windows = $derived(os === 'windows');
	let keyCommand = $derived(
		compose
			? `${COMPOSE} exec server printenv SCANOPY_LICENSE_KEY | cut -c1-12`
			: windows
				? `Select-String -Path "${WINDOWS_ENV_FILE}" -Pattern '^SCANOPY_LICENSE_KEY=.{12}' | ForEach-Object { $_.Matches.Value }`
				: 'sudo grep -o "^SCANOPY_LICENSE_KEY=.\\{12\\}" /etc/scanopy/server.env'
	);
	let logsCommand = $derived(
		compose
			? `${COMPOSE} logs server | grep -i license`
			: windows
				? 'Select-String -Path "$env:ProgramData\\Scanopy\\server.log" -Pattern license'
				: 'sudo journalctl -u scanopy-server | grep -i license'
	);
	// The end of the whole server log for a bug report, not only its license lines.
	let bugReportPrint = $derived(
		compose
			? `${COMPOSE} logs server --tail 200`
			: windows
				? 'Get-Content "$env:ProgramData\\Scanopy\\server.log" -Tail 200'
				: 'sudo journalctl -u scanopy-server -n 200 --no-pager'
	);
	let reportingBug = $state(false);

	let reachCommand = $derived(
		windows
			? 'Invoke-WebRequest -UseBasicParsing -Method Head -Uri https://app.scanopy.net/api/health'
			: 'curl -sI https://app.scanopy.net/api/health'
	);

	let checked = $state<Record<string, boolean>>({});
	// Which checks people tick shows where a server that never checked in got stuck.
	function toggle(id: string) {
		checked[id] = !checked[id];
		if (checked[id]) {
			trackEvent('server_setup_troubleshooting_checked', {
				item: id,
				method,
				os,
				air_gapped: airGapped
			});
		}
	}
</script>

<TroubleshootingPanel
	guide={{
		url: docsUrl('/docs/troubleshooting/self-hosted-server/?edition=commercial'),
		description: support_serverGuideDesc()
	}}
>
	<ChecklistItem
		label={settings_serverSetup_checkEditionLabel()}
		checked={!!checked['edition']}
		onToggle={() => toggle('edition')}
	>
		{#snippet detail()}
			<CopyableValue variant="inline" value={verifyCommand(os)} />
			<p class="text-sm text-tertiary">
				{compose
					? settings_serverSetup_checkEditionCompose()
					: windows
						? settings_serverSetup_checkEditionWindows()
						: settings_serverSetup_checkEditionBinary()}
			</p>
		{/snippet}
	</ChecklistItem>

	<ChecklistItem
		label={settings_serverSetup_checkKeyLabel()}
		checked={!!checked['key']}
		onToggle={() => toggle('key')}
	>
		{#snippet detail()}
			<p class="text-sm text-tertiary">{settings_serverSetup_checkKeyDesc()}</p>
			<CopyableValue variant="inline" value={keyCommand} />
		{/snippet}
	</ChecklistItem>

	{#if !airGapped}
		<ChecklistItem
			label={settings_serverSetup_checkReachLabel()}
			checked={!!checked['reach']}
			onToggle={() => toggle('reach')}
		>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{settings_serverSetup_checkReachDesc()}</p>
				<CopyableValue variant="inline" value={reachCommand} />
			{/snippet}
		</ChecklistItem>
	{/if}

	<ChecklistItem
		label={settings_serverSetup_checkLogsLabel()}
		checked={!!checked['logs']}
		onToggle={() => toggle('logs')}
	>
		{#snippet detail()}
			<p class="text-sm text-tertiary">{settings_serverSetup_checkLogsDesc()}</p>
			<CopyableValue variant="inline" value={logsCommand} />

			<div class="mt-3">
				<p class="text-sm font-medium text-secondary">{settings_serverSetup_problemsIntro()}</p>
				<div class="mt-1 overflow-x-auto">
					<table class="w-full min-w-md text-xs text-tertiary">
						<thead>
							<tr class="border-b border-gray-200 text-left text-secondary dark:border-gray-700">
								<th class="pr-3 pb-1 font-medium">{common_error()}</th>
								<th class="pb-1 font-medium">{common_fix()}</th>
							</tr>
						</thead>
						<tbody
							class="[&>tr:nth-child(even)]:bg-gray-50 dark:[&>tr:nth-child(even)]:bg-gray-800/30"
						>
							{#each LICENSE_PROBLEMS as problem (problem)}
								<tr>
									<td class="py-1.5 pr-3 font-mono">{problem}</td>
									<td class="py-1.5">
										<MessageWithSlots text={licenseProblemMessage(problem)} part={problemLink} />
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</div>
			<DocsHint
				text={settings_serverSetup_troubleshootingHint()}
				href={docsUrl('/docs/troubleshooting/self-hosted-server/?edition=commercial')}
				linkText={common_troubleshooting()}
			/>
			<div class="mt-3 flex flex-wrap items-center gap-2">
				<p class="text-sm text-tertiary">{support_reportBugNotListed()}</p>
				<button
					type="button"
					class="btn-secondary flex items-center gap-1 py-1 text-xs"
					onclick={() => (reportingBug = true)}
				>
					<Bug class="h-3.5 w-3.5 shrink-0" />
					{support_reportBug()}
				</button>
			</div>
		{/snippet}
	</ChecklistItem>
</TroubleshootingPanel>

<ReportBugModal
	daemonId={null}
	log={{ os, print: bugReportPrint }}
	server={{ os, method }}
	isOpen={reportingBug}
	onClose={() => (reportingBug = false)}
/>

<!-- In Scanopy Cloud the license and the plan picker are here, so those open in place. -->
{#snippet problemLink(key: string)}
	{@const external = licenseProblemExternalLinks()[key]}
	{#if key === 'license'}
		<button
			type="button"
			class="text-link underline hover:no-underline"
			onclick={() => openModal('settings', { tab: 'license' })}
			>{license_problem_licenseLinkText()}</button
		>
	{:else if key === 'plans'}
		<button
			type="button"
			class="text-link underline hover:no-underline"
			onclick={() =>
				triggerUpgrade({ source: 'server_setup', surface: 'server_setup', hosting: 'self_hosted' })}
			>{license_problem_plansLinkText()}</button
		>
	{:else if external}
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		<a
			href={external.href}
			target="_blank"
			rel="external noopener noreferrer"
			class="text-link underline hover:no-underline">{external.label}</a
		>
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	{/if}
{/snippet}

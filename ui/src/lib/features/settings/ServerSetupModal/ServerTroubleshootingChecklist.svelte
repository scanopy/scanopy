<script lang="ts">
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import TroubleshootingCheckRow from '#lib/shared/components/setup/TroubleshootingCheckRow.svelte';
	import TroubleshootingPanel from '#lib/shared/components/setup/TroubleshootingPanel.svelte';
	import {
		checksFor,
		type CheckHost,
		type TroubleshootingCheck
	} from '#lib/shared/components/setup/troubleshooting-checks.ts';
	import { diagnoseCommands, type CliSource } from '#lib/shared/components/setup/setup-method.ts';
	import ReportBugModal from '#lib/shared/components/layout/ReportBugModal.svelte';
	import {
		licenseProblemExternalLinks,
		licenseProblemMessage,
		type LicenseProblem
	} from '../license-problem';
	import MessageWithSlots from '#lib/shared/components/data/MessageWithSlots.svelte';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import { licenseProblems } from '#lib/shared/stores/metadata.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import type { InstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
	import {
		common_error,
		common_fix,
		common_troubleshooting,
		support_reportBugNotListedBelow,
		license_problem_licenseLinkText,
		license_problem_plansLinkText,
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
	interface Props {
		method: InstallMethod;
		os: ServerOs;
		airGapped: boolean;
		/** Where the install got the CLI from, when that's known. */
		cli?: CliSource | null;
	}

	let { method, os, airGapped, cli = null }: Props = $props();

	const COMPOSE = 'docker compose -f docker-compose.commercial.yml';

	/** The name each check's analytics event has always used. The daemon's checks send none. */
	const ANALYTICS_ITEMS = {
		daemon_running: null,
		daemon_listening: null,
		daemon_firewall: null,
		server_reaches_daemon: null,
		daemon_reaches_server: null,
		daemon_logs: null,
		server_edition: 'edition',
		server_key: 'key',
		server_reaches_cloud: 'reach',
		server_logs: 'logs'
	} as const satisfies Record<TroubleshootingCheck, string | null>;

	let checks = $derived(
		checksFor('server').filter((check) => !(airGapped && check === 'server_reaches_cloud'))
	);
	let host = $derived<CheckHost>(
		method !== 'compose' ? os : os === 'windows' ? 'docker_windows' : 'docker'
	);

	// The end of the whole server log for a bug report, not only its license lines.
	let bugReportPrint = $derived(
		method === 'compose'
			? `${COMPOSE} logs server --tail 200`
			: os === 'windows'
				? 'Get-Content "$env:ProgramData\\Scanopy\\server.log" -Tail 200'
				: 'sudo journalctl -u scanopy-server -n 200 --no-pager'
	);
	let reportingBug = $state(false);

	let checked = $state<Partial<Record<TroubleshootingCheck, boolean>>>({});
	// Which checks people tick shows where a server that never checked in got stuck.
	function toggle(check: TroubleshootingCheck) {
		checked[check] = !checked[check];
		if (checked[check]) {
			trackEvent('server_setup_troubleshooting_checked', {
				item: ANALYTICS_ITEMS[check],
				method,
				os,
				air_gapped: airGapped
			});
		}
	}
</script>

<TroubleshootingPanel
	onReportBug={() => (reportingBug = true)}
	guide={{
		url: docsUrl('/docs/troubleshooting/self-hosted-server/?edition=commercial'),
		description: support_serverGuideDesc()
	}}
	install={{ diagnose: diagnoseCommands('server', os, cli) }}
	commands="inline"
>
	{#each checks as check (check)}
		<TroubleshootingCheckRow
			{check}
			{host}
			commands="inline"
			checked={!!checked[check]}
			onToggle={() => toggle(check)}
		>
			{#if check === 'server_logs'}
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
								{#each licenseProblems.getItems() as { id } (id)}
									<tr>
										<td class="py-1.5 pr-3 font-mono">{id}</td>
										<td class="py-1.5">
											<MessageWithSlots
												text={licenseProblemMessage(id as LicenseProblem)}
												part={problemLink}
											/>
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
				<p class="mt-3 text-sm text-tertiary">{support_reportBugNotListedBelow()}</p>
			{/if}
		</TroubleshootingCheckRow>
	{/each}
</TroubleshootingPanel>

<ReportBugModal
	context={{ type: 'Server', os, method, print: bugReportPrint }}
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
			onclick={() => openModal('settings', { tab: 'billing' })}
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

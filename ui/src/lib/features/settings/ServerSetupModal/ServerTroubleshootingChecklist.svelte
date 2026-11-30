<script lang="ts" module>
	/** Asks the running server which edition it runs as and why its last check-in failed. */
	export const VERIFY_COMMAND =
		'curl -s http://localhost:60072/api/config | grep -oE \'"(deployment_type|license_status|license_problem)":("[^"]*"|null)\'';
</script>

<script lang="ts">
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import TroubleshootingPanel from '#lib/shared/components/setup/TroubleshootingPanel.svelte';
	import { LICENSE_PROBLEMS, licenseProblemMessage } from '../license-problem';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import type { ServerInstallMethod } from '#lib/features/billing/queries.ts';
	import {
		common_error,
		common_fix,
		common_troubleshooting,
		settings_serverSetup_checkEditionCompose,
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
	let { method, airGapped }: { method: ServerInstallMethod; airGapped: boolean } = $props();

	const COMPOSE = 'docker compose -f docker-compose.commercial.yml';
	const REACH_COMMAND = 'curl -sI https://app.scanopy.net/api/health';

	let compose = $derived(method === 'compose');
	let keyCommand = $derived(
		compose
			? `${COMPOSE} exec server printenv SCANOPY_LICENSE_KEY | cut -c1-12`
			: 'sudo grep -o "^SCANOPY_LICENSE_KEY=.\\{12\\}" /etc/scanopy/server.env'
	);
	let logsCommand = $derived(
		compose
			? `${COMPOSE} logs server | grep -i license`
			: 'sudo journalctl -u scanopy-server | grep -i license'
	);

	let checked = $state<Record<string, boolean>>({});
	function toggle(id: string) {
		checked[id] = !checked[id];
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
			<CopyableValue variant="inline" value={VERIFY_COMMAND} />
			<p class="text-sm text-tertiary">
				{compose
					? settings_serverSetup_checkEditionCompose()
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
				<CopyableValue variant="inline" value={REACH_COMMAND} />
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
									<td class="py-1.5">{licenseProblemMessage(problem)}</td>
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
		{/snippet}
	</ChecklistItem>
</TroubleshootingPanel>

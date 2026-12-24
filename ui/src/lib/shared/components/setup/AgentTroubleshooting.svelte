<script lang="ts">
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import TroubleshootingPanel from '#lib/shared/components/setup/TroubleshootingPanel.svelte';
	import type { AgentStep, SetupTarget } from '#lib/shared/components/setup/setup-method.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import {
		setupWithAi_guideDesc,
		setupWithAi_helpNoAgentDesc,
		setupWithAi_helpNoAgentLabel,
		setupWithAi_helpStoppedDesc,
		setupWithAi_helpStoppedLabel,
		setupWithAi_helpWithoutAgentLabel,
		setupWithAi_manualDaemonDescription,
		setupWithAi_manualServerDescription,
		setupWithAi_manualTitle
	} from '#lib/paraglide/messages.js';

	/**
	 * Why a setup by an agent stopped. The command contacts Scanopy before it looks for agents, so
	 * until then only its terminal knows. The daemon's and server's own checklists need the OS and
	 * method of the install, which the agent chose.
	 */
	interface Props {
		step: AgentStep;
		target: SetupTarget;
		/** Leaves the agent for the manual steps. */
		onManual: () => void;
	}

	let { step, target, onManual }: Props = $props();

	let checked = $state({ noAgent: false, stopped: false, manual: false });
</script>

<TroubleshootingPanel
	guide={{ url: docsUrl('/docs/troubleshooting/ai-agent/'), description: setupWithAi_guideDesc() }}
	install={step === 'agent' ? { diagnose: null } : undefined}
>
	{#if step === 'agent-install'}
		<ChecklistItem
			label={setupWithAi_helpNoAgentLabel()}
			checked={checked.noAgent}
			onToggle={() => (checked.noAgent = !checked.noAgent)}
		>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{setupWithAi_helpNoAgentDesc()}</p>
			{/snippet}
		</ChecklistItem>
		<ChecklistItem
			label={setupWithAi_helpStoppedLabel()}
			checked={checked.stopped}
			onToggle={() => (checked.stopped = !checked.stopped)}
		>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{setupWithAi_helpStoppedDesc()}</p>
			{/snippet}
		</ChecklistItem>
	{/if}
	<ChecklistItem
		label={setupWithAi_helpWithoutAgentLabel()}
		checked={checked.manual}
		onToggle={() => (checked.manual = !checked.manual)}
	>
		{#snippet detail()}
			<p class="text-sm text-tertiary">
				{target === 'server'
					? setupWithAi_manualServerDescription()
					: setupWithAi_manualDaemonDescription()}
			</p>
			<button type="button" class="btn-secondary text-sm" onclick={onManual}>
				{setupWithAi_manualTitle()}
			</button>
		{/snippet}
	</ChecklistItem>
</TroubleshootingPanel>

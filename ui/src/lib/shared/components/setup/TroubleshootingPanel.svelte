<script lang="ts">
	import type { DiagnoseCommands } from '#lib/shared/components/setup/setup-method.ts';
	import type { Snippet } from 'svelte';
	import SupportOptions from '#lib/features/support/SupportOptions.svelte';
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import {
		daemons_troubleshoot_followSteps,
		daemons_troubleshoot_stillStuck,
		daemons_troubleshoot_stillStuckDesc,
		installCheck_diagnoseDesc,
		installCheck_diagnoseEitherDesc,
		installCheck_terminalDesc,
		installCheck_terminalLabel
	} from '#lib/paraglide/messages.js';

	/**
	 * The frame of an install flow's troubleshooting: an intro, the caller's checklist rows
	 * (`ChecklistItem`s), and the support options at the end. The intro and footer read the same
	 * for anything installed, so they keep the daemon checklist's text.
	 */
	let {
		children,
		guide,
		onReportBug,
		install,
		commands = 'block'
	}: {
		children: Snippet;
		/** The docs the support options link first, when not the daemon setup guide. */
		guide?: { url: string; description: string };
		/** Opens the bug report that copies the log, from the Report a Bug option. */
		onReportBug?: () => void;
		/**
		 * The thing troubleshot was installed from a terminal and hasn't connected yet, so the first
		 * row points at what that terminal printed. `diagnose` saves the host's logs, where the
		 * install used the CLI: two commands when it isn't known which one the host can run.
		 */
		install?: { diagnose: DiagnoseCommands | null };
		/** How the commands are drawn, as in the caller's own rows. */
		commands?: 'block' | 'inline';
	} = $props();

	let terminalChecked = $state(false);
</script>

<div class="card-static card divide-y divide-gray-200 dark:divide-gray-700">
	<p class="pb-3 text-sm text-secondary">{daemons_troubleshoot_followSteps()}</p>

	{#if install}
		<ChecklistItem
			label={installCheck_terminalLabel()}
			checked={terminalChecked}
			onToggle={() => (terminalChecked = !terminalChecked)}
		>
			{#snippet detail()}
				<p class="text-sm text-tertiary">{installCheck_terminalDesc()}</p>
				{#if install.diagnose}
					<p class="mt-2 text-sm text-tertiary">
						{install.diagnose.commands.length > 1
							? installCheck_diagnoseEitherDesc()
							: installCheck_diagnoseDesc()}
					</p>
					<div class="flex flex-col items-start gap-2">
						{#each install.diagnose.commands as command (command)}
							<CopyableValue variant={commands} value={command} />
						{/each}
					</div>
				{/if}
			{/snippet}
		</ChecklistItem>
	{/if}

	{@render children()}

	<div class="pt-3">
		<h3 class="text-sm font-semibold text-primary">{daemons_troubleshoot_stillStuck()}</h3>
		<p class="mt-0.5 text-xs text-tertiary">{daemons_troubleshoot_stillStuckDesc()}</p>
		<div class="mt-3">
			<SupportOptions isTroubleshooting={true} {guide} {onReportBug} />
		</div>
	</div>
</div>

<script lang="ts">
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import { detectOS, type DaemonOS } from '#lib/features/daemons/utils.ts';
	import { setupWithAi_installTitle } from '#lib/paraglide/messages.js';

	/** A text for a terminal on macOS or Linux, and its counterpart for PowerShell. */
	interface PerShell {
		unix: string;
		windows: string;
	}

	/** The command that connects an AI agent, for the OS of the computer the agent runs on. */
	interface Props {
		commands: PerShell;
		/** Where to run the command, and what it does. */
		hints: PerShell;
		onCopy?: () => void;
	}

	let { commands, hints, onCopy }: Props = $props();

	// The computer the agent runs on can differ from the one being set up.
	let os = $state<DaemonOS>(detectOS());
	let shell = $derived<keyof PerShell>(os === 'windows' ? 'windows' : 'unix');
</script>

<div>
	<h3 class="text-base font-semibold text-primary">{setupWithAi_installTitle()}</h3>
	<p class="mt-1 text-sm text-secondary">{hints[shell]}</p>
</div>
<OsSelector
	osOptions={['macos', 'linux', 'windows']}
	selectedOS={os}
	onOsSelect={(value) => (os = value)}
	showMethods={false}
/>
<CodeContainer
	language={shell === 'windows' ? 'powershell' : 'bash'}
	expandable={false}
	maxHeight=""
	showLineNumbers={false}
	code={commands[shell]}
	{onCopy}
/>

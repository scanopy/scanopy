<script lang="ts">
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import { detectOS, type DaemonOS } from '#lib/features/daemons/utils.ts';
	import { shellOf, type PerShell } from '#lib/shared/components/setup/setup-method.ts';

	/** The command that connects an AI agent, for the OS of the computer the agent runs on. */
	interface Props {
		commands: PerShell;
		/** Where to run the command, and what it does. */
		hints: PerShell;
		os?: DaemonOS;
		onCopy?: () => void;
	}

	let { commands, hints, os = $bindable(detectOS()), onCopy }: Props = $props();

	let shell = $derived(shellOf(os));
</script>

<OsSelector
	osOptions={['macos', 'linux', 'windows']}
	selectedOS={os}
	onOsSelect={(value) => (os = value)}
	showMethods={false}
/>
<p class="text-sm text-secondary">{hints[shell]}</p>
<CodeContainer
	language={shell === 'windows' ? 'powershell' : 'bash'}
	expandable={false}
	maxHeight=""
	showLineNumbers={false}
	code={commands[shell]}
	{onCopy}
	preventSelect={true}
/>

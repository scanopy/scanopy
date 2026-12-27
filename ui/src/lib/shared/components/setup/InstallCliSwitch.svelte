<script lang="ts">
	import type { CliSource } from '#lib/shared/components/setup/setup-method.ts';
	import type { DaemonOS } from '#lib/features/daemons/utils.ts';
	import {
		installCli_needsNode,
		installCli_noNode,
		installCli_noNodeWindows,
		installCli_useNpm,
		installCli_useScript
	} from '#lib/paraglide/messages.js';

	/**
	 * Under an install command: what the npm command needs, and the way to the command that gets the
	 * CLI from the other source.
	 */
	interface Props {
		cli: CliSource;
		/** The OS the command is for. */
		os: DaemonOS;
		/** Left out where the command has no other source. */
		onSwitch?: (cli: CliSource) => void;
	}

	let { cli, os, onSwitch }: Props = $props();
</script>

{#snippet switchTo(source: CliSource, label: string)}
	<button type="button" class="text-link hover:underline" onclick={() => onSwitch?.(source)}
		>{label}</button
	>
{/snippet}

<p class="text-sm text-secondary">
	{#if cli === 'npm'}
		{installCli_needsNode()}
		{#if onSwitch}
			{os === 'windows' ? installCli_noNodeWindows() : installCli_noNode()}
			{@render switchTo('script', installCli_useScript())}
		{/if}
	{:else if onSwitch}
		{@render switchTo('npm', installCli_useNpm())}
	{/if}
</p>

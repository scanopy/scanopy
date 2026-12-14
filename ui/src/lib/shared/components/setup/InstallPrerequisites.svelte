<script lang="ts">
	import { ExternalLink } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import { installPrerequisites, installPurposes } from '#lib/shared/stores/metadata.ts';
	import {
		settings_serverSetup_beforeYouStart,
		settings_serverSetup_archCheck,
		settings_serverSetup_dockerInstallGuide,
		settings_serverSetup_dockerLinuxNote,
		settings_serverSetup_dockerMacNote,
		settings_serverSetup_dockerWindowsNote,
		settings_serverSetup_prerequisiteOnDownloadMachine,
		settings_serverSetup_prerequisiteOnServer
	} from '#lib/paraglide/messages.js';

	type InstallRequirement = components['schemas']['InstallRequirement'];
	type HostCheck = components['schemas']['HostCheck'];

	/** What each machine needs installed before its command runs, shown ahead of the commands. */
	interface Props {
		/** What the machine running the download needs. */
		prepare: InstallRequirement[];
		/** What the host running the install needs. */
		install: InstallRequirement[];
		/** The commands run on Windows, where Docker Desktop needs WSL2. */
		windows: boolean;
		/** Run on the server before the download, to catch a download for another architecture. */
		archCheck?: HostCheck | null;
	}

	let { prepare, install, windows, archCheck = null }: Props = $props();
	// The check's sentence, split around the command and what it prints, which show as code.
	const [beforeCommand, afterCommand = ''] = settings_serverSetup_archCheck().split('%command%');
	const [beforeExpected, afterExpected = ''] = afterCommand.split('%expected%');

	let items = $derived([
		...prepare.map(({ prerequisite, purpose }) => ({
			id: `prepare-${prerequisite}`,
			prerequisite,
			purpose,
			line: settings_serverSetup_prerequisiteOnDownloadMachine({
				name: installPrerequisites.getName(prerequisite)
			})
		})),
		...install.map(({ prerequisite, purpose }) => ({
			id: `install-${prerequisite}`,
			prerequisite,
			purpose,
			line: settings_serverSetup_prerequisiteOnServer({
				name: installPrerequisites.getName(prerequisite)
			})
		}))
	]);
	// Every prerequisite is Docker in some form, so the OS notes apply to each.
	let osNotes = $derived(
		windows
			? [settings_serverSetup_dockerWindowsNote()]
			: [settings_serverSetup_dockerMacNote(), settings_serverSetup_dockerLinuxNote()]
	);
</script>

{#if items.length > 0 || archCheck}
	<div class="space-y-2">
		<p class="text-sm font-medium text-primary">{settings_serverSetup_beforeYouStart()}</p>
		{#if archCheck}
			<p class="text-sm text-secondary">
				{beforeCommand}<code class="font-mono">{archCheck.command}</code>{beforeExpected}<code
					class="font-mono">{archCheck.expected}</code
				>{afterExpected}
			</p>
		{/if}
		<!-- What each one is for in this install, then how to get it. -->
		{#each items as { id, prerequisite, purpose, line } (id)}
			<p class="text-sm text-secondary">
				{line}
				{installPurposes.getDescription(purpose)}
				{installPrerequisites.getDescription(prerequisite)}
				<a
					href={installPrerequisites.getMetadata(prerequisite)?.docs_url}
					target="_blank"
					rel="external noopener noreferrer"
					class="text-link hover:underline"
					>{settings_serverSetup_dockerInstallGuide()}<ExternalLink
						class="ml-0.5 inline h-3 w-3"
					/></a
				>
			</p>
		{/each}
		{#if items.length > 0}
			<ul class="list-disc space-y-1 pl-5 text-sm text-tertiary">
				{#each osNotes as note, i (i)}
					<li>{note}</li>
				{/each}
			</ul>
		{/if}
	</div>
{/if}

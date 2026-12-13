<script lang="ts">
	import { ExternalLink } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import { installPrerequisites } from '#lib/shared/stores/metadata.ts';
	import {
		settings_serverSetup_beforeYouStart,
		settings_serverSetup_dockerInstallGuide,
		settings_serverSetup_dockerLinuxNote,
		settings_serverSetup_dockerMacNote,
		settings_serverSetup_dockerWindowsNote,
		settings_serverSetup_prerequisiteOnDownloadMachine,
		settings_serverSetup_prerequisiteOnServer
	} from '#lib/paraglide/messages.js';

	type InstallPrerequisite = components['schemas']['InstallPrerequisite'];

	/** What each machine needs installed before its command runs, shown ahead of the commands. */
	interface Props {
		/** What the machine running the download needs. */
		prepare: InstallPrerequisite[];
		/** What the host running the install needs. */
		install: InstallPrerequisite[];
		/** The commands run on Windows, where Docker Desktop needs WSL2. */
		windows: boolean;
	}

	let { prepare, install, windows }: Props = $props();

	let items = $derived([
		...prepare.map((p) => ({
			id: `prepare-${p}`,
			prerequisite: p,
			line: settings_serverSetup_prerequisiteOnDownloadMachine({
				name: installPrerequisites.getName(p)
			})
		})),
		...install.map((p) => ({
			id: `install-${p}`,
			prerequisite: p,
			line: settings_serverSetup_prerequisiteOnServer({ name: installPrerequisites.getName(p) })
		}))
	]);
	// Every prerequisite is Docker in some form, so the OS notes apply to each.
	let osNotes = $derived(
		windows
			? [settings_serverSetup_dockerWindowsNote()]
			: [settings_serverSetup_dockerMacNote(), settings_serverSetup_dockerLinuxNote()]
	);
</script>

{#if items.length > 0}
	<div class="space-y-2">
		<p class="text-sm font-medium text-primary">{settings_serverSetup_beforeYouStart()}</p>
		{#each items as { id, prerequisite, line } (id)}
			<p class="text-sm text-secondary">
				{line}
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
		<ul class="list-disc space-y-1 pl-5 text-sm text-tertiary">
			{#each osNotes as note, i (i)}
				<li>{note}</li>
			{/each}
		</ul>
	</div>
{/if}

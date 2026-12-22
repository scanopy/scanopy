<script lang="ts">
	import { Check, ExternalLink } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import { installPrerequisites, installPurposes } from '#lib/shared/stores/metadata.ts';
	import ChecklistItem from '#lib/shared/components/data/ChecklistItem.svelte';
	import InlineCallout from '#lib/shared/components/feedback/InlineCallout.svelte';
	import {
		settings_serverSetup_beforeYouStart,
		settings_serverSetup_dockerInstallGuide,
		settings_serverSetup_prerequisiteOnServer
	} from '#lib/paraglide/messages.js';

	type InstallRequirement = components['schemas']['InstallRequirement'];

	/** What the server needs before its command runs, as a numbered list the user checks off. */
	interface Props {
		/** What the host running the install needs. */
		install: InstallRequirement[];
	}

	let { install }: Props = $props();

	let items = $derived(
		install.map((requirement) => ({
			id: requirement.prerequisite,
			label: settings_serverSetup_prerequisiteOnServer({
				name: installPrerequisites.getName(requirement.prerequisite)
			}),
			requirement
		}))
	);

	// Checked items collapse, so what's left to do stays in view. Not kept across opens.
	let done = $state<Record<string, boolean>>({});
</script>

{#if items.length > 0}
	<InlineCallout title={settings_serverSetup_beforeYouStart()}>
		<div>
			{#each items as item, i (item.id)}
				<ChecklistItem
					checked={done[item.id] ?? false}
					onToggle={() => (done[item.id] = !done[item.id])}
					label={item.label}
					size="sm"
				>
					{#snippet icon()}
						{#if done[item.id]}
							<Check class="h-5 w-5 text-green-400" />
						{:else}
							<span
								class="flex h-5 w-5 items-center justify-center rounded-full border border-gray-400 text-xs font-medium text-secondary dark:border-gray-500"
								>{i + 1}</span
							>
						{/if}
					{/snippet}
					{#snippet detail()}
						<!-- What it is for in this install, then how to get it. -->
						<p class="text-secondary">
							{installPurposes.getDescription(item.requirement.purpose)}
							{installPrerequisites.getDescription(item.requirement.prerequisite)}
							<a
								href={installPrerequisites.getMetadata(item.requirement.prerequisite)?.docs_url}
								target="_blank"
								rel="external noopener noreferrer"
								class="text-link hover:underline"
								>{settings_serverSetup_dockerInstallGuide()}<ExternalLink
									class="ml-0.5 inline h-3 w-3"
								/></a
							>
						</p>
					{/snippet}
				</ChecklistItem>
			{/each}
		</div>
	</InlineCallout>
{/if}

<script lang="ts">
	import type { components } from '#lib/api/schema';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import InstallPrerequisites from './InstallPrerequisites.svelte';
	import { settings_serverSetup_airGappedPrepareLabel } from '#lib/paraglide/messages.js';

	type InstallPrerequisite = components['schemas']['InstallPrerequisite'];

	/**
	 * The steps before an install that runs from a copied folder: what each machine needs, the
	 * download on a machine with internet access, and copying its folder over. The install command
	 * the caller renders after this is Step 3.
	 */
	interface Props {
		download: string;
		windows: boolean;
		prepareRequires: InstallPrerequisite[];
		installRequires: InstallPrerequisite[];
		/** Step 2: which folder goes to which host. */
		copyStep: string;
		/** Step 3's label, above the caller's install command. */
		installLabel: string;
		onDownloadCopied?: () => void;
	}

	let {
		download,
		windows,
		prepareRequires,
		installRequires,
		copyStep,
		installLabel,
		onDownloadCopied
	}: Props = $props();
</script>

<InstallPrerequisites prepare={prepareRequires} install={installRequires} {windows} />
<p class="text-sm font-medium text-primary">{settings_serverSetup_airGappedPrepareLabel()}</p>
<CodeContainer
	language={windows ? 'powershell' : 'bash'}
	expandable={false}
	maxHeight=""
	showLineNumbers={false}
	code={download}
	onCopy={onDownloadCopied}
/>
<p class="text-sm font-medium text-primary">{copyStep}</p>
<p class="text-sm font-medium text-primary">{installLabel}</p>

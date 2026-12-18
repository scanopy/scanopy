<script lang="ts">
	import type { components } from '#lib/api/schema';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import InstallPrerequisites from './InstallPrerequisites.svelte';
	// Install reports paused: `InstallStages` and `installStages_downloaded` come back with them.
	// import InstallStages from './InstallStages.svelte';
	import {
		// installStages_downloaded,
		settings_serverSetup_airGappedPrepareLabel,
		settings_serverSetup_airGappedRemoveDownload
	} from '#lib/paraglide/messages.js';

	type InstallRequirement = components['schemas']['InstallRequirement'];
	type HostCheck = components['schemas']['HostCheck'];
	type InstallReport = components['schemas']['InstallReport'];
	type InstallTarget = components['schemas']['InstallTarget'];

	/**
	 * The steps before an install that runs from a copied folder: what each machine needs, the
	 * download on a machine with internet access, and copying its folder over. The install command
	 * the caller renders after this is Step 3. Once the download is copied, the stages it reports
	 * show under it, except while install reports are paused.
	 */
	interface Props {
		download: string;
		windows: boolean;
		installRequires: InstallRequirement[];
		/** Run on the server before the download. */
		archCheck?: HostCheck | null;
		osCheck?: HostCheck | null;
		/** Step 2: which folder goes to which host. */
		copyStep: string;
		/** Removes the downloaded folder from the machine that downloaded it, when the folder holds a key. */
		removeDownload?: string | null;
		/** Step 3's label, above the caller's install command. */
		installLabel: string;
		/** Whose install the download reports on, and its latest report. */
		target: InstallTarget;
		report: InstallReport | null | undefined;
		/** The caller copied the download some other way (a footer button). */
		downloadCopied?: boolean;
		onDownloadCopied?: () => void;
	}

	// eslint-disable-next-line svelte/no-unused-props -- install reports paused: `target`, `report` and `downloadCopied` come back with them
	let {
		download,
		windows,
		installRequires,
		archCheck = null,
		osCheck = null,
		copyStep,
		removeDownload,
		installLabel,
		// Install reports paused: `target`, `report` and `downloadCopied` show the download's
		// stages, which come back with the reports.
		// target,
		// report,
		// downloadCopied: copiedElsewhere = false,
		onDownloadCopied
	}: Props = $props();

	// let copiedHere = $state(false);
	// let downloadCopied = $derived(copiedHere || copiedElsewhere);
	// let downloaded = $derived(report?.stage === 'download' && report.outcome.type === 'reached');
</script>

<InstallPrerequisites install={installRequires} {archCheck} {osCheck} />
<p class="text-sm font-medium text-primary">{settings_serverSetup_airGappedPrepareLabel()}</p>
<CodeContainer
	language={windows ? 'powershell' : 'bash'}
	expandable={false}
	maxHeight=""
	showLineNumbers={false}
	code={download}
	onCopy={() => {
		// copiedHere = true; (install reports paused)
		onDownloadCopied?.();
	}}
/>
<!-- Install reports paused until the Terms of Service update that allows install reports. With
     them back, restore the download's stages, and the imports, props and `downloaded` they read.
{#if downloadCopied}
	The server download starts by fetching the setup; the daemon download goes straight to the files.
	<InstallStages
		{target}
		{report}
		from={target === 'server' ? 'settings' : 'download'}
		through="download"
	/>
	{#if downloaded}
		<p class="text-sm text-success">{installStages_downloaded()}</p>
	{/if}
{/if}
-->
<p class="text-sm font-medium text-primary">{copyStep}</p>
{#if removeDownload}
	<p class="text-sm text-secondary">{settings_serverSetup_airGappedRemoveDownload()}</p>
	<CodeContainer
		language={windows ? 'powershell' : 'bash'}
		expandable={false}
		maxHeight=""
		showLineNumbers={false}
		code={removeDownload}
	/>
{/if}
<p class="text-sm font-medium text-primary">{installLabel}</p>

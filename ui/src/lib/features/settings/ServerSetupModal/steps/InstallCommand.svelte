<script lang="ts">
	import { ExternalLink, KeyRound, Loader2 } from '@lucide/svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import InstallPrerequisites from '#lib/shared/components/setup/InstallPrerequisites.svelte';
	import CopiedFolderSteps from '#lib/shared/components/setup/CopiedFolderSteps.svelte';
	import type { components } from '#lib/api/schema';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import type {
		InstallMethod,
		ServerArch,
		ServerDistro,
		ServerOs
	} from '#lib/features/billing/queries.ts';
	import { SERVER_OSES } from '../server-os.ts';
	import {
		DATABASE_PASSWORD_PLACEHOLDER,
		SMTP_PASSWORD_PLACEHOLDER
	} from '../server-setup-form.ts';
	import {
		common_other,
		common_selectOption,
		daemons_verifyEmailToEmailCommand,
		settings_billing_license_installLinkText,
		settings_serverSetup_airGappedBinaryDescription,
		settings_serverSetup_airGappedBinaryExistingDbDescription,
		settings_serverSetup_airGappedBinaryOtherDescription,
		settings_serverSetup_airGappedComposeDescription,
		settings_serverSetup_airGappedCopyStep,
		settings_serverSetup_airGappedInstallLabel,
		settings_serverSetup_airGappedWindowsDescription,
		settings_serverSetup_airGappedWindowsExistingDbDescription,
		settings_serverSetup_archLabel,
		settings_serverSetup_archArm64,
		settings_serverSetup_archX86,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_binaryExistingDbDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_databasePasswordNote,
		settings_serverSetup_detectHint,
		settings_serverSetup_detectHintWithOs,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_installDocsHint,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_methodLabel,
		settings_serverSetup_osDebian12,
		settings_serverSetup_osDebian13,
		settings_serverSetup_osLabel,
		settings_serverSetup_pickToGenerate,
		settings_serverSetup_osUbuntu2204,
		settings_serverSetup_osUbuntu2404,
		settings_serverSetup_sizingDocsHint,
		settings_serverSetup_sizingLinkText,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_windowsDescription,
		settings_serverSetup_windowsExistingDbDescription,
		settings_serverSetup_windowsNoCompose
	} from '#lib/paraglide/messages.js';

	type InstallRequirement = components['schemas']['InstallRequirement'];
	type HostCheck = components['schemas']['HostCheck'];

	/** The server's OS, method and, air-gapped, its architecture and release, then the command. */
	interface Props {
		os: ServerOs;
		method: InstallMethod | null;
		arch: ServerArch | null;
		distro: ServerDistro | null;
		airGapped: boolean;
		/** An air-gapped binary install downloads PostgreSQL for the server's release. */
		asksOs: boolean;
		existingDatabase: boolean;
		/** The command with the key and passwords filled in, once every choice is made. */
		command: {
			prepare: string | null;
			install: string;
			prepareRequires: InstallRequirement[];
			installRequires: InstallRequirement[];
			/** Deletes the downloaded folder, which holds the key, from the download machine. */
			removeDownload: string | null;
			/** Run on the server before the download, to check its architecture. */
			archCheck: HostCheck | null;
		} | null;
		/** What the user still has to pick before the command shows. */
		pickHint: string | null;
		/** The key matches the deployment chosen, so the command can carry it. */
		keyMatches: boolean;
		generateError: string | null;
		/** When the trial ends and what the plan costs after it, said before the key is issued. */
		trialNote: { until: string; then: string } | null;
		/** What issuing the key changes: the plan, the key on every server, how long it holds. */
		keyNotes: string[];
		/** The button that issues the key: the step's one action until the key exists. */
		generateLabel: string;
		generating: boolean;
		generateDisabled: boolean;
		onGenerate: () => void;
		emailAskedUnverified: boolean;
		onOsSelect: (os: ServerOs) => void;
		/** A choice changed the command, so it has to be copied again. */
		onChoiceChange: () => void;
		onCopied: () => void;
		onPrepareCopied: () => void;
		/** The download command was copied, from this step or the footer. */
		prepareCopied: boolean;
		/** The latest report on the setup's server, which an air-gapped download sends. */
		report: components['schemas']['InstallReport'] | null;
	}

	let {
		os,
		method = $bindable(),
		arch = $bindable(),
		distro = $bindable(),
		airGapped,
		asksOs,
		existingDatabase,
		command,
		pickHint,
		keyMatches,
		generateError,
		trialNote,
		keyNotes,
		generateLabel,
		generating,
		generateDisabled,
		onGenerate,
		emailAskedUnverified,
		onOsSelect,
		onChoiceChange,
		onCopied,
		onPrepareCopied,
		prepareCopied,
		report
	}: Props = $props();

	const INSTALL_GUIDE = '/docs/self-hosted-server/installation/?edition=commercial';
	let windows = $derived(os === 'windows');

	// Values are the generated enum, so a renamed backend variant fails `npm run check`.
	const methodOptions: { value: InstallMethod; label: string }[] = [
		{ value: 'compose', label: settings_serverSetup_dockerCompose() },
		{ value: 'binary', label: settings_serverSetup_linuxBinary() }
	];
	const archOptions: { value: ServerArch; label: string }[] = [
		{ value: 'amd64', label: settings_serverSetup_archX86() },
		{ value: 'arm64', label: settings_serverSetup_archArm64() }
	];
	const distroOptions: { value: ServerDistro; label: string }[] = [
		{ value: 'debian12', label: settings_serverSetup_osDebian12() },
		{ value: 'debian13', label: settings_serverSetup_osDebian13() },
		{ value: 'ubuntu2204', label: settings_serverSetup_osUbuntu2204() },
		{ value: 'ubuntu2404', label: settings_serverSetup_osUbuntu2404() },
		{ value: 'other', label: common_other() }
	];
	// The install docs sentence, split where the link goes.
	const installDocsParts = settings_serverSetup_installDocsHint().split('%link%');
	const sizingDocsParts = settings_serverSetup_sizingDocsHint().split('%link%');
	// Run on the server to see which architecture and OS to pick.
	let detectCommand = $derived(asksOs ? 'uname -m; grep PRETTY_NAME /etc/os-release' : 'uname -m');

	let methodDescription = $derived(
		windows
			? airGapped
				? existingDatabase
					? settings_serverSetup_airGappedWindowsExistingDbDescription()
					: settings_serverSetup_airGappedWindowsDescription()
				: existingDatabase
					? settings_serverSetup_windowsExistingDbDescription()
					: settings_serverSetup_windowsDescription()
			: method === 'compose'
				? airGapped
					? settings_serverSetup_airGappedComposeDescription()
					: settings_serverSetup_composeDescription()
				: method === 'binary'
					? airGapped
						? existingDatabase
							? settings_serverSetup_airGappedBinaryExistingDbDescription()
							: distro === 'other'
								? settings_serverSetup_airGappedBinaryOtherDescription()
								: settings_serverSetup_airGappedBinaryDescription()
						: existingDatabase
							? settings_serverSetup_binaryExistingDbDescription()
							: settings_serverSetup_binaryDescription()
					: null
	);
</script>

<!-- Every choice in one row, each under a noun label like the OS selector's. It wraps when the
     modal is narrow. -->
<div class="flex flex-wrap items-start gap-x-6 gap-y-4">
	<OsSelector
		osOptions={SERVER_OSES}
		selectedOS={os}
		onOsSelect={(value) => onOsSelect(value as ServerOs)}
		showMethods={false}
	/>
	{#if !windows}
		<div class="space-y-2">
			<p class="text-sm font-medium text-secondary">{settings_serverSetup_methodLabel()}</p>
			<SegmentedControl
				options={methodOptions}
				selected={method ?? ''}
				onchange={(value) => {
					method = value as InstallMethod;
					onChoiceChange();
					trackEvent('server_setup_method_selected', { method });
				}}
				size="md"
			/>
		</div>
		{#if airGapped}
			<div class="space-y-2">
				<p class="text-sm font-medium text-secondary">{settings_serverSetup_archLabel()}</p>
				<SegmentedControl
					options={archOptions}
					selected={arch ?? ''}
					onchange={(value) => {
						arch = value as ServerArch;
						onChoiceChange();
					}}
					size="md"
				/>
			</div>
			{#if asksOs}
				<div class="space-y-2">
					<p class="text-sm font-medium text-secondary">{settings_serverSetup_osLabel()}</p>
					<!-- A dropdown: five releases as buttons would push the row onto a second line. -->
					<select
						class="input-field"
						aria-label={settings_serverSetup_osLabel()}
						value={distro ?? ''}
						onchange={(event) => {
							distro = event.currentTarget.value as ServerDistro;
							onChoiceChange();
						}}
					>
						{#if distro == null}<option value="" disabled>{common_selectOption()}</option>{/if}
						{#each distroOptions as option (option.value)}
							<option value={option.value}>{option.label}</option>
						{/each}
					</select>
				</div>
			{/if}
		{/if}
	{/if}
</div>
{#if windows}
	<p class="text-sm text-secondary">{settings_serverSetup_windowsNoCompose()}</p>
{:else if airGapped}
	<p class="text-xs text-tertiary">
		{asksOs ? settings_serverSetup_detectHintWithOs() : settings_serverSetup_detectHint()}
		<CopyableValue variant="inline" value={detectCommand} />
	</p>
{/if}
{#if command}
	<!-- The docs link continues the description, so what the steps do and where they're explained read as one. -->
	{#if methodDescription}
		<p class="text-sm text-secondary">
			{methodDescription}
			{installDocsParts[0]}<a
				href={docsUrl(
					windows
						? `${INSTALL_GUIDE}&server-method=windows`
						: method === 'binary'
							? `${INSTALL_GUIDE}&server-method=binary`
							: INSTALL_GUIDE
				)}
				target="_blank"
				rel="external noopener noreferrer"
				class="text-link hover:underline"
				>{settings_billing_license_installLinkText()}<ExternalLink
					class="ml-0.5 inline h-3 w-3"
				/></a
			>{installDocsParts[1] ?? ''}
			{sizingDocsParts[0]}<a
				href={docsUrl(`${INSTALL_GUIDE}#sizing`)}
				target="_blank"
				rel="external noopener noreferrer"
				class="text-link hover:underline"
				>{settings_serverSetup_sizingLinkText()}<ExternalLink class="ml-0.5 inline h-3 w-3" /></a
			>{sizingDocsParts[1] ?? ''}
		</p>
	{/if}
	{#if command.install.includes(SMTP_PASSWORD_PLACEHOLDER)}
		<InlineWarning title={settings_serverSetup_smtpPasswordNote()} />
	{/if}
	{#if command.install.includes(DATABASE_PASSWORD_PLACEHOLDER)}
		<InlineWarning title={settings_serverSetup_databasePasswordNote()} />
	{/if}
	{#if command.prepare}
		<CopiedFolderSteps
			download={command.prepare}
			{windows}
			prepareRequires={command.prepareRequires}
			installRequires={command.installRequires}
			copyStep={settings_serverSetup_airGappedCopyStep()}
			removeDownload={command.removeDownload}
			archCheck={command.archCheck}
			installLabel={settings_serverSetup_airGappedInstallLabel()}
			target="server"
			{report}
			downloadCopied={prepareCopied}
			onDownloadCopied={onPrepareCopied}
		/>
	{:else}
		<InstallPrerequisites
			prepare={command.prepareRequires}
			install={command.installRequires}
			{windows}
		/>
	{/if}
	<CodeContainer
		language={windows ? 'powershell' : 'bash'}
		expandable={false}
		maxHeight=""
		showLineNumbers={false}
		code={command.install}
		onCopy={onCopied}
		preventSelect={true}
	/>
	{#if emailAskedUnverified}
		<EmailVerificationNotice body={daemons_verifyEmailToEmailCommand()} />
	{/if}
{:else if !keyMatches}
	<!-- Issuing the key is the step's one action, so it stands alone in the step, with what the
		     trial costs under it and why a request failed under that. -->
	<div class="flex flex-col items-center gap-3 pt-4">
		<!-- Shown disabled until every choice is made. The reason sits on a wrapper: a disabled button
		     fires no pointer events. -->
		<span
			class="flex w-full max-w-sm"
			use:tooltip
			data-tooltip={pickHint ? settings_serverSetup_pickToGenerate() : null}
		>
			<button
				type="button"
				class="btn-primary btn-primary-lg flex w-full items-center justify-center gap-2"
				disabled={generateDisabled}
				onclick={onGenerate}
			>
				{#if generating}<Loader2 class="h-4 w-4 animate-spin" />{:else}<KeyRound
						class="h-4 w-4"
					/>{/if}
				{#key generateLabel}<span>{generateLabel}</span>{/key}
			</button>
		</span>
		{#if trialNote}
			<div class="max-w-md space-y-0.5 text-center">
				<p class="text-sm font-semibold text-success">{trialNote.until}</p>
				<p class="text-xs text-secondary">{trialNote.then}</p>
			</div>
		{/if}
		{#if keyNotes.length > 0}
			<p class="max-w-md text-center text-xs text-secondary">{keyNotes.join(' ')}</p>
		{/if}
	</div>
	{#if generateError}
		<InlineDanger title={generateError} />
	{/if}
{/if}

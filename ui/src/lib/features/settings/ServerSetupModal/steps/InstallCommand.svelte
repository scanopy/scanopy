<script lang="ts">
	import { ExternalLink, KeyRound, Loader2 } from '@lucide/svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import InstallPrerequisites from '#lib/shared/components/setup/InstallPrerequisites.svelte';
	import InstallCliSwitch from '#lib/shared/components/setup/InstallCliSwitch.svelte';
	import type { CliSource } from '#lib/shared/components/setup/setup-method.ts';
	import CopiedFolderSteps from '#lib/shared/components/setup/CopiedFolderSteps.svelte';
	import type { components } from '#lib/api/schema';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import type { InstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
	import { SERVER_OSES } from '../server-os.ts';
	import {
		DATABASE_PASSWORD_PLACEHOLDER,
		SMTP_PASSWORD_PLACEHOLDER
	} from '../server-setup-form.ts';
	import {
		daemons_verifyEmailToEmailCommand,
		settings_billing_license_installLinkText,
		settings_serverSetup_airGappedBinaryDescription,
		settings_serverSetup_airGappedBinaryExistingDbDescription,
		settings_serverSetup_airGappedComposeDescription,
		settings_serverSetup_airGappedCopyStep,
		common_airGappedRunInFolderLabel,
		settings_serverSetup_airGappedWindowsDescription,
		settings_serverSetup_airGappedWindowsExistingDbDescription,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_binaryExistingDbDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_databasePasswordNote,
		settings_serverSetup_databasePasswordPowerShell,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_installDocsHint,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_methodLabel,
		settings_serverSetup_pickToGenerate,
		settings_serverSetup_sizingDocsHint,
		settings_serverSetup_sizingLinkText,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_windowsDescription,
		settings_serverSetup_windowsExistingDbDescription,
		settings_serverSetup_windowsNoCompose
	} from '#lib/paraglide/messages.js';

	type InstallRequirement = components['schemas']['InstallRequirement'];

	/** The server's OS and method, then the command. */
	interface Props {
		os: ServerOs;
		/** The database password can be in a command for this OS. */
		databasePasswordFits: boolean;
		method: InstallMethod | null;
		airGapped: boolean;
		existingDatabase: boolean;
		/** The command with the key and passwords filled in, once a method is picked. */
		command: {
			prepare: string | null;
			install: string;
			/** Where `install` gets the CLI from. */
			cli: CliSource;
			/** `install` also comes with the CLI from the other source. */
			canSwitch: boolean;
			installRequires: InstallRequirement[];
			/** Deletes the downloaded folder, which holds the key, from the download machine. */
			removeDownload: string | null;
		} | null;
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
		onCliSwitch: (cli: CliSource) => void;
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
		airGapped,
		existingDatabase,
		databasePasswordFits,
		command,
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
		onCliSwitch,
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
	// The install docs sentence, split where the link goes.
	const installDocsParts = settings_serverSetup_installDocsHint().split('%link%');
	const sizingDocsParts = settings_serverSetup_sizingDocsHint().split('%link%');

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
							: settings_serverSetup_airGappedBinaryDescription()
						: existingDatabase
							? settings_serverSetup_binaryExistingDbDescription()
							: settings_serverSetup_binaryDescription()
					: null
	);
</script>

<OsSelector
	osOptions={SERVER_OSES}
	selectedOS={os}
	onOsSelect={(value) => onOsSelect(value as ServerOs)}
	showMethods={false}
	minimumOsTarget="server"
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
{/if}
{#if windows}
	<p class="text-sm text-secondary">{settings_serverSetup_windowsNoCompose()}</p>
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
		<InlineWarning
			title={databasePasswordFits
				? settings_serverSetup_databasePasswordNote()
				: settings_serverSetup_databasePasswordPowerShell()}
		/>
	{/if}
	{#if command.prepare}
		<CopiedFolderSteps
			download={command.prepare}
			{windows}
			installRequires={command.installRequires}
			copyStep={settings_serverSetup_airGappedCopyStep()}
			removeDownload={command.removeDownload}
			installLabel={common_airGappedRunInFolderLabel()}
			target="server"
			{report}
			downloadCopied={prepareCopied}
			onDownloadCopied={onPrepareCopied}
		/>
	{:else}
		<InstallPrerequisites install={command.installRequires} />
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
	{#if command.canSwitch}
		<InstallCliSwitch cli={command.cli} {os} onSwitch={onCliSwitch} />
	{/if}
	{#if emailAskedUnverified}
		<EmailVerificationNotice body={daemons_verifyEmailToEmailCommand()} />
	{/if}
{:else if !keyMatches}
	<!-- Issuing the key is the step's one action, so it stands alone in the step, with what the
		     trial costs under it and why a request failed under that. -->
	<div class="flex flex-col items-center gap-3 pt-4">
		<!-- Shown disabled until a method is picked. The reason sits on a wrapper: a disabled button
		     fires no pointer events. -->
		<span
			class="flex w-full max-w-sm"
			use:tooltip
			data-tooltip={method == null ? settings_serverSetup_pickToGenerate() : null}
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

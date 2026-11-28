<script lang="ts">
	import { createForm } from '@tanstack/svelte-form';
	import { AlertTriangle, CheckCircle2, Copy, Check, Mail, Server } from '@lucide/svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import Checkbox from '#lib/shared/components/forms/input/Checkbox.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import {
		CONNECTION_POLL_MS,
		type ConnectionStatus
	} from '#lib/shared/components/setup/connection-status.ts';
	import ServerTroubleshootingChecklist from './ServerTroubleshootingChecklist.svelte';
	import { required } from '#lib/shared/components/forms/validators.ts';
	import { closeModal, modalState, openModal } from '#lib/shared/stores/modal-registry.ts';
	import { pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import {
		useCurrentLicenseKeyQuery,
		useEmailServerInstallCommandMutation,
		useServerInstallCommandQuery,
		type ServerInstallMethod,
		type ServerInstallSettings
	} from '#lib/features/billing/queries.ts';
	import {
		common_close,
		common_configure,
		common_copied,
		common_failedToCopy,
		common_install,
		common_next,
		daemons_emailInstallCommand,
		daemons_installCommandEmailed,
		daemons_installCopyCommand,
		daemons_installIveRunCommand,
		daemons_installReturnToCommands,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_connectedDesc,
		settings_serverSetup_connectedTitle,
		settings_serverSetup_databasePasswordNote,
		settings_serverSetup_defaultsHint,
		settings_serverSetup_defaultsLinkText,
		settings_serverSetup_emailHelp,
		settings_serverSetup_emailLabel,
		settings_serverSetup_httpsHelp,
		settings_serverSetup_httpsLabel,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_openLicense,
		settings_serverSetup_publicUrlHelp,
		settings_serverSetup_publicUrlLabel,
		settings_serverSetup_smtpFromLabel,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_smtpPortLabel,
		settings_serverSetup_smtpRelayLabel,
		settings_serverSetup_smtpUsernameLabel,
		settings_serverSetup_title,
		settings_serverSetup_troubleTitle,
		settings_serverSetup_waitingDesc,
		settings_serverSetup_waitingTitle
	} from '#lib/paraglide/messages.js';
	import type { IconComponent } from '#lib/shared/utils/types.ts';

	/**
	 * Installs an org's self-hosted server: the settings it has to start with, then the command
	 * Cloud builds from them with the license key filled in, then a wait for the server's first
	 * check-in. Same flow as the daemon install wizard, and the same waiting and troubleshooting
	 * views.
	 */

	/** Mirrors the backend's `LICENSE_KEY_PLACEHOLDER`, as `API_KEY_PLACEHOLDER` does for daemons. */
	const LICENSE_KEY_PLACEHOLDER = '<LICENSE_KEY>';
	const SMTP_PASSWORD_PLACEHOLDER = '<SMTP_PASSWORD>';

	let isOpen = $derived($modalState.name === 'server-setup');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const organizationQuery = useOrganizationQuery();
	let checkedIn = $derived(organizationQuery.data?.license_checkin_at != null);
	const keyQuery = useCurrentLicenseKeyQuery(() => isOpen);
	const emailMutation = useEmailServerInstallCommandMutation();

	let activeTab = $state<'configure' | 'install'>('configure');
	let method = $state<ServerInstallMethod>('compose');
	// The settings the install step builds from, set when Configure is submitted. The form's
	// own values aren't tracked by Svelte, so the step reads this.
	let settings = $state<ServerInstallSettings | null>(null);
	let sendEmail = $state(false);
	let hasCopied = $state(false);
	let status = $state<ConnectionStatus>('idle');

	const commandQuery = useServerInstallCommandQuery(
		() => settings,
		() => isOpen && activeTab === 'install'
	);

	let command = $derived.by(() => {
		const artifacts = commandQuery.data;
		const key = keyQuery.data?.key;
		if (!artifacts || !key) return null;
		return artifacts[method].replaceAll(LICENSE_KEY_PLACEHOLDER, key);
	});

	const form = createForm(() => ({
		defaultValues: {
			public_url: '',
			use_secure_session_cookies: false,
			send_email: false,
			smtp_relay: '',
			smtp_port: '',
			smtp_username: '',
			smtp_email: ''
		},
		onSubmit: ({ value }) => {
			const text = (v: string) => v.trim() || null;
			settings = {
				public_url: value.public_url.trim(),
				use_secure_session_cookies: value.use_secure_session_cookies,
				smtp_relay: value.send_email ? text(value.smtp_relay) : null,
				smtp_port: value.send_email && value.smtp_port ? Number(value.smtp_port) : null,
				smtp_username: value.send_email ? text(value.smtp_username) : null,
				smtp_email: value.send_email ? text(value.smtp_email) : null
			};
			hasCopied = false;
			activeTab = 'install';
			trackEvent('server_setup_configured', {
				secure_cookies: value.use_secure_session_cookies,
				smtp: value.send_email
			});
		}
	}));

	let tabs = $derived<ModalTab[]>([
		{ id: 'configure', label: common_configure() },
		{ id: 'install', label: common_install(), disabled: settings == null }
	]);

	function handleTabChange(id: string) {
		if (id === 'configure' || (id === 'install' && settings != null)) {
			activeTab = id;
			status = 'idle';
		}
	}

	async function handleCopy() {
		if (!command) return;
		try {
			await copyText(command);
			onCopied();
		} catch (error) {
			pushWarning(common_failedToCopy({ error: String(error) }));
		}
	}

	// The command carries the key, so a copy of it is a copy of the key.
	function onCopied() {
		hasCopied = true;
		pushSuccess(common_copied());
		trackEvent('license_key_copied', {
			key_type: keyQuery.data?.key_type ?? null,
			license_paid_through: organizationQuery.data?.license_paid_through ?? null,
			source: 'server_setup',
			method
		});
	}

	function handleEmail() {
		if (!settings) return;
		emailMutation.mutate(
			{ settings, method },
			{ onSuccess: () => pushSuccess(daemons_installCommandEmailed()) }
		);
	}

	function handleInstalled() {
		status = 'waiting';
		trackEvent('server_setup_command_run', { method });
	}

	// Poll the org while waiting, and on after the wait runs out, so a late check-in still lands.
	$effect(() => {
		if (status !== 'waiting' && status !== 'trouble') return;
		const interval = setInterval(() => organizationQuery.refetch(), CONNECTION_POLL_MS);
		return () => clearInterval(interval);
	});

	// The server records the check-in as `license_activated`, so arrival needs no client event.
	$effect(() => {
		if ((status === 'waiting' || status === 'trouble') && checkedIn) status = 'connected';
	});

	function handleTimeout() {
		if (status !== 'waiting') return;
		status = 'trouble';
		trackEvent('server_setup_timeout', { method });
	}

	function handleOpen() {
		activeTab = 'configure';
		status = 'idle';
		hasCopied = false;
		trackEvent('server_setup_opened', {});
	}

	function handleClose() {
		closeModal();
	}

	let actions = $derived.by<ModalAction[]>(() => {
		if (activeTab === 'configure') {
			return [{ role: 'primary', label: common_next(), onClick: () => form.handleSubmit() }];
		}
		if (status === 'connected') {
			return [{ role: 'primary', label: common_close(), onClick: handleClose }];
		}
		if (status === 'waiting' || status === 'trouble') {
			return [
				{
					role: 'secondary',
					label: daemons_installReturnToCommands(),
					onClick: () => (status = 'idle')
				},
				{ role: 'cancel', label: common_close(), onClick: handleClose }
			];
		}
		return [
			...(hasEmail
				? [
						{
							role: 'secondary' as const,
							label: daemons_emailInstallCommand(),
							onClick: handleEmail,
							disabled: emailMutation.isPending || settings == null,
							icon: Mail
						}
					]
				: []),
			hasCopied
				? {
						role: 'primary' as const,
						label: daemons_installIveRunCommand(),
						onClick: handleInstalled,
						icon: Check
					}
				: {
						role: 'primary' as const,
						label: daemons_installCopyCommand(),
						onClick: handleCopy,
						disabled: command == null,
						icon: Copy
					}
		];
	});

	// Values are the generated enum, so a renamed backend variant fails `npm run check`.
	const methodOptions: { value: ServerInstallMethod; label: string }[] = [
		{ value: 'compose', label: settings_serverSetup_dockerCompose() },
		{ value: 'binary', label: settings_serverSetup_linuxBinary() }
	];
</script>

<GenericModal
	{isOpen}
	name="server-setup"
	title={settings_serverSetup_title()}
	size="xl"
	onClose={handleClose}
	onOpen={handleOpen}
	{tabs}
	{activeTab}
	tabStyle="stepper"
	onTabChange={handleTabChange}
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={Server as IconComponent} color="Blue" />
	{/snippet}

	<div class="space-y-4 p-4 sm:p-6">
		{#if activeTab === 'configure'}
			<form.Field name="public_url" validators={{ onBlur: ({ value }) => required(value) }}>
				{#snippet children(field)}
					<TextInput
						label={settings_serverSetup_publicUrlLabel()}
						id="server-setup-public-url"
						placeholder="http://your-server:60072"
						helpText={settings_serverSetup_publicUrlHelp()}
						required
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field name="use_secure_session_cookies">
				{#snippet children(field)}
					<Checkbox
						id="server-setup-https"
						label={settings_serverSetup_httpsLabel()}
						helpText={settings_serverSetup_httpsHelp()}
						{field}
					/>
				{/snippet}
			</form.Field>
			<form.Field
				name="send_email"
				listeners={{ onChange: ({ value }) => (sendEmail = value === true) }}
			>
				{#snippet children(field)}
					<Checkbox
						id="server-setup-email"
						label={settings_serverSetup_emailLabel()}
						helpText={settings_serverSetup_emailHelp()}
						{field}
					/>
				{/snippet}
			</form.Field>
			{#if sendEmail}
				<div class="grid gap-4 sm:grid-cols-2">
					<form.Field name="smtp_relay" validators={{ onBlur: ({ value }) => required(value) }}>
						{#snippet children(field)}
							<TextInput
								label={settings_serverSetup_smtpRelayLabel()}
								id="server-setup-smtp-relay"
								placeholder="smtp.example.com"
								required
								{field}
							/>
						{/snippet}
					</form.Field>
					<form.Field name="smtp_port">
						{#snippet children(field)}
							<TextInput
								label={settings_serverSetup_smtpPortLabel()}
								id="server-setup-smtp-port"
								type="number"
								placeholder="465"
								{field}
							/>
						{/snippet}
					</form.Field>
					<form.Field name="smtp_username">
						{#snippet children(field)}
							<TextInput
								label={settings_serverSetup_smtpUsernameLabel()}
								id="server-setup-smtp-username"
								{field}
							/>
						{/snippet}
					</form.Field>
					<form.Field name="smtp_email">
						{#snippet children(field)}
							<TextInput
								label={settings_serverSetup_smtpFromLabel()}
								id="server-setup-smtp-from"
								placeholder="scanopy@example.com"
								{field}
							/>
						{/snippet}
					</form.Field>
				</div>
			{/if}
			<p class="text-sm text-secondary">{settings_serverSetup_databasePasswordNote()}</p>
			<DocsHint
				text={settings_serverSetup_defaultsHint()}
				href={docsUrl(
					'/docs/self-hosted-server/installation/?edition=commercial#4-review-recommended-settings'
				)}
				linkText={settings_serverSetup_defaultsLinkText()}
			/>
		{:else if status !== 'idle'}
			<ConnectionWait {status} onTimeout={handleTimeout}>
				{#snippet waiting()}
					<div>
						<h3 class="text-base font-semibold text-primary">
							{settings_serverSetup_waitingTitle()}
						</h3>
						<p class="mt-1 text-sm text-secondary">{settings_serverSetup_waitingDesc()}</p>
					</div>
				{/snippet}
				{#snippet connected()}
					<CheckCircle2 class="h-10 w-10 text-green-400" />
					<div>
						<h3 class="text-base font-semibold text-primary">
							{settings_serverSetup_connectedTitle()}
						</h3>
						<p class="mt-1 text-sm text-secondary">{settings_serverSetup_connectedDesc()}</p>
					</div>
					<button
						type="button"
						class="text-sm text-link hover:underline"
						onclick={() => openModal('settings', { tab: 'license' })}
					>
						{settings_serverSetup_openLicense()}
					</button>
				{/snippet}
				{#snippet trouble()}
					<div class="flex items-center gap-3">
						<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
						<h3 class="text-base font-semibold text-primary">
							{settings_serverSetup_troubleTitle()}
						</h3>
					</div>
					<ServerTroubleshootingChecklist {method} />
				{/snippet}
			</ConnectionWait>
		{:else}
			<SegmentedControl
				options={methodOptions}
				selected={method}
				onchange={(value) => {
					method = value as ServerInstallMethod;
					hasCopied = false;
				}}
				size="md"
			/>
			<p class="text-sm text-secondary">
				{method === 'compose'
					? settings_serverSetup_composeDescription()
					: settings_serverSetup_binaryDescription()}
			</p>
			{#if command}
				<CodeContainer
					language="bash"
					expandable={false}
					maxHeight=""
					code={command}
					onCopy={onCopied}
					preventSelect={true}
				/>
				{#if command.includes(SMTP_PASSWORD_PLACEHOLDER)}
					<InlineInfo title={settings_serverSetup_smtpPasswordNote()} />
				{/if}
			{/if}
		{/if}
	</div>
</GenericModal>

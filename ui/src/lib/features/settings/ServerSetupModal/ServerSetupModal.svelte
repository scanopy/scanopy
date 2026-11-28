<script lang="ts">
	import { createForm } from '@tanstack/svelte-form';
	import { AlertTriangle, CheckCircle2, Copy, Check, Mail, Server } from '@lucide/svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import CollapsibleCard from '#lib/shared/components/data/CollapsibleCard.svelte';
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
	import ServerTroubleshootingChecklist, {
		VERIFY_COMMAND
	} from './ServerTroubleshootingChecklist.svelte';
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
		common_advanced,
		common_close,
		common_configure,
		common_copied,
		common_done,
		common_failedToCopy,
		common_install,
		common_next,
		daemons_emailInstallCommand,
		daemons_installCommandEmailed,
		daemons_installCopyCommand,
		daemons_installIveRunCommand,
		daemons_installReturnToCommands,
		daemons_mode_daemonPollDescription,
		settings_billing_license_installLinkText,
		settings_serverSetup_airGappedBinaryDescription,
		settings_serverSetup_airGappedComposeDescription,
		settings_serverSetup_airGappedInstallLabel,
		settings_serverSetup_airGappedPrepareLabel,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_configLinkText,
		settings_serverSetup_configureIntro,
		settings_serverSetup_connectedDesc,
		settings_serverSetup_connectedTitle,
		settings_serverSetup_contactEmailHelp,
		settings_serverSetup_contactEmailLabel,
		settings_serverSetup_daemonPollLabel,
		settings_serverSetup_defaultsHint,
		settings_serverSetup_disableDownloadGatewayLabel,
		settings_serverSetup_disableRegistrationLabel,
		settings_serverSetup_disableUpdateCheckLabel,
		settings_serverSetup_emailHelp,
		settings_serverSetup_emailLabel,
		settings_serverSetup_httpsHelp,
		settings_serverSetup_httpsLabel,
		settings_serverSetup_installDocsHint,
		settings_serverSetup_invitesHelp,
		settings_serverSetup_invitesLabel,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_oidcHint,
		settings_serverSetup_oidcLinkText,
		settings_serverSetup_openLicense,
		settings_serverSetup_publicUrlHelp,
		settings_serverSetup_publicUrlLabel,
		settings_serverSetup_retentionHelp,
		settings_serverSetup_retentionLabel,
		settings_serverSetup_smtpFromLabel,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_smtpPortLabel,
		settings_serverSetup_smtpRelayLabel,
		settings_serverSetup_smtpUsernameLabel,
		settings_serverSetup_title,
		settings_serverSetup_troubleTitle,
		settings_serverSetup_verifyDesc,
		settings_serverSetup_verifyTitle,
		settings_serverSetup_waitingDesc,
		settings_serverSetup_waitingTitle
	} from '#lib/paraglide/messages.js';
	import type { IconComponent } from '#lib/shared/utils/types.ts';

	/**
	 * Installs an org's self-hosted server: the features it should have, then the command Cloud
	 * builds from them with the license key filled in, then a wait for the server's first
	 * check-in. Same flow as the daemon install wizard, and the same waiting and troubleshooting
	 * views. An air-gapped (offline-key) server never checks in, so it ends on a local check
	 * instead of the wait.
	 */

	/** Mirrors the backend's `LICENSE_KEY_PLACEHOLDER`, as `API_KEY_PLACEHOLDER` does for daemons. */
	const LICENSE_KEY_PLACEHOLDER = '<LICENSE_KEY>';
	const SMTP_PASSWORD_PLACEHOLDER = '<SMTP_PASSWORD>';
	const INSTALL_GUIDE = '/docs/self-hosted-server/installation/?edition=commercial';

	let isOpen = $derived($modalState.name === 'server-setup');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const organizationQuery = useOrganizationQuery();
	let checkedIn = $derived(organizationQuery.data?.license_checkin_at != null);
	const keyQuery = useCurrentLicenseKeyQuery(() => isOpen);
	let airGapped = $derived(keyQuery.data?.key_type === 'Offline');
	const emailMutation = useEmailServerInstallCommandMutation();

	let activeTab = $state<'configure' | 'install'>('configure');
	let method = $state<ServerInstallMethod>('compose');
	// The settings the install step builds from, set when Configure is submitted. The form's
	// own values aren't tracked by Svelte, so the step and the field list read these.
	let settings = $state<ServerInstallSettings | null>(null);
	let invites = $state(false);
	let daemonPoll = $state(false);
	let sendEmail = $state(false);
	let needsPublicUrl = $derived(invites || daemonPoll || sendEmail);
	let hasCopied = $state(false);
	let status = $state<ConnectionStatus>('idle');
	// Air-gapped only: the command ran, so show the local check in place of the wait.
	let verifying = $state(false);

	const commandQuery = useServerInstallCommandQuery(
		() => settings,
		() => isOpen && activeTab === 'install'
	);

	function withKey(text: string): string {
		const key = keyQuery.data?.key;
		return key ? text.replaceAll(LICENSE_KEY_PLACEHOLDER, key) : text;
	}

	let command = $derived.by(() => {
		const artifacts = commandQuery.data;
		if (!artifacts || !keyQuery.data?.key) return null;
		const { prepare, install } = artifacts[method];
		return { prepare: prepare ?? null, install: withKey(install) };
	});

	const form = createForm(() => ({
		defaultValues: {
			invites: false,
			daemon_poll: false,
			send_email: false,
			use_secure_session_cookies: false,
			public_url: '',
			smtp_relay: '',
			smtp_port: '',
			smtp_username: '',
			smtp_email: '',
			disable_registration: false,
			server_admin_contact_email: '',
			snapshot_retention_days_override: '',
			disable_update_check: false,
			disable_download_gateway: false
		},
		onSubmit: ({ value }) => {
			const text = (v: string) => v.trim() || null;
			const number = (v: string) => (v.trim() ? Number(v) : null);
			const email = value.send_email;
			settings = {
				public_url: needsPublicUrl ? text(value.public_url) : null,
				use_secure_session_cookies: value.use_secure_session_cookies,
				smtp_relay: email ? text(value.smtp_relay) : null,
				smtp_port: email ? number(value.smtp_port) : null,
				smtp_username: email ? text(value.smtp_username) : null,
				smtp_email: email ? text(value.smtp_email) : null,
				disable_registration: value.disable_registration,
				server_admin_contact_email: text(value.server_admin_contact_email),
				snapshot_retention_days_override: number(value.snapshot_retention_days_override),
				disable_update_check: value.disable_update_check,
				disable_download_gateway: value.disable_download_gateway,
				air_gapped: airGapped
			};
			hasCopied = false;
			activeTab = 'install';
			trackEvent('server_setup_configured', {
				air_gapped: airGapped,
				invites: value.invites,
				daemon_poll: value.daemon_poll,
				smtp: email,
				secure_cookies: value.use_secure_session_cookies,
				disable_registration: value.disable_registration,
				disable_update_check: value.disable_update_check,
				disable_download_gateway: value.disable_download_gateway
			});
		}
	}));

	// An air-gapped server can't reach GitHub or get.scanopy.net, so those calls start off.
	let airGappedDefaultsApplied = $state(false);
	$effect(() => {
		if (!isOpen || airGappedDefaultsApplied || keyQuery.data == null) return;
		airGappedDefaultsApplied = true;
		if (airGapped) {
			form.setFieldValue('disable_update_check', true);
			form.setFieldValue('disable_download_gateway', true);
		}
	});

	let tabs = $derived<ModalTab[]>([
		{ id: 'configure', label: common_configure() },
		{ id: 'install', label: common_install(), disabled: settings == null }
	]);

	function resetProgress() {
		status = 'idle';
		verifying = false;
	}

	function handleTabChange(id: string) {
		if (id === 'configure' || (id === 'install' && settings != null)) {
			activeTab = id;
			resetProgress();
		}
	}

	async function handleCopy() {
		if (!command) return;
		try {
			await copyText(command.install);
			onCopied();
		} catch (error) {
			pushWarning(common_failedToCopy({ error: String(error) }));
		}
	}

	// The install command carries the key, so a copy of it is a copy of the key.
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
		if (airGapped) verifying = true;
		else status = 'waiting';
		trackEvent('server_setup_command_run', { method, air_gapped: airGapped });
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
		resetProgress();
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
		if (verifying || status === 'waiting' || status === 'trouble') {
			return [
				{
					role: 'secondary',
					label: daemons_installReturnToCommands(),
					onClick: resetProgress
				},
				verifying
					? { role: 'primary', label: common_done(), onClick: handleClose }
					: { role: 'cancel', label: common_close(), onClick: handleClose }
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

	let methodDescription = $derived(
		method === 'compose'
			? airGapped
				? settings_serverSetup_airGappedComposeDescription()
				: settings_serverSetup_composeDescription()
			: airGapped
				? settings_serverSetup_airGappedBinaryDescription()
				: settings_serverSetup_binaryDescription()
	);
</script>

<GenericModal
	{isOpen}
	name="server-setup"
	title={settings_serverSetup_title()}
	size="full"
	fixedHeight={true}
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

	<div class="flex min-h-0 flex-1 flex-col overflow-hidden">
		<div class="flex-1 space-y-4 overflow-auto p-4 sm:p-6">
			{#if activeTab === 'configure'}
				<p class="text-sm text-secondary">{settings_serverSetup_configureIntro()}</p>
				<form.Field name="invites" listeners={{ onChange: ({ value }) => (invites = value) }}>
					{#snippet children(field)}
						<Checkbox
							id="server-setup-invites"
							label={settings_serverSetup_invitesLabel()}
							helpText={settings_serverSetup_invitesHelp()}
							{field}
						/>
					{/snippet}
				</form.Field>
				<form.Field
					name="daemon_poll"
					listeners={{ onChange: ({ value }) => (daemonPoll = value) }}
				>
					{#snippet children(field)}
						<Checkbox
							id="server-setup-daemon-poll"
							label={settings_serverSetup_daemonPollLabel()}
							helpText={daemons_mode_daemonPollDescription()}
							{field}
						/>
					{/snippet}
				</form.Field>
				<form.Field name="send_email" listeners={{ onChange: ({ value }) => (sendEmail = value) }}>
					{#snippet children(field)}
						<Checkbox
							id="server-setup-email"
							label={settings_serverSetup_emailLabel()}
							helpText={settings_serverSetup_emailHelp()}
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

				{#if needsPublicUrl}
					<form.Field
						name="public_url"
						validators={{
							onBlur: ({ value }) => (needsPublicUrl ? required(value) : undefined),
							onSubmit: ({ value }) => (needsPublicUrl ? required(value) : undefined)
						}}
					>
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
				{/if}
				{#if sendEmail}
					<div class="grid gap-4 sm:grid-cols-2">
						<form.Field
							name="smtp_relay"
							validators={{
								onBlur: ({ value }) => (sendEmail ? required(value) : undefined),
								onSubmit: ({ value }) => (sendEmail ? required(value) : undefined)
							}}
						>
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

				<CollapsibleCard title={common_advanced()} expanded={false}>
					<div class="space-y-4">
						<form.Field name="disable_registration">
							{#snippet children(field)}
								<Checkbox
									id="server-setup-disable-registration"
									label={settings_serverSetup_disableRegistrationLabel()}
									{field}
								/>
							{/snippet}
						</form.Field>
						<form.Field name="disable_update_check">
							{#snippet children(field)}
								<Checkbox
									id="server-setup-disable-update-check"
									label={settings_serverSetup_disableUpdateCheckLabel()}
									{field}
								/>
							{/snippet}
						</form.Field>
						<form.Field name="disable_download_gateway">
							{#snippet children(field)}
								<Checkbox
									id="server-setup-disable-download-gateway"
									label={settings_serverSetup_disableDownloadGatewayLabel()}
									{field}
								/>
							{/snippet}
						</form.Field>
						<div class="grid gap-4 sm:grid-cols-2">
							<form.Field name="server_admin_contact_email">
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_contactEmailLabel()}
										id="server-setup-contact-email"
										placeholder="it@example.com"
										helpText={settings_serverSetup_contactEmailHelp()}
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field name="snapshot_retention_days_override">
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_retentionLabel()}
										id="server-setup-retention"
										type="number"
										helpText={settings_serverSetup_retentionHelp()}
										{field}
									/>
								{/snippet}
							</form.Field>
						</div>
						<DocsHint
							text={settings_serverSetup_oidcHint()}
							href={docsUrl('/docs/guides/operations/oidc/')}
							linkText={settings_serverSetup_oidcLinkText()}
						/>
					</div>
				</CollapsibleCard>

				<DocsHint
					text={settings_serverSetup_defaultsHint()}
					href={docsUrl('/docs/reference/server-configuration/')}
					linkText={settings_serverSetup_configLinkText()}
				/>
			{:else if verifying}
				<div>
					<h3 class="text-base font-semibold text-primary">
						{settings_serverSetup_verifyTitle()}
					</h3>
					<p class="mt-1 text-sm text-secondary">{settings_serverSetup_verifyDesc()}</p>
				</div>
				<CodeContainer language="bash" expandable={false} maxHeight="" code={VERIFY_COMMAND} />
				<ServerTroubleshootingChecklist {method} airGapped={true} />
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
						<ServerTroubleshootingChecklist {method} airGapped={false} />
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
				<p class="text-sm text-secondary">{methodDescription}</p>
				{#if command}
					{#if command.prepare}
						<p class="text-sm font-medium text-primary">
							{settings_serverSetup_airGappedPrepareLabel()}
						</p>
						<CodeContainer
							language="bash"
							expandable={false}
							maxHeight=""
							code={command.prepare}
							onCopy={() => pushSuccess(common_copied())}
						/>
						<p class="text-sm font-medium text-primary">
							{settings_serverSetup_airGappedInstallLabel()}
						</p>
					{/if}
					<CodeContainer
						language="bash"
						expandable={false}
						maxHeight=""
						code={command.install}
						onCopy={onCopied}
						preventSelect={true}
					/>
					{#if command.install.includes(SMTP_PASSWORD_PLACEHOLDER)}
						<InlineInfo title={settings_serverSetup_smtpPasswordNote()} />
					{/if}
				{/if}
				<DocsHint
					text={settings_serverSetup_installDocsHint()}
					href={docsUrl(
						method === 'binary' ? `${INSTALL_GUIDE}&server-method=binary` : INSTALL_GUIDE
					)}
					linkText={settings_billing_license_installLinkText()}
				/>
			{/if}
		</div>
	</div>
</GenericModal>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import {
		AlertTriangle,
		BellOff,
		CheckCircle2,
		Cloud,
		CloudOff,
		Contact,
		Copy,
		Check,
		ChevronRight,
		Download,
		ExternalLink,
		Globe,
		Lock,
		Mail,
		Server,
		UserCheck
	} from '@lucide/svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import CodeContainer from '#lib/shared/components/data/CodeContainer.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import TextInput from '#lib/shared/components/forms/input/TextInput.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import ConnectionWait from '#lib/shared/components/setup/ConnectionWait.svelte';
	import {
		CONNECTION_POLL_MS,
		type ConnectionStatus
	} from '#lib/shared/components/setup/connection-status.ts';
	import FeatureCard from './FeatureCard.svelte';
	import {
		useKeyTypeAccess,
		useKeyTypeSwitch,
		type LicenseKeyType
	} from '../license-key-type.svelte.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { startSetupPayment } from '#lib/shared/billing/setup-payment.ts';
	import { getTrialDaysLeft } from '#lib/shared/utils/trial.ts';
	import ServerTroubleshootingChecklist, {
		VERIFY_COMMAND
	} from './ServerTroubleshootingChecklist.svelte';
	import {
		email as emailFormat,
		hostnameFormat,
		port,
		required,
		type FormValue
	} from '#lib/shared/components/forms/validators.ts';
	import { closeModal, modalState, openModal } from '#lib/shared/stores/modal-registry.ts';
	import { pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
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
		common_back,
		common_close,
		common_configure,
		common_copied,
		common_done,
		common_failedToCopy,
		common_features,
		common_install,
		common_next,
		daemons_emailInstallCommand,
		daemons_installCommandEmailed,
		daemons_installCopyCommand,
		daemons_installIveRunCommand,
		daemons_installReturnToCommands,
		settings_billing_license_installLinkText,
		billing_addPaymentMethod,
		common_airGapped,
		common_online,
		common_upgrade,
		discovery_learnMoreDocs,
		settings_billing_license_airGappedNeedsCard,
		settings_billing_license_airGappedOpenInvoice,
		settings_billing_license_airGappedPastDue,
		settings_billing_license_offlineKeyUpsell,
		settings_billing_license_onlineLockedUntil,
		settings_billing_license_switchAirGappedConfirm,
		settings_billing_license_switchConfirm,
		settings_billing_payInvoice,
		settings_serverSetup_deploymentAirGappedDescription,
		settings_serverSetup_deploymentOnlineDescription,
		settings_serverSetup_serverTypeStep,
		settings_serverSetup_lockedAirGapped,
		settings_serverSetup_airGappedBinaryDescription,
		settings_serverSetup_airGappedComposeDescription,
		settings_serverSetup_airGappedInstallLabel,
		settings_serverSetup_airGappedPrepareLabel,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_configLinkText,
		settings_serverSetup_connectedDesc,
		settings_serverSetup_connectedTitle,
		settings_serverSetup_contactEmailLabel,
		settings_serverSetup_defaultsHint,
		settings_serverSetup_dockerCompose,
		settings_serverSetup_featureAdminContactDescription,
		settings_serverSetup_featureAdminContactTitle,
		settings_serverSetup_featureAdminContactWithout,
		settings_serverSetup_featureDaemonPollDescription,
		settings_serverSetup_featureDaemonPollLinkText,
		settings_serverSetup_featureDaemonPollTitle,
		settings_serverSetup_featureDaemonPollWithout,
		settings_serverSetup_featureDownloadGatewayDescription,
		settings_serverSetup_featureDownloadGatewayTitle,
		settings_serverSetup_featureDownloadGatewayWithout,
		settings_serverSetup_featureEmailDescription,
		settings_serverSetup_featureEmailLinkText,
		settings_serverSetup_featureEmailTitle,
		settings_serverSetup_featureEmailWithout,
		settings_serverSetup_featureHttpsDescription,
		settings_serverSetup_featureHttpsLinkText,
		settings_serverSetup_featureHttpsTitle,
		settings_serverSetup_featureHttpsWithout,
		settings_serverSetup_featureInviteOnlyDescription,
		settings_serverSetup_featureInviteOnlyTitle,
		settings_serverSetup_featureInviteOnlyWithout,
		settings_serverSetup_featureInvitesDescription,
		settings_serverSetup_featureInvitesLinkText,
		settings_serverSetup_featureInvitesTitle,
		settings_serverSetup_featureInvitesWithout,
		settings_serverSetup_featureRetentionDescription,
		settings_serverSetup_featureRetentionLinkText,
		settings_serverSetup_featureRetentionTitle,
		settings_serverSetup_featureRetentionWithout,
		settings_serverSetup_featureUpdateCheckDescription,
		settings_serverSetup_featureUpdateCheckLinkText,
		settings_serverSetup_featureUpdateCheckTitle,
		settings_serverSetup_featureUpdateCheckWithout,
		settings_serverSetup_installDocsHint,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_openLicense,
		settings_serverSetup_publicUrlHelp,
		daemons_config_serverUrl,
		settings_serverSetup_publicUrlTitle,
		settings_serverSetup_retentionLabel,
		settings_serverSetup_smtpFromLabel,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_notSaved,
		settings_serverSetup_retentionInvalid,
		settings_serverSetup_serverUrlInvalid,
		settings_serverSetup_valueInvalid,
		settings_serverSetup_smtpPasswordHelp,
		settings_serverSetup_smtpPasswordInvalid,
		settings_serverSetup_smtpPasswordLabel,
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
	 * Installs an org's self-hosted server: the features it should have, then the settings those
	 * features need, then the command Cloud builds from them with the license key filled in, then
	 * a wait for the server's first check-in. Same flow as the daemon install wizard, and the same
	 * waiting and troubleshooting views. An air-gapped (offline-key) server never checks in, so it
	 * ends on a local check instead of the wait.
	 */

	/** Mirrors the backend's `LICENSE_KEY_PLACEHOLDER`, as `API_KEY_PLACEHOLDER` does for daemons. */
	const LICENSE_KEY_PLACEHOLDER = '<LICENSE_KEY>';
	const SMTP_PASSWORD_PLACEHOLDER = '<SMTP_PASSWORD>';

	// The command writes each value into an unquoted heredoc and then an env file, so it takes only
	// the characters the backend accepts (`is_plain` in license/install_artifacts.rs). Checked here
	// first so the field shows the problem, and for the SMTP password, which never reaches the
	// backend.
	const PLAIN = /^[A-Za-z0-9\-._~:/?#[\]@!&()*+,;=%]*$/;
	type Rule = (value: FormValue) => string | undefined;
	const plain: Rule = (value) =>
		PLAIN.test(String(value ?? '')) ? undefined : settings_serverSetup_valueInvalid();
	const smtpPasswordRule: Rule = (value) =>
		PLAIN.test(String(value ?? '')) ? undefined : settings_serverSetup_smtpPasswordInvalid();
	const serverUrl: Rule = (value) => {
		const text = String(value ?? '').trim();
		if (!text) return undefined;
		try {
			const { protocol } = new URL(text);
			if ((protocol === 'http:' || protocol === 'https:') && PLAIN.test(text)) return undefined;
		} catch {
			// Falls through to the message.
		}
		return settings_serverSetup_serverUrlInvalid();
	};
	const retentionDays: Rule = (value) => {
		if (value === '' || value == null) return undefined;
		const days = Number(value);
		return Number.isInteger(days) && days >= 0
			? undefined
			: settings_serverSetup_retentionInvalid();
	};
	/** A field's rules, checked on blur and submit while the feature it belongs to is chosen. */
	function rules(active: () => boolean, ...checks: Rule[]) {
		const check = ({ value }: { value: FormValue }) =>
			active() ? checks.map((c) => c(value)).find(Boolean) : undefined;
		return { onBlur: check, onSubmit: check };
	}
	let smtpPassword = $state('');
	const INSTALL_GUIDE = '/docs/self-hosted-server/installation/?edition=commercial';

	let isOpen = $derived($modalState.name === 'server-setup');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const organizationQuery = useOrganizationQuery();
	let checkedIn = $derived(organizationQuery.data?.license_checkin_at != null);
	const keyQuery = useCurrentLicenseKeyQuery(() => isOpen);
	let airGapped = $derived(keyQuery.data?.key_type === 'Offline');
	const access = useKeyTypeAccess(
		() => organizationQuery.data,
		() => keyQuery.data?.key_type ?? 'Online'
	);
	const keySwitch = useKeyTypeSwitch();
	// The key type chosen for this server. Leaving the server type step switches the org's key to
	// it, so the features and the command are for that key.
	let deployment = $state<LicenseKeyType>('Online');
	let chosenAirGapped = $derived(deployment === 'Offline');
	// Air-gapped is chosen but the org can't have the key yet: the card says what unlocks it.
	let deploymentBlocked = $derived(chosenAirGapped && !airGapped && !access.available);
	const docsParts = discovery_learnMoreDocs().split('%link%');
	// An air-gapped server can't reach GitHub or the download servers, so these stay on for it.
	const ALWAYS_ON_AIR_GAPPED = new Set(['disable_update_check', 'disable_download_gateway']);
	const emailMutation = useEmailServerInstallCommandMutation();

	type Step = 'deployment' | 'features' | 'configure' | 'install';
	let activeTab = $state<Step>('deployment');
	let method = $state<ServerInstallMethod>('compose');
	// The settings the install step builds from, set when the form is submitted.
	let settings = $state<ServerInstallSettings | null>(null);
	let hasCopied = $state(false);
	let status = $state<ConnectionStatus>('idle');
	// Air-gapped only: the command ran, so show the local check in place of the wait.
	let verifying = $state(false);

	// Built as soon as the form is submitted, so a setting the backend refuses keeps the user on
	// the step they submitted from instead of landing on an empty Install step.
	const commandQuery = useServerInstallCommandQuery(
		() => settings,
		() => isOpen
	);
	let advancing = $state(false);
	$effect(() => {
		if (!advancing) return;
		if (commandQuery.isSuccess) {
			advancing = false;
			activeTab = 'install';
		} else if (commandQuery.isError) {
			advancing = false;
		}
	});

	// The key and the SMTP password are filled in here, so Cloud builds the command without them.
	function withSecrets(text: string): string {
		const key = keyQuery.data?.key;
		let filled = key ? text.replaceAll(LICENSE_KEY_PLACEHOLDER, key) : text;
		if (smtpPassword) filled = filled.replaceAll(SMTP_PASSWORD_PLACEHOLDER, smtpPassword);
		return filled;
	}

	let command = $derived.by(() => {
		const artifacts = commandQuery.data;
		if (!artifacts || !keyQuery.data?.key) return null;
		const { prepare, install } = artifacts[method];
		return { prepare: prepare ?? null, install: withSecrets(install) };
	});

	const form = createForm(() => ({
		defaultValues: {
			invites: false,
			daemon_poll: false,
			send_email: false,
			use_secure_session_cookies: false,
			disable_registration: false,
			admin_contact: false,
			retention: false,
			disable_update_check: false,
			disable_download_gateway: false,
			public_url: '',
			smtp_relay: '',
			smtp_port: '',
			smtp_username: '',
			smtp_email: '',
			smtp_password: '',
			server_admin_contact_email: '',
			snapshot_retention_days_override: ''
		},
		onSubmit: ({ value }) => {
			const text = (v: string) => v.trim() || null;
			// Number inputs hand back a number once typed in, and '' while empty.
			const number = (v: string | number) => (String(v).trim() ? Number(v) : null);
			const email = value.send_email;
			// Kept in the browser: it goes into the copied command, never into `settings`.
			smtpPassword = email ? value.smtp_password : '';
			settings = {
				public_url: needsPublicUrl ? text(value.public_url) : null,
				use_secure_session_cookies: value.use_secure_session_cookies,
				smtp_relay: email ? text(value.smtp_relay) : null,
				smtp_port: email ? number(value.smtp_port) : null,
				smtp_username: email ? text(value.smtp_username) : null,
				smtp_email: email ? text(value.smtp_email) : null,
				disable_registration: value.disable_registration,
				server_admin_contact_email: value.admin_contact
					? text(value.server_admin_contact_email)
					: null,
				snapshot_retention_days_override: value.retention
					? number(value.snapshot_retention_days_override)
					: null,
				disable_update_check: value.disable_update_check,
				disable_download_gateway: value.disable_download_gateway,
				air_gapped: airGapped
			};
			hasCopied = false;
			advancing = true;
			// Features with nothing to fill in submit straight from Features, which has its own event.
			if (activeTab === 'configure') {
				trackEvent('server_setup_step_completed', {
					step: 'configure',
					smtp_password_filled: email && smtpPassword !== ''
				});
			}
		}
	}));

	// The form's values aren't tracked by `$derived`, so the chosen features are mirrored here.
	let values = $state({ ...form.state.values });
	$effect(() => {
		const { unsubscribe } = form.store.subscribe(() => {
			values = { ...form.state.values };
		});
		return unsubscribe;
	});

	let needsPublicUrl = $derived(values.invites || values.daemon_poll || values.send_email);
	// Features that need nothing typed in skip the Configure step.
	let needsSettings = $derived(needsPublicUrl || values.admin_contact || values.retention);

	type FeatureField =
		| 'invites'
		| 'daemon_poll'
		| 'send_email'
		| 'use_secure_session_cookies'
		| 'disable_registration'
		| 'admin_contact'
		| 'retention'
		| 'disable_update_check'
		| 'disable_download_gateway';

	interface Feature {
		field: FeatureField;
		Icon: IconComponent;
		title: () => string;
		description: () => string;
		without: () => string;
		docs?: { path: string; linkText: () => string };
	}

	const FEATURES: Feature[] = [
		{
			field: 'invites',
			Icon: entities.getIconComponent('Invite'),
			title: () => settings_serverSetup_featureInvitesTitle(),
			description: () => settings_serverSetup_featureInvitesDescription(),
			without: () => settings_serverSetup_featureInvitesWithout(),
			docs: {
				path: '/docs/using-scanopy/organization/',
				linkText: () => settings_serverSetup_featureInvitesLinkText()
			}
		},
		{
			field: 'daemon_poll',
			Icon: entities.getIconComponent('Daemon'),
			title: () => settings_serverSetup_featureDaemonPollTitle(),
			description: () => settings_serverSetup_featureDaemonPollDescription(),
			without: () => settings_serverSetup_featureDaemonPollWithout(),
			docs: {
				path: '/docs/plan-your-deployment/daemons/#choosing-a-polling-mode',
				linkText: () => settings_serverSetup_featureDaemonPollLinkText()
			}
		},
		{
			field: 'send_email',
			Icon: Mail as IconComponent,
			title: () => settings_serverSetup_featureEmailTitle(),
			description: () => settings_serverSetup_featureEmailDescription(),
			without: () => settings_serverSetup_featureEmailWithout(),
			docs: {
				path: '/docs/reference/server-configuration/#smtp-configuration',
				linkText: () => settings_serverSetup_featureEmailLinkText()
			}
		},
		{
			field: 'use_secure_session_cookies',
			Icon: Lock as IconComponent,
			title: () => settings_serverSetup_featureHttpsTitle(),
			description: () => settings_serverSetup_featureHttpsDescription(),
			without: () => settings_serverSetup_featureHttpsWithout(),
			docs: {
				path: '/docs/troubleshooting/self-hosted-server/#reverse-proxy-setup',
				linkText: () => settings_serverSetup_featureHttpsLinkText()
			}
		}
	];

	const ADVANCED: Feature[] = [
		{
			field: 'disable_registration',
			Icon: UserCheck as IconComponent,
			title: () => settings_serverSetup_featureInviteOnlyTitle(),
			description: () => settings_serverSetup_featureInviteOnlyDescription(),
			without: () => settings_serverSetup_featureInviteOnlyWithout()
		},
		{
			field: 'admin_contact',
			Icon: Contact as IconComponent,
			title: () => settings_serverSetup_featureAdminContactTitle(),
			description: () => settings_serverSetup_featureAdminContactDescription(),
			without: () => settings_serverSetup_featureAdminContactWithout()
		},
		{
			field: 'retention',
			Icon: entities.getIconComponent('Snapshot'),
			title: () => settings_serverSetup_featureRetentionTitle(),
			description: () => settings_serverSetup_featureRetentionDescription(),
			without: () => settings_serverSetup_featureRetentionWithout(),
			docs: {
				path: '/docs/using-scanopy/topology/#snapshots',
				linkText: () => settings_serverSetup_featureRetentionLinkText()
			}
		},
		{
			field: 'disable_update_check',
			Icon: BellOff as IconComponent,
			title: () => settings_serverSetup_featureUpdateCheckTitle(),
			description: () => settings_serverSetup_featureUpdateCheckDescription(),
			without: () => settings_serverSetup_featureUpdateCheckWithout(),
			docs: {
				path: '/docs/self-hosted-server/upgrading/',
				linkText: () => settings_serverSetup_featureUpdateCheckLinkText()
			}
		},
		{
			field: 'disable_download_gateway',
			Icon: Download as IconComponent,
			title: () => settings_serverSetup_featureDownloadGatewayTitle(),
			description: () => settings_serverSetup_featureDownloadGatewayDescription(),
			without: () => settings_serverSetup_featureDownloadGatewayWithout()
		}
	];

	// The deployment starts at the org's key type. Advanced starts open for an air-gapped key, so
	// the cards locked on for it are in view.
	let showAdvanced = $state(false);
	let deploymentApplied = $state(false);
	$effect(() => {
		if (!isOpen) {
			deploymentApplied = false;
			return;
		}
		if (deploymentApplied || keyQuery.data == null) return;
		deploymentApplied = true;
		deployment = keyQuery.data.key_type;
		showAdvanced = deployment === 'Offline';
	});

	function chooseDeployment(type: LicenseKeyType) {
		deployment = type;
		if (type === 'Offline') showAdvanced = true;
	}

	// Both keep the setup open beneath: the plan picker and the payment dialog stack on it, and
	// the air-gapped card unlocks once the org has the plan and a way to pay.
	function upgradeForAirGapped() {
		chooseDeployment('Offline');
		triggerUpgrade({
			source: 'server_setup',
			surface: 'server_setup',
			feature: 'air_gapped_deployment',
			hosting: 'self_hosted'
		});
	}

	function addCardForAirGapped() {
		chooseDeployment('Offline');
		const org = organizationQuery.data;
		startSetupPayment({ org, source: 'server_setup', trialDaysLeft: getTrialDaysLeft(org) });
	}

	// The key the org holds. Features opens once the chosen server type matches it, since leaving
	// the server type step is what switches the key.
	let keyMatchesDeployment = $derived(deployment === (keyQuery.data?.key_type ?? 'Online'));

	let tabs = $derived<ModalTab[]>([
		{ id: 'deployment', label: settings_serverSetup_serverTypeStep() },
		{ id: 'features', label: common_features(), disabled: !keyMatchesDeployment },
		// Shown only when a chosen feature needs details; otherwise Features leads to Install.
		...(needsSettings ? [{ id: 'configure', label: common_configure() }] : []),
		{ id: 'install', label: common_install(), disabled: settings == null }
	]);

	function resetProgress() {
		status = 'idle';
		verifying = false;
	}

	function handleTabChange(id: string) {
		if (
			id === 'deployment' ||
			(id === 'features' && keyMatchesDeployment) ||
			(id === 'configure' && needsSettings) ||
			(id === 'install' && settings != null)
		) {
			activeTab = id;
			resetProgress();
		}
	}

	// One event per step shown, for the step-by-step dropoff funnel.
	let lastViewedStep = $state<Step | null>(null);
	$effect(() => {
		if (!isOpen) {
			lastViewedStep = null;
			return;
		}
		if (activeTab !== lastViewedStep) {
			lastViewedStep = activeTab;
			trackEvent('server_setup_step_viewed', { step: activeTab });
		}
	});

	// Leaving the server type step switches the key when the type chosen isn't the one held, so
	// the features and the command that follow are for that key.
	async function handleDeploymentNext() {
		if (deploymentBlocked || keySwitch.switching) return;
		const keySwitched = !keyMatchesDeployment;
		if (
			keySwitched &&
			!(await keySwitch.switchKeyType(deployment, {
				isTrialing: access.isTrialing,
				source: 'server_setup'
			}))
		) {
			return;
		}
		trackEvent('server_setup_step_completed', {
			step: 'deployment',
			deployment: chosenAirGapped ? 'air_gapped' : 'online',
			key_switched: keySwitched
		});
		activeTab = 'features';
	}

	// The features chosen, sent when the user leaves Features, so the choice is recorded even
	// when they stop on the next step.
	function handleFeaturesNext() {
		const chosen = {
			invites: values.invites,
			daemon_poll: values.daemon_poll,
			send_email: values.send_email,
			https: values.use_secure_session_cookies,
			invite_only: values.disable_registration,
			admin_contact: values.admin_contact,
			retention: values.retention,
			skip_update_check: values.disable_update_check || chosenAirGapped,
			github_downloads: values.disable_download_gateway || chosenAirGapped
		};
		trackEvent('server_setup_step_completed', {
			step: 'features',
			...chosen,
			feature_count: Object.values(chosen).filter(Boolean).length,
			advanced_opened: showAdvanced,
			air_gapped: airGapped,
			needs_configure: needsSettings
		});
		if (needsSettings) activeTab = 'configure';
		else form.handleSubmit();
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
		activeTab = 'deployment';
		advancing = false;
		resetProgress();
		hasCopied = false;
		trackEvent('server_setup_opened', {});
	}

	function handleClose() {
		trackEvent('server_setup_closed', {
			step: activeTab,
			status: verifying ? 'verifying' : status
		});
		closeModal();
	}

	let actions = $derived.by<ModalAction[]>(() => {
		if (activeTab === 'deployment') {
			return [
				{
					role: 'primary',
					label: common_next(),
					onClick: handleDeploymentNext,
					busy: keySwitch.switching,
					disabled: keySwitch.switching || deploymentBlocked
				}
			];
		}
		if (activeTab === 'features') {
			return [
				{ role: 'secondary', label: common_back(), onClick: () => (activeTab = 'deployment') },
				{
					role: 'primary',
					label: common_next(),
					onClick: handleFeaturesNext,
					disabled: advancing
				}
			];
		}
		if (activeTab === 'configure') {
			return [
				{ role: 'secondary', label: common_back(), onClick: () => (activeTab = 'features') },
				{
					role: 'primary',
					label: common_next(),
					onClick: () => form.handleSubmit(),
					disabled: advancing
				}
			];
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

{#snippet deploymentCard(
	type: LicenseKeyType,
	Icon: IconComponent,
	title: string,
	description: string,
	disabled: boolean,
	details: Snippet | null
)}
	{@const selected = deployment === type}
	<div class="card-static card p-0 {selected ? 'card-selected' : ''}">
		<label
			class="flex items-start gap-3 p-4 {disabled ? 'cursor-default' : 'cursor-pointer'}"
			for="server-setup-deployment-{type}"
		>
			<input
				type="radio"
				id="server-setup-deployment-{type}"
				name="server-setup-deployment"
				class="checkbox-card mt-1 h-4 w-4 shrink-0"
				checked={selected}
				{disabled}
				onchange={() => chooseDeployment(type)}
			/>
			<div
				class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {selected
					? 'bg-blue-500/20 text-blue-400'
					: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
			>
				<Icon class="h-5 w-5" />
			</div>
			<div class="min-w-0 space-y-2">
				<div>
					<div class="text-sm font-medium text-primary">{title}</div>
					<p class="mt-1 text-sm text-secondary">{description}</p>
				</div>
				{#if details}
					{@render details()}
				{/if}
			</div>
		</label>
	</div>
{/snippet}

<!-- What the online card can't do while an air-gapped key is current. -->
{#snippet onlineDetails()}
	<p class="text-sm text-tertiary">
		{settings_billing_license_onlineLockedUntil({ date: access.switchBackDate ?? '' })}
	</p>
{/snippet}

<!-- What the air-gapped card needs before it can be used, or what choosing it does. -->
{#snippet airGappedDetails()}
	<div class="space-y-2 text-sm">
		<p class="text-secondary">
			{docsParts[0]}<a
				href={docsUrl(INSTALL_GUIDE)}
				target="_blank"
				rel="external noopener noreferrer"
				class="text-blue-500 hover:underline"
				>{settings_billing_license_installLinkText()}<ExternalLink
					class="ml-0.5 inline h-3 w-3"
				/></a
			>{docsParts[1] ?? ''}
		</p>
		{#if !airGapped && access.blocker === 'plan'}
			<p class="text-tertiary">
				{settings_billing_license_offlineKeyUpsell()}
				<button type="button" class="text-link hover:underline" onclick={upgradeForAirGapped}>
					{common_upgrade()}
				</button>
			</p>
		{:else if !airGapped && access.blocker === 'payment'}
			<p class="text-tertiary">
				{settings_billing_license_airGappedNeedsCard()}
				<button type="button" class="text-link hover:underline" onclick={addCardForAirGapped}>
					{billing_addPaymentMethod()}
				</button>
			</p>
		{:else if !airGapped && access.blocker === 'pastDue'}
			<p class="text-tertiary">{settings_billing_license_airGappedPastDue()}</p>
		{:else if !airGapped && access.blocker === 'openInvoice'}
			<p class="text-tertiary">
				{settings_billing_license_airGappedOpenInvoice()}
				{#if access.openInvoiceUrl}
					<!-- eslint-disable svelte/no-navigation-without-resolve -->
					<a
						href={access.openInvoiceUrl}
						target="_blank"
						rel="external noopener noreferrer"
						class="text-link hover:underline"
					>
						{settings_billing_payInvoice()}
					</a>
					<!-- eslint-enable svelte/no-navigation-without-resolve -->
				{/if}
			</p>
		{:else if chosenAirGapped && !airGapped}
			<!-- Choosing it is a purchase on a trial, so the charge is said before Next makes it. -->
			<p class="text-tertiary">
				{access.isTrialing && access.chargeAmount != null
					? settings_billing_license_switchConfirm({ amount: access.chargeAmount })
					: settings_billing_license_switchAirGappedConfirm()}
			</p>
		{/if}
	</div>
{/snippet}

<!-- Which key the server runs on. Air-gapped stays in view on every plan, with what unlocks it. -->
{#snippet deploymentCards()}
	<div class="grid gap-3">
		{@render deploymentCard(
			'Online',
			Cloud as IconComponent,
			common_online(),
			settings_serverSetup_deploymentOnlineDescription(),
			access.switchBackDate != null,
			access.switchBackDate != null ? onlineDetails : null
		)}
		{@render deploymentCard(
			'Offline',
			CloudOff as IconComponent,
			common_airGapped(),
			settings_serverSetup_deploymentAirGappedDescription(),
			!airGapped && access.blocker != null,
			airGappedDetails
		)}
	</div>
{/snippet}

{#snippet featureCards(features: Feature[])}
	<div class="grid gap-3">
		{#each features as feature (feature.field)}
			<form.Field name={feature.field}>
				{#snippet children(field)}
					<FeatureCard
						{field}
						id="server-setup-{feature.field}"
						Icon={feature.Icon}
						title={feature.title()}
						description={feature.description()}
						without={feature.without()}
						docs={feature.docs
							? { href: docsUrl(feature.docs.path), linkText: feature.docs.linkText() }
							: undefined}
						lockedReason={chosenAirGapped && ALWAYS_ON_AIR_GAPPED.has(feature.field)
							? settings_serverSetup_lockedAirGapped()
							: undefined}
					/>
				{/snippet}
			</form.Field>
		{/each}
	</div>
{/snippet}

{#snippet sectionHeading(Icon: IconComponent, title: string)}
	<div class="flex items-center gap-2">
		<Icon class="h-4 w-4 text-secondary" />
		<h3 class="text-sm font-semibold text-primary">{title}</h3>
	</div>
{/snippet}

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
		<!-- A form, so Enter submits a step and the password field sits in one, as browsers expect. -->
		<form
			class="flex-1 space-y-4 overflow-auto p-4 sm:p-6"
			onsubmit={(e) => {
				e.preventDefault();
				if (advancing) return;
				if (activeTab === 'deployment') handleDeploymentNext();
				else if (activeTab === 'features') handleFeaturesNext();
				else if (activeTab === 'configure') form.handleSubmit();
			}}
		>
			{#if activeTab === 'deployment'}
				{@render deploymentCards()}
			{:else if activeTab === 'features'}
				{@render featureCards(FEATURES)}

				<button
					type="button"
					class="flex items-center gap-1 text-sm text-link hover:underline"
					aria-expanded={showAdvanced}
					onclick={() => (showAdvanced = !showAdvanced)}
				>
					<ChevronRight class="h-4 w-4 transition-transform {showAdvanced ? 'rotate-90' : ''}" />
					{common_advanced()}
				</button>
				{#if showAdvanced}
					{@render featureCards(ADVANCED)}
				{/if}
			{:else if activeTab === 'configure'}
				<InlineInfo title={settings_serverSetup_notSaved()} />
				{#if needsPublicUrl}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(Globe as IconComponent, settings_serverSetup_publicUrlTitle())}
						<form.Field
							name="public_url"
							validators={rules(() => needsPublicUrl, required, serverUrl)}
						>
							{#snippet children(field)}
								<TextInput
									label={daemons_config_serverUrl()}
									id="server-setup-public-url"
									placeholder="http://your-server:60072"
									helpText={settings_serverSetup_publicUrlHelp()}
									required
									{field}
								/>
							{/snippet}
						</form.Field>
					</section>
				{/if}

				{#if values.send_email}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(
							Mail as IconComponent,
							settings_serverSetup_featureEmailTitle()
						)}
						<div class="grid gap-4 sm:grid-cols-2">
							<form.Field
								name="smtp_relay"
								validators={rules(() => values.send_email, required, hostnameFormat)}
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
							<form.Field name="smtp_port" validators={rules(() => values.send_email, port)}>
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
							<form.Field
								name="smtp_username"
								validators={rules(() => values.send_email, required, plain)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_smtpUsernameLabel()}
										id="server-setup-smtp-username"
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field
								name="smtp_email"
								validators={rules(() => values.send_email, required, emailFormat)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_smtpFromLabel()}
										id="server-setup-smtp-from"
										placeholder="scanopy@example.com"
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field
								name="smtp_password"
								validators={rules(() => values.send_email, smtpPasswordRule)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_smtpPasswordLabel()}
										id="server-setup-smtp-password"
										type="password"
										autocomplete="new-password"
										helpText={settings_serverSetup_smtpPasswordHelp()}
										{field}
									/>
								{/snippet}
							</form.Field>
						</div>
					</section>
				{/if}

				{#if values.admin_contact}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(
							Contact as IconComponent,
							settings_serverSetup_featureAdminContactTitle()
						)}
						<form.Field
							name="server_admin_contact_email"
							validators={rules(() => values.admin_contact, required, emailFormat)}
						>
							{#snippet children(field)}
								<TextInput
									label={settings_serverSetup_contactEmailLabel()}
									id="server-setup-contact-email"
									placeholder="it@example.com"
									required
									{field}
								/>
							{/snippet}
						</form.Field>
					</section>
				{/if}

				{#if values.retention}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(
							entities.getIconComponent('Snapshot'),
							settings_serverSetup_featureRetentionTitle()
						)}
						<form.Field
							name="snapshot_retention_days_override"
							validators={rules(() => values.retention, required, retentionDays)}
						>
							{#snippet children(field)}
								<TextInput
									label={settings_serverSetup_retentionLabel()}
									id="server-setup-retention"
									type="number"
									placeholder="90"
									required
									{field}
								/>
							{/snippet}
						</form.Field>
					</section>
				{/if}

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
				<CodeContainer
					language="bash"
					expandable={false}
					maxHeight=""
					showLineNumbers={false}
					code={VERIFY_COMMAND}
				/>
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
						trackEvent('server_setup_method_selected', { method });
					}}
					size="md"
				/>
				<p class="text-sm text-secondary">{methodDescription}</p>
				{#if command}
					{#if command.install.includes(SMTP_PASSWORD_PLACEHOLDER)}
						<InlineWarning title={settings_serverSetup_smtpPasswordNote()} />
					{/if}
					{#if command.prepare}
						<p class="text-sm font-medium text-primary">
							{settings_serverSetup_airGappedPrepareLabel()}
						</p>
						<CodeContainer
							language="bash"
							expandable={false}
							maxHeight=""
							showLineNumbers={false}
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
						showLineNumbers={false}
						code={command.install}
						onCopy={onCopied}
						preventSelect={true}
					/>
				{/if}
				<DocsHint
					text={settings_serverSetup_installDocsHint()}
					href={docsUrl(
						method === 'binary' ? `${INSTALL_GUIDE}&server-method=binary` : INSTALL_GUIDE
					)}
					linkText={settings_billing_license_installLinkText()}
				/>
			{/if}
		</form>
	</div>
</GenericModal>

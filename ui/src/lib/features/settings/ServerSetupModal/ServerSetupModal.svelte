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
		Database,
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
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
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
	import FeatureRow from './FeatureRow.svelte';
	import AirGappedBlockerNotice from '../AirGappedBlockerNotice.svelte';
	import HoverPopover from '#lib/shared/components/data/HoverPopover.svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import {
		useKeyTypeAccess,
		usePlanSwitch,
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
	import { billingPlans, entities } from '#lib/shared/stores/metadata.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { isLicenseTrialPending } from '#lib/features/organizations/types.ts';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import { ApiError } from '#lib/api/client.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { useCurrentUserQuery } from '#lib/features/auth/queries.ts';
	import {
		useCreateLicenseKeyMutation,
		useCurrentLicenseKeyQuery,
		useEmailServerInstallCommandMutation,
		useServerInstallCommandQuery,
		type ServerArch,
		type ServerDistro,
		type ServerInstallMethod,
		type ServerInstallSettings
	} from '#lib/features/billing/queries.ts';
	import {
		common_arm64,
		common_back,
		common_close,
		common_configure,
		common_copied,
		common_failedToCopy,
		common_features,
		common_install,
		common_next,
		common_other,
		common_x86,
		daemons_emailInstallCommand,
		daemons_installCommandEmailed,
		daemons_installCopyCommand,
		daemons_installIveRunCommand,
		daemons_installReturnToCommands,
		settings_billing_license_installLinkText,
		common_airGapped,
		common_online,
		settings_billing_changePlan,
		settings_billing_license_onlineLockedUntil,
		settings_serverSetup_deploymentAirGappedDescription,
		settings_serverSetup_deploymentOnlineDescription,
		settings_serverSetup_serverTypeStep,
		settings_serverSetup_airGappedCommitment,
		settings_serverSetup_airGappedTrialCommitment,
		settings_serverSetup_generateKeyStartTrial,
		settings_serverSetup_generateKey,
		settings_serverSetup_planSwitchPending,
		settings_serverSetup_airGappedSwitchesPlan,
		settings_serverSetup_trialEndsNote,
		settings_serverSetup_trialStarted,
		settings_serverSetup_trialUsed,
		billing_lapsedBannerCta,
		settings_serverSetup_lockedAirGapped,
		settings_serverSetup_airGappedBinaryDescription,
		settings_serverSetup_airGappedBinaryExistingDbDescription,
		settings_serverSetup_airGappedBinaryOtherDescription,
		settings_serverSetup_binaryExistingDbDescription,
		settings_serverSetup_databaseHostLabel,
		settings_serverSetup_databaseNameHelp,
		settings_serverSetup_databaseNameLabel,
		settings_serverSetup_databasePartInvalid,
		settings_serverSetup_databasePasswordLabel,
		settings_serverSetup_databasePasswordNote,
		settings_serverSetup_databasePortLabel,
		settings_serverSetup_databaseUsernameLabel,
		settings_serverSetup_featureExternalDatabaseDescription,
		settings_serverSetup_featureExternalDatabaseTitle,
		settings_serverSetup_featureExternalDatabaseWithout,
		settings_serverSetup_airGappedComposeDescription,
		settings_serverSetup_airGappedInstallLabel,
		settings_serverSetup_airGappedDaemonBundle,
		settings_serverSetup_airGappedPrepareLabel,
		settings_serverSetup_archLabel,
		settings_serverSetup_methodLabel,
		settings_serverSetup_copyDownloadCommand,
		settings_serverSetup_copyServerCommand,
		settings_serverSetup_detectHint,
		settings_serverSetup_detectHintWithOs,
		settings_serverSetup_binaryDescription,
		settings_serverSetup_composeDescription,
		settings_serverSetup_configLinkText,
		settings_serverSetup_connectedDesc,
		settings_serverSetup_connectedTitle,
		settings_serverSetup_nextStepsMaintenance,
		settings_serverSetup_nextStepsQuickStart,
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
		settings_serverSetup_featureIntegratedDaemonDescription,
		settings_serverSetup_featureIntegratedDaemonLinkText,
		settings_serverSetup_featureIntegratedDaemonTitle,
		settings_serverSetup_featureIntegratedDaemonWithout,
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
		settings_serverSetup_alreadyOnTitle,
		settings_serverSetup_choicesTitle,
		settings_serverSetup_installDocsHint,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_osDebian12,
		settings_serverSetup_osDebian13,
		settings_serverSetup_osLabel,
		settings_serverSetup_pickArch,
		settings_serverSetup_pickArchAndOs,
		settings_serverSetup_pickMethod,
		settings_serverSetup_pickMethodAndArch,
		settings_serverSetup_pickOs,
		settings_serverSetup_osUbuntu2204,
		settings_serverSetup_osUbuntu2404,
		settings_serverSetup_openLicense,
		settings_serverSetup_openServer,
		settings_serverSetup_serverAddressUnknown,
		settings_serverSetup_publicUrlHelp,
		daemons_config_serverUrl,
		settings_serverSetup_publicUrlTitle,
		settings_serverSetup_publicUrlUseDaemonPoll,
		settings_serverSetup_publicUrlUseEmail,
		settings_serverSetup_publicUrlUseInvites,
		settings_serverSetup_retentionLabel,
		settings_serverSetup_smtpFromLabel,
		settings_serverSetup_smtpPasswordNote,
		settings_serverSetup_notSaved,
		settings_serverSetup_notSavedPasswords,
		settings_serverSetup_passwordHelp,
		settings_serverSetup_retentionInvalid,
		settings_serverSetup_serverUrlInvalid,
		settings_serverSetup_valueInvalid,
		settings_serverSetup_smtpPasswordInvalid,
		settings_serverSetup_smtpPasswordLabel,
		settings_serverSetup_smtpPortLabel,
		settings_serverSetup_smtpRelayLabel,
		settings_serverSetup_smtpUsernameLabel,
		settings_serverSetup_title,
		settings_serverSetup_troubleTitle,
		settings_serverSetup_runningTitle,
		settings_serverSetup_verifyDesc,
		settings_serverSetup_verifyNo,
		settings_serverSetup_verifyTitle,
		settings_serverSetup_verifyTroubleTitle,
		settings_serverSetup_verifyYes,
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
	/** Mirrors the backend's `DATABASE_PASSWORD_PLACEHOLDER`, inside the database URL. */
	const DATABASE_PASSWORD_PLACEHOLDER = '<DATABASE_PASSWORD>';
	/**
	 * The password as it sits in the database URL: every character but letters, digits and `-._~`
	 * percent-encoded, so `@`, `/` or `:` can't end it early and a quote, `$` or space can't change
	 * the env file or heredoc it's written in. Any password then works.
	 */
	function encodeUrlPassword(password: string): string {
		return encodeURIComponent(password).replace(
			/[!'()*]/g,
			(c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`
		);
	}

	// The command writes each value into an unquoted heredoc and then an env file, so it takes only
	// the characters the backend accepts (`is_plain` in license/install_artifacts.rs). Checked here
	// first so the field shows the problem, and for the SMTP password, which never reaches the
	// backend.
	const PLAIN = /^[A-Za-z0-9\-._~:/?#[\]@!&()*+,;=%]*$/;
	type Rule = (value: FormValue) => string | undefined;
	const plain: Rule = (value) =>
		PLAIN.test(String(value ?? '')) ? undefined : settings_serverSetup_valueInvalid();
	// A database name or user sits in the URL as typed (`ExternalDatabase::validate`).
	const databasePart: Rule = (value) =>
		/^[A-Za-z0-9._-]*$/.test(String(value ?? '').trim())
			? undefined
			: settings_serverSetup_databasePartInvalid();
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
	let databasePassword = $state('');
	const INSTALL_GUIDE = '/docs/self-hosted-server/installation/?edition=commercial';
	// A first install downloads the server's images or binary before it starts, which took about two
	// minutes in testing, and the command then waits up to three more for the server to come up. The
	// daemon's 45 seconds would show the troubleshooting steps while the command is still running.
	const SERVER_CONNECTION_WAIT_MS = 5 * 60_000;
	const QUICK_START = '/docs/quick-start/?hosting=self-hosted';
	const MAINTENANCE_GUIDE = '/docs/self-hosted-server/maintenance/?edition=commercial';

	let isOpen = $derived($modalState.name === 'server-setup');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const organizationQuery = useOrganizationQuery();
	let checkedIn = $derived(organizationQuery.data?.license_checkin_at != null);
	// The first key an org is issued starts its trial, so while the trial is pending the key is
	// never read: the install step's button mints it, and the mint fills this query's cache. Reading
	// it alongside the mint would start the trial from two requests at once.
	let isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	let trialPending = $derived(isLicenseTrialPending(organizationQuery.data, isCloudDeployment));
	const keyQuery = useCurrentLicenseKeyQuery(
		() => isOpen && configQuery.data != null && organizationQuery.data != null && !trialPending
	);
	let keyRefused = $derived(
		keyQuery.error instanceof ApiError && keyQuery.error.code === 'billing_subscription_required'
	);
	// The trial's length, and the date it would end if it started now.
	let trialDays = $derived(
		billingPlans.getMetadata(organizationQuery.data?.plan?.type ?? null).trial_days ?? 0
	);
	let trialEndsIfStarted = $derived(
		formatLongDate(new Date(Date.now() + trialDays * 24 * 60 * 60 * 1000))
	);
	// The type of the key the org holds, if any.
	// A failed refetch keeps the last key in the query, so a key the server has since refused (the
	// trial used, no plan chosen) is dropped here rather than shown.
	let heldKey = $derived(keyRefused ? undefined : keyQuery.data);
	let heldKeyType = $derived(heldKey?.key_type ?? null);
	const access = useKeyTypeAccess(
		() => organizationQuery.data,
		() => heldKeyType ?? 'Online'
	);
	const createKeyMutation = useCreateLicenseKeyMutation();
	const planSwitch = usePlanSwitch();
	let generating = $state(false);
	// Why the last key request failed, said beside the button: the trial couldn't start (the
	// button retries), or the plan change didn't come through.
	let generateError = $state<string | null>(null);
	// The org has used its trial, so it chooses a plan before it gets a key: said by the key
	// request on opening, or by the button's.
	let trialUsedOnRequest = $state(false);
	let trialUsed = $derived(trialUsedOnRequest || keyRefused);
	// The key type chosen for this server. The install step issues a key of this type.
	let deployment = $state<LicenseKeyType>('Online');
	let airGapped = $derived(deployment === 'Offline');
	// The org holds a key of the chosen type, so the install step shows its command.
	let keyMatches = $derived(heldKeyType === deployment);
	// Air-gapped is chosen but the org can't have the key yet: the card says what unlocks it.
	let deploymentBlocked = $derived(airGapped && heldKeyType !== 'Offline' && !access.available);
	// An air-gapped server can't reach GitHub, so the command turns the release check off.
	const ON_FOR_AIR_GAPPED = new Set(['disable_update_check']);
	const emailMutation = useEmailServerInstallCommandMutation();

	type Step = 'deployment' | 'features' | 'configure' | 'install';
	let activeTab = $state<Step>('deployment');
	// How the server is installed, and for air-gapped its architecture and OS: each starts unset, so
	// the user picks every one before the command shows.
	let method = $state<ServerInstallMethod | null>(null);
	// The settings the install step builds from, set when the form is submitted.
	let settings = $state<ServerInstallSettings | null>(null);
	let hasCopied = $state(false);
	// Air-gapped only: the server's architecture and OS, picked on the install step. The download
	// runs on another machine, so it can't detect them.
	let arch = $state<ServerArch | null>(null);
	let distro = $state<ServerDistro | null>(null);
	// The command is fetched as soon as the settings are, so the step opens without waiting. Until
	// the user picks, the architecture and OS it's fetched for are placeholders it doesn't show.
	let requestSettings = $derived(
		settings && { ...settings, arch: arch ?? 'amd64', distro: distro ?? 'debian12' }
	);
	// On an existing database the binary installs no PostgreSQL, so the server's OS doesn't matter.
	let existingDatabase = $derived(settings?.external_database != null);
	let asksOs = $derived(airGapped && method === 'binary' && !existingDatabase);
	let choicesComplete = $derived(
		method != null && (!airGapped || (arch != null && (!asksOs || distro != null)))
	);
	// The air-gapped platform picks, for the install events. An online install picks neither.
	let platform = $derived(airGapped ? { arch, distro: asksOs ? distro : null } : {});
	// Names the choices still missing, where the commands will appear once they are made.
	let pickHint = $derived.by(() => {
		const needArch = airGapped && arch == null;
		const needOs = asksOs && distro == null;
		if (method == null)
			return needArch
				? settings_serverSetup_pickMethodAndArch()
				: settings_serverSetup_pickMethod();
		if (needArch)
			return needOs ? settings_serverSetup_pickArchAndOs() : settings_serverSetup_pickArch();
		if (needOs) return settings_serverSetup_pickOs();
		return null;
	});
	// Air-gapped only: the download command was copied, so the footer offers the server command.
	let copiedPrepare = $state(false);

	function resetCopied() {
		hasCopied = false;
		copiedPrepare = false;
	}
	let status = $state<ConnectionStatus>('idle');
	// Air-gapped only: the command ran, so the user checks the server themselves and says whether
	// it runs. The troubleshooting steps show only when it doesn't.
	let verifyResult = $state<'asking' | 'running' | 'trouble' | null>(null);

	function answerVerify(running: boolean) {
		verifyResult = running ? 'running' : 'trouble';
		trackEvent('server_setup_verified', { running, method, ...platform });
	}

	// Built as soon as the form is submitted, so a setting the backend refuses keeps the user on
	// the step they submitted from instead of landing on an empty Install step.
	const commandQuery = useServerInstallCommandQuery(
		() => requestSettings,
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

	// The key and the passwords are filled in here, so Cloud builds the command without them.
	function withSecrets(text: string): string {
		const key = heldKey?.key;
		let filled = key ? text.replaceAll(LICENSE_KEY_PLACEHOLDER, key) : text;
		if (smtpPassword) filled = filled.replaceAll(SMTP_PASSWORD_PLACEHOLDER, smtpPassword);
		if (databasePassword)
			filled = filled.replaceAll(
				DATABASE_PASSWORD_PLACEHOLDER,
				encodeUrlPassword(databasePassword)
			);
		return filled;
	}

	let command = $derived.by(() => {
		const artifacts = commandQuery.data;
		if (!artifacts || !keyMatches || !heldKey?.key || !choicesComplete || method == null)
			return null;
		const { prepare, install } = artifacts[method];
		return { prepare: prepare ?? null, install: withSecrets(install) };
	});

	const form = createForm(() => ({
		defaultValues: {
			// On unless the user unchecks it, so a first scan starts without installing a daemon.
			integrated_daemon: true,
			// On by default, since they ask for the same server address: a team server needs both.
			invites: true,
			daemon_poll: true,
			send_email: false,
			use_secure_session_cookies: false,
			disable_registration: false,
			admin_contact: false,
			retention: false,
			disable_update_check: false,
			disable_download_gateway: false,
			external_database: false,
			public_url: '',
			database_host: '',
			database_port: '',
			database_name: 'scanopy',
			database_username: 'scanopy',
			database_password: '',
			smtp_relay: '',
			smtp_port: '',
			smtp_username: '',
			smtp_email: '',
			smtp_password: '',
			server_admin_contact_email: '',
			snapshot_retention_days_override: ''
		},
		// Which fields kept the user on the configure step. Names only, never values.
		onSubmitInvalid: ({ formApi }) => {
			const invalidFields = Object.entries(formApi.state.fieldMeta)
				.filter(([, meta]) => (meta?.errors?.length ?? 0) > 0)
				.map(([name]) => name);
			trackEvent('server_setup_step_blocked', { step: 'configure', invalid_fields: invalidFields });
		},
		onSubmit: ({ value }) => {
			const text = (v: string) => v.trim() || null;
			// Number inputs hand back a number once typed in, and '' while empty.
			const number = (v: string | number) => (String(v).trim() ? Number(v) : null);
			const email = value.send_email;
			// Kept in the browser: it goes into the copied command, never into `settings`.
			smtpPassword = email ? value.smtp_password : '';
			const database = value.external_database;
			databasePassword = database ? value.database_password : '';
			settings = {
				external_database: database
					? {
							host: value.database_host.trim(),
							port: number(value.database_port),
							name: value.database_name.trim(),
							username: value.database_username.trim()
						}
					: null,
				public_url: needsPublicUrl ? text(value.public_url) : null,
				use_secure_session_cookies: value.use_secure_session_cookies,
				smtp_relay: email ? text(value.smtp_relay) : null,
				smtp_port: email ? number(value.smtp_port) : null,
				smtp_username: email ? text(value.smtp_username) : null,
				smtp_email: email ? text(value.smtp_email) : null,
				disable_registration:
					value.disable_registration && !hiddenFeatures.has('disable_registration'),
				server_admin_contact_email:
					value.admin_contact && !hiddenFeatures.has('admin_contact')
						? text(value.server_admin_contact_email)
						: null,
				snapshot_retention_days_override: value.retention
					? number(value.snapshot_retention_days_override)
					: null,
				disable_update_check: value.disable_update_check,
				disable_download_gateway:
					value.disable_download_gateway && !hiddenFeatures.has('disable_download_gateway'),
				air_gapped: airGapped,
				integrated_daemon: value.integrated_daemon
			};
			resetCopied();
			advancing = true;
			// Features with nothing to fill in submit straight from Features, which has its own event.
			if (activeTab === 'configure') {
				trackEvent('server_setup_step_completed', {
					step: 'configure',
					smtp_password_filled: email && smtpPassword !== '',
					database_password_filled: database && databasePassword !== ''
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

	// How many organizations the plan lets the server hold: null is no cap. The server caps
	// sign-up by the same field.
	let includedOrgs = $derived(organizationQuery.data?.plan?.included_orgs ?? null);
	// Invite-only matters only when sign-up could start another organization. The contact address
	// matters whenever a cap can turn someone away, so the full-server screen has a next step.
	let hiddenFeatures = $derived(
		new Set<FeatureField>([
			...(includedOrgs != null && includedOrgs <= 1 ? (['disable_registration'] as const) : []),
			...(includedOrgs == null ? (['admin_contact'] as const) : []),
			// Daemon hosts with no internet download from the server's daemon bundle, so the choice
			// of internet host doesn't apply to them.
			...(airGapped ? (['disable_download_gateway'] as const) : [])
		])
	);

	let needsPublicUrl = $derived(values.invites || values.daemon_poll || values.send_email);
	// The address field is shared, so its help names the chosen features that need it.
	let publicUrlUses = $derived(
		joinList(
			[
				...(values.invites ? [settings_serverSetup_publicUrlUseInvites()] : []),
				...(values.daemon_poll ? [settings_serverSetup_publicUrlUseDaemonPoll()] : []),
				...(values.send_email ? [settings_serverSetup_publicUrlUseEmail()] : [])
			],
			'conjunction'
		)
	);
	// Features that need nothing typed in skip the Configure step.
	let needsSettings = $derived(
		needsPublicUrl ||
			(values.admin_contact && !hiddenFeatures.has('admin_contact')) ||
			values.retention ||
			values.external_database
	);

	type FeatureField =
		| 'integrated_daemon'
		| 'invites'
		| 'daemon_poll'
		| 'send_email'
		| 'use_secure_session_cookies'
		| 'external_database'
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
		},
		{
			field: 'external_database',
			Icon: Database as IconComponent,
			title: () => settings_serverSetup_featureExternalDatabaseTitle(),
			description: () => settings_serverSetup_featureExternalDatabaseDescription(),
			without: () => settings_serverSetup_featureExternalDatabaseWithout()
		},
		{
			field: 'integrated_daemon',
			Icon: Server as IconComponent,
			title: () => settings_serverSetup_featureIntegratedDaemonTitle(),
			description: () => settings_serverSetup_featureIntegratedDaemonDescription(),
			without: () => settings_serverSetup_featureIntegratedDaemonWithout(),
			docs: {
				path: '/docs/self-hosted-server/installation/?edition=commercial#integrated-daemon',
				linkText: () => settings_serverSetup_featureIntegratedDaemonLinkText()
			}
		},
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

	// What a feature's card or row shows.
	function featureProps(feature: Feature) {
		return {
			id: `server-setup-${feature.field}`,
			Icon: feature.Icon,
			title: feature.title(),
			description: feature.description(),
			without: feature.without(),
			docs: feature.docs
				? { href: docsUrl(feature.docs.path), linkText: feature.docs.linkText() }
				: undefined,
			lockedReason:
				airGapped && ON_FOR_AIR_GAPPED.has(feature.field)
					? settings_serverSetup_lockedAirGapped()
					: undefined
		};
	}

	// The order features show in, within either section.
	const FEATURE_ORDER: FeatureField[] = [
		'integrated_daemon',
		'invites',
		'daemon_poll',
		'disable_registration',
		'admin_contact',
		'send_email',
		'use_secure_session_cookies',
		'external_database',
		'retention',
		'disable_update_check',
		'disable_download_gateway'
	];
	// Features that start on show as compact rows, so the choices still to make stand out. A feature
	// stays in its section when toggled, so nothing moves under the pointer. On an air-gapped server
	// the release check off joins them, locked on.
	const DEFAULT_ON = new Set<FeatureField>([
		'integrated_daemon',
		'invites',
		'daemon_poll',
		'disable_registration',
		'admin_contact'
	]);
	const featureByField = new Map(FEATURES.map((feature) => [feature.field, feature]));
	let visibleFields = $derived(FEATURE_ORDER.filter((field) => !hiddenFeatures.has(field)));
	let startsOn = (field: FeatureField) =>
		DEFAULT_ON.has(field) || (airGapped && ON_FOR_AIR_GAPPED.has(field));
	let onFeatures = $derived(
		visibleFields.filter(startsOn).flatMap((field) => featureByField.get(field) ?? [])
	);
	let choiceFeatures = $derived(
		visibleFields
			.filter((field) => !startsOn(field))
			.flatMap((field) => featureByField.get(field) ?? [])
	);

	// Invite-only and the contact address start on wherever the plan shows them, with the contact
	// address filled in with the user's own email. Applied once per open, once the org and user load.
	const currentUserQuery = useCurrentUserQuery();
	let planDefaultsApplied = $state(false);
	$effect(() => {
		if (!isOpen) {
			planDefaultsApplied = false;
			return;
		}
		if (planDefaultsApplied || organizationQuery.data == null || currentUserQuery.data == null)
			return;
		planDefaultsApplied = true;
		form.setFieldValue('disable_registration', !hiddenFeatures.has('disable_registration'));
		form.setFieldValue('admin_contact', !hiddenFeatures.has('admin_contact'));
		if (!form.state.values.server_admin_contact_email) {
			form.setFieldValue('server_admin_contact_email', currentUserQuery.data.email ?? '');
		}
	});

	// The deployment starts at the org's key type.
	let deploymentApplied = $state(false);
	$effect(() => {
		if (!isOpen) {
			deploymentApplied = false;
			airGappedRequested = false;
			return;
		}
		if (deploymentApplied) return;
		// No key until the trial starts: the choice stays at its default, and the key the install
		// step issues is the one the user picks.
		if (trialPending) {
			deploymentApplied = true;
			return;
		}
		if (heldKey == null) return;
		deploymentApplied = true;
		deployment = heldKey.key_type;
	});

	function chooseDeployment(type: LicenseKeyType) {
		deployment = type;
	}

	// Both keep the setup open beneath: the plan picker and the payment dialog stack on it, and
	// the air-gapped card unlocks once the org has the plan and a way to pay.
	// The user asked for an air-gapped server through the plan picker or the payment dialog. The
	// card is selected once the org can have the key, not before: an upgrade with no card on file
	// leaves it blocked on the payment method.
	let airGappedRequested = $state(false);
	$effect(() => {
		if (airGappedRequested && access.available) {
			airGappedRequested = false;
			chooseDeployment('Offline');
		}
	});

	function upgradeForAirGapped() {
		airGappedRequested = true;
		triggerUpgrade({
			source: 'server_setup',
			surface: 'server_setup',
			feature: 'air_gapped_deployment',
			hosting: 'self_hosted'
		});
	}

	// Opens the plan picker on the Self-Hosted tab, over the setup.
	function changePlan() {
		triggerUpgrade({ source: 'server_setup', surface: 'server_setup', hosting: 'self_hosted' });
	}

	function addCardForAirGapped() {
		airGappedRequested = true;
		const org = organizationQuery.data;
		startSetupPayment({
			org,
			source: 'server_setup',
			trialDaysLeft: getTrialDaysLeft(org),
			forAirGapped: true
		});
	}

	let tabs = $derived<ModalTab[]>([
		{ id: 'deployment', label: settings_serverSetup_serverTypeStep() },
		{ id: 'features', label: common_features(), disabled: deploymentBlocked },
		// Shown only when a chosen feature needs details; otherwise Features leads to Install.
		...(needsSettings ? [{ id: 'configure', label: common_configure() }] : []),
		{ id: 'install', label: common_install(), disabled: settings == null }
	]);

	function resetProgress() {
		status = 'idle';
		verifyResult = null;
	}

	function handleTabChange(id: string) {
		if (
			id === 'deployment' ||
			(id === 'features' && !deploymentBlocked) ||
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

	// Issues a key of the chosen type, which starts the trial when it hasn't started. An air-gapped
	// key on a plan without it first moves the org to the plan with it, as the card said. A failure
	// stays on the install step, where the error shows and the button retries.
	async function generateKey() {
		if (generating || !choicesComplete || trialUsed) return;
		const startsTrial = trialPending;
		const switchesPlan = airGapped && access.switchesPlan ? access.airGappedPlan : null;
		generating = true;
		generateError = null;
		try {
			if (switchesPlan && !(await planSwitch.switchPlan(switchesPlan))) {
				generateError = settings_serverSetup_planSwitchPending();
				return;
			}
			try {
				await createKeyMutation.mutateAsync(deployment);
			} catch (error) {
				// The API client toasts every other failure.
				if (error instanceof ApiError && error.code === 'billing_subscription_required')
					trialUsedOnRequest = true;
				else if (error instanceof ApiError && error.code === 'billing_trial_start_failed')
					generateError = error.message;
				return;
			}
			trackEvent('server_setup_key_generated', {
				key_type: deployment,
				started_trial: startsTrial,
				switched_plan: switchesPlan?.type ?? null
			});
			const org = (await organizationQuery.refetch()).data;
			if (startsTrial && org?.trial_end_date) {
				pushSuccess(
					settings_serverSetup_trialStarted({
						days: trialDays,
						date: formatLongDate(org.trial_end_date)
					})
				);
			}
		} finally {
			generating = false;
		}
	}

	// The server type only picks the key the install step issues, so nothing is sent here.
	function handleDeploymentNext() {
		if (deploymentBlocked) return;
		trackEvent('server_setup_step_completed', {
			step: 'deployment',
			deployment: airGapped ? 'air_gapped' : 'online'
		});
		activeTab = 'features';
	}

	// The features chosen, sent when the user leaves Features, so the choice is recorded even
	// when they stop on the next step.
	function handleFeaturesNext() {
		const chosen = {
			integrated_daemon: values.integrated_daemon,
			invites: values.invites,
			daemon_poll: values.daemon_poll,
			send_email: values.send_email,
			https: values.use_secure_session_cookies,
			invite_only: values.disable_registration,
			admin_contact: values.admin_contact,
			retention: values.retention,
			skip_update_check: values.disable_update_check || airGapped,
			github_downloads:
				values.disable_download_gateway && !hiddenFeatures.has('disable_download_gateway')
		};
		trackEvent('server_setup_step_completed', {
			step: 'features',
			...chosen,
			feature_count: Object.values(chosen).filter(Boolean).length,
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

	async function handleCopyPrepare() {
		if (!command?.prepare) return;
		try {
			await copyText(command.prepare);
			onPrepareCopied();
		} catch (error) {
			pushWarning(common_failedToCopy({ error: String(error) }));
		}
	}

	function onPrepareCopied() {
		copiedPrepare = true;
		pushSuccess(common_copied());
		trackEvent('server_setup_download_copied', { method, ...platform });
	}

	// The install command carries the key, so a copy of it is a copy of the key.
	function onCopied() {
		hasCopied = true;
		pushSuccess(common_copied());
		trackEvent('license_key_copied', {
			key_type: heldKey?.key_type ?? null,
			license_paid_through: organizationQuery.data?.license_paid_through ?? null,
			source: 'server_setup',
			method,
			...platform
		});
	}

	function handleEmail() {
		if (!requestSettings || !choicesComplete || method == null) return;
		emailMutation.mutate(
			{ settings: requestSettings, method },
			{
				onSuccess: () => {
					// The commands are in their inbox, so the footer moves on as it does after a copy.
					hasCopied = true;
					pushSuccess(daemons_installCommandEmailed());
					trackEvent('server_setup_command_emailed', {
						method,
						air_gapped: airGapped,
						...platform
					});
				}
			}
		);
	}

	function handleInstalled() {
		if (airGapped) verifyResult = 'asking';
		else status = 'waiting';
		trackEvent('server_setup_command_run', { method, air_gapped: airGapped, ...platform });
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
		trialUsedOnRequest = false;
		generateError = null;
		method = null;
		arch = null;
		distro = null;
		advancing = false;
		resetProgress();
		resetCopied();
		// Opened from a link carries no source.
		trackEvent('server_setup_opened', { source: $modalState.source ?? 'link' });
	}

	function handleClose() {
		trackEvent('server_setup_closed', {
			step: activeTab,
			status: verifyResult ? `verify_${verifyResult}` : status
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
					disabled: deploymentBlocked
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
		if (status === 'connected' || verifyResult === 'running') {
			return [{ role: 'primary', label: common_close(), onClick: handleClose }];
		}
		if (verifyResult === 'asking') {
			return [
				{
					role: 'secondary',
					label: daemons_installReturnToCommands(),
					onClick: resetProgress
				},
				{
					role: 'secondary',
					label: settings_serverSetup_verifyNo(),
					onClick: () => answerVerify(false)
				},
				{
					role: 'primary',
					label: settings_serverSetup_verifyYes(),
					onClick: () => answerVerify(true),
					icon: Check
				}
			];
		}
		if (verifyResult === 'trouble') {
			return [
				{ role: 'secondary', label: common_back(), onClick: () => (verifyResult = 'asking') },
				{ role: 'cancel', label: common_close(), onClick: handleClose }
			];
		}
		if (status === 'waiting' || status === 'trouble') {
			return [
				{
					role: 'secondary',
					label: daemons_installReturnToCommands(),
					onClick: resetProgress
				},
				{ role: 'cancel', label: common_close(), onClick: handleClose }
			];
		}
		// No key of the chosen type yet: issuing it is the step's one action, once every choice is
		// made. While the trial is pending, the button says it starts the trial.
		if (!keyMatches) {
			return [
				{
					role: 'primary',
					label: trialPending
						? settings_serverSetup_generateKeyStartTrial()
						: settings_serverSetup_generateKey(),
					onClick: generateKey,
					busy: generating,
					disabled: generating || !choicesComplete || trialUsed
				}
			];
		}
		return [
			...(hasEmail
				? [
						{
							role: 'secondary' as const,
							label: daemons_emailInstallCommand(),
							onClick: handleEmail,
							disabled: emailMutation.isPending || settings == null || !choicesComplete,
							icon: Mail
						}
					]
				: []),
			// An air-gapped install copies the download command, then the server command, in the
			// order they run.
			hasCopied
				? {
						role: 'primary' as const,
						label: daemons_installIveRunCommand(),
						onClick: handleInstalled,
						icon: Check
					}
				: command?.prepare && !copiedPrepare
					? {
							role: 'primary' as const,
							label: settings_serverSetup_copyDownloadCommand(),
							onClick: handleCopyPrepare,
							icon: Copy
						}
					: {
							role: 'primary' as const,
							label: command?.prepare
								? settings_serverSetup_copyServerCommand()
								: daemons_installCopyCommand(),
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

	const archOptions: { value: ServerArch; label: string }[] = [
		{ value: 'amd64', label: common_x86() },
		{ value: 'arm64', label: common_arm64() }
	];
	const distroOptions: { value: ServerDistro; label: string }[] = [
		{ value: 'debian12', label: settings_serverSetup_osDebian12() },
		{ value: 'debian13', label: settings_serverSetup_osDebian13() },
		{ value: 'ubuntu2204', label: settings_serverSetup_osUbuntu2204() },
		{ value: 'ubuntu2404', label: settings_serverSetup_osUbuntu2404() },
		{ value: 'other', label: common_other() }
	];
	// Run on the server to see which architecture and OS to pick.
	// The install docs sentence, split where the link goes.
	const installDocsParts = settings_serverSetup_installDocsHint().split('%link%');
	let detectCommand = $derived(asksOs ? 'uname -m; grep PRETTY_NAME /etc/os-release' : 'uname -m');

	let methodDescription = $derived(
		method === 'compose'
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

{#snippet deploymentCard(
	type: LicenseKeyType,
	Icon: IconComponent,
	title: string,
	description: string,
	disabled: boolean,
	why: { tooltip?: string; popover?: Snippet },
	details: Snippet | null
)}
	{@const selected = deployment === type}
	<!-- Why a card can't be picked sits on a wrapper: a disabled input fires no pointer events. -->
	<HoverPopover content={why.popover ?? null} class="flex">
		<div
			class="card-static card flex-1 p-0 {selected ? 'card-selected' : ''} {disabled
				? 'opacity-60'
				: ''}"
			use:tooltip
			data-tooltip={why.tooltip ?? null}
		>
			<label
				class="flex h-full items-start gap-3 p-4 {disabled
					? 'cursor-not-allowed'
					: 'cursor-pointer'}"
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
	</HoverPopover>
{/snippet}

<!-- The License tab's popover on its Air-gapped option, with the action that unlocks the key. -->
<!-- Where the server is: the address the user set, or how to find it. -->
{#snippet serverAddress()}
	{#if settings?.public_url}
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		<a
			href={settings.public_url}
			target="_blank"
			rel="external noopener noreferrer"
			class="mt-2 inline-flex items-center gap-1 text-sm text-link font-medium hover:underline"
			>{settings_serverSetup_openServer({ url: settings.public_url })}<ExternalLink
				class="h-3 w-3"
			/></a
		>
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	{:else}
		<p class="mt-2 text-sm text-secondary">{settings_serverSetup_serverAddressUnknown()}</p>
	{/if}
{/snippet}

<!-- Where to go once the server runs: first use, then keeping it running. -->
{#snippet nextSteps()}
	<div class="flex flex-col items-center gap-1 text-sm">
		<!-- eslint-disable svelte/no-navigation-without-resolve -->
		{#each [{ href: QUICK_START, label: settings_serverSetup_nextStepsQuickStart() }, { href: MAINTENANCE_GUIDE, label: settings_serverSetup_nextStepsMaintenance() }] as link (link.href)}
			<a
				href={docsUrl(link.href)}
				target="_blank"
				rel="external noopener noreferrer"
				class="inline-flex items-center gap-1 text-link hover:underline"
				>{link.label}<ExternalLink class="h-3 w-3" /></a
			>
		{/each}
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
	</div>
{/snippet}

{#snippet airGappedPopover()}
	{#if access.blocker}
		<AirGappedBlockerNotice
			blocker={access.blocker}
			openInvoiceUrl={access.openInvoiceUrl}
			onChangePlan={upgradeForAirGapped}
			onAddPaymentMethod={addCardForAirGapped}
		/>
	{/if}
{/snippet}

<!-- What an air-gapped key commits the org to. On a trial, the key runs until the trial ends. -->
{#snippet airGappedDetails()}
	{#if access.switchesPlan && access.airGappedPlan}
		<InlineInfo
			title={settings_serverSetup_airGappedSwitchesPlan({
				plan: billingPlans.getName(access.airGappedPlan.type)
			})}
		/>
	{/if}
	<p class="text-sm text-tertiary">
		{access.isTrialing || trialPending
			? settings_serverSetup_airGappedTrialCommitment()
			: settings_serverSetup_airGappedCommitment()}
	</p>
	<!-- Before committing, the user can still pick another plan, such as back to Standard. -->
	{#if !access.switchesPlan}
		<button type="button" class="text-sm text-link hover:underline" onclick={changePlan}>
			{settings_billing_changePlan()}
		</button>
	{/if}
{/snippet}

<!-- Which key the server runs on. Air-gapped shows on every plan, disabled with what unlocks it. -->
{#snippet deploymentCards()}
	<div class="grid gap-3 sm:grid-cols-2">
		{@render deploymentCard(
			'Online',
			Cloud as IconComponent,
			common_online(),
			settings_serverSetup_deploymentOnlineDescription(),
			access.switchBackDate != null,
			{
				tooltip: access.switchBackDate
					? settings_billing_license_onlineLockedUntil({ date: access.switchBackDate })
					: undefined
			},
			null
		)}
		{@render deploymentCard(
			'Offline',
			CloudOff as IconComponent,
			common_airGapped(),
			settings_serverSetup_deploymentAirGappedDescription(),
			heldKeyType !== 'Offline' && access.blocker != null,
			{ popover: heldKeyType !== 'Offline' && access.blocker ? airGappedPopover : undefined },
			airGapped && heldKeyType !== 'Offline' && access.available ? airGappedDetails : null
		)}
	</div>
{/snippet}

{#snippet featureCards(features: Feature[])}
	<div class="grid gap-3">
		{#each features as feature (feature.field)}
			<form.Field name={feature.field}>
				{#snippet children(field)}
					<FeatureCard {field} {...featureProps(feature)} />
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
				<section class="space-y-2">
					<h3 class="text-sm font-semibold text-primary">
						{settings_serverSetup_alreadyOnTitle()}
					</h3>
					<div class="card-static card divide-y divide-gray-200 p-0 dark:divide-gray-700">
						{#each onFeatures as feature (feature.field)}
							<form.Field name={feature.field}>
								{#snippet children(field)}
									<FeatureRow {field} {...featureProps(feature)} />
								{/snippet}
							</form.Field>
						{/each}
					</div>
				</section>
				<section class="space-y-2">
					<h3 class="text-sm font-semibold text-primary">{settings_serverSetup_choicesTitle()}</h3>
					{@render featureCards(choiceFeatures)}
				</section>
			{:else if activeTab === 'configure'}
				<!-- Passwords are filled in here, so where one can be typed, say it never leaves the browser. -->
				<InlineInfo
					title={values.send_email || values.external_database
						? settings_serverSetup_notSavedPasswords()
						: settings_serverSetup_notSaved()}
				/>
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
									helpText={settings_serverSetup_publicUrlHelp({ features: publicUrlUses })}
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
										helpText={settings_serverSetup_passwordHelp()}
										{field}
									/>
								{/snippet}
							</form.Field>
						</div>
					</section>
				{/if}

				{#if values.external_database}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(
							Database as IconComponent,
							settings_serverSetup_featureExternalDatabaseTitle()
						)}
						<div class="grid gap-4 sm:grid-cols-2">
							<form.Field
								name="database_host"
								validators={rules(() => values.external_database, required, hostnameFormat)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_databaseHostLabel()}
										id="server-setup-database-host"
										placeholder="db.example.com"
										required
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field
								name="database_port"
								validators={rules(() => values.external_database, port)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_databasePortLabel()}
										id="server-setup-database-port"
										type="number"
										placeholder="5432"
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field
								name="database_name"
								validators={rules(() => values.external_database, required, databasePart)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_databaseNameLabel()}
										id="server-setup-database-name"
										helpText={settings_serverSetup_databaseNameHelp()}
										required
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field
								name="database_username"
								validators={rules(() => values.external_database, required, databasePart)}
							>
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_databaseUsernameLabel()}
										id="server-setup-database-username"
										required
										{field}
									/>
								{/snippet}
							</form.Field>
							<form.Field name="database_password">
								{#snippet children(field)}
									<TextInput
										label={settings_serverSetup_databasePasswordLabel()}
										id="server-setup-database-password"
										type="password"
										autocomplete="new-password"
										helpText={settings_serverSetup_passwordHelp()}
										{field}
									/>
								{/snippet}
							</form.Field>
						</div>
					</section>
				{/if}

				{#if values.admin_contact && !hiddenFeatures.has('admin_contact')}
					<section class="card-static card space-y-3 p-4">
						{@render sectionHeading(
							Contact as IconComponent,
							settings_serverSetup_featureAdminContactTitle()
						)}
						<form.Field
							name="server_admin_contact_email"
							validators={rules(
								() => values.admin_contact && !hiddenFeatures.has('admin_contact'),
								required,
								emailFormat
							)}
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
			{:else if verifyResult === 'running'}
				<div class="flex flex-col items-center gap-4 py-8 text-center">
					<CheckCircle2 class="h-10 w-10 text-green-400" />
					<div>
						<h3 class="text-base font-semibold text-primary">
							{settings_serverSetup_runningTitle()}
						</h3>
						{@render serverAddress()}
						<p class="mt-1 text-sm text-secondary">{settings_serverSetup_connectedDesc()}</p>
					</div>
					{@render nextSteps()}
				</div>
			{:else if verifyResult === 'trouble'}
				<div class="flex items-center gap-3">
					<AlertTriangle class="h-8 w-8 shrink-0 text-yellow-400" />
					<h3 class="text-base font-semibold text-primary">
						{settings_serverSetup_verifyTroubleTitle()}
					</h3>
				</div>
				{#if method}<ServerTroubleshootingChecklist {method} airGapped={true} />{/if}
			{:else if verifyResult === 'asking'}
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
			{:else if status !== 'idle'}
				<ConnectionWait {status} durationMs={SERVER_CONNECTION_WAIT_MS} onTimeout={handleTimeout}>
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
							{@render serverAddress()}
							<p class="mt-1 text-sm text-secondary">{settings_serverSetup_connectedDesc()}</p>
						</div>
						{@render nextSteps()}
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
						{#if method}<ServerTroubleshootingChecklist {method} airGapped={false} />{/if}
					{/snippet}
				</ConnectionWait>
			{:else}
				<div class="flex gap-6">
					<div class="space-y-2">
						<p class="text-sm font-medium text-primary">{settings_serverSetup_methodLabel()}</p>
						<SegmentedControl
							options={methodOptions}
							selected={method ?? ''}
							onchange={(value) => {
								method = value as ServerInstallMethod;
								resetCopied();
								trackEvent('server_setup_method_selected', { method });
							}}
							size="md"
						/>
					</div>
					{#if airGapped}
						<div class="space-y-2">
							<p class="text-sm font-medium text-primary">{settings_serverSetup_archLabel()}</p>
							<SegmentedControl
								options={archOptions}
								selected={arch ?? ''}
								onchange={(value) => {
									arch = value as ServerArch;
									resetCopied();
								}}
								size="md"
							/>
						</div>
						{#if asksOs}
							<div class="space-y-2">
								<p class="text-sm font-medium text-primary">{settings_serverSetup_osLabel()}</p>
								<SegmentedControl
									options={distroOptions}
									selected={distro ?? ''}
									onchange={(value) => {
										distro = value as ServerDistro;
										resetCopied();
									}}
									size="md"
								/>
							</div>
						{/if}
					{/if}
				</div>
				{#if airGapped}
					<p class="text-sm text-secondary">
						{asksOs ? settings_serverSetup_detectHintWithOs() : settings_serverSetup_detectHint()}
						<CopyableValue variant="inline" value={detectCommand} />
					</p>
				{/if}
				{#if command}
					<!-- The docs link continues the description, so what the steps do and where they're explained read as one. -->
					{#if methodDescription}
						<p class="text-sm text-secondary">
							{methodDescription}
							{#if command.prepare}{settings_serverSetup_airGappedDaemonBundle()}{/if}
							{installDocsParts[0]}<a
								href={docsUrl(
									method === 'binary' ? `${INSTALL_GUIDE}&server-method=binary` : INSTALL_GUIDE
								)}
								target="_blank"
								rel="external noopener noreferrer"
								class="text-link hover:underline"
								>{settings_billing_license_installLinkText()}<ExternalLink
									class="ml-0.5 inline h-3 w-3"
								/></a
							>{installDocsParts[1] ?? ''}
						</p>
					{/if}
					{#if command.install.includes(SMTP_PASSWORD_PLACEHOLDER)}
						<InlineWarning title={settings_serverSetup_smtpPasswordNote()} />
					{/if}
					{#if command.install.includes(DATABASE_PASSWORD_PLACEHOLDER)}
						<InlineWarning title={settings_serverSetup_databasePasswordNote()} />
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
							onCopy={onPrepareCopied}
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
				{:else}
					{#if pickHint}
						<p class="text-sm text-secondary">{pickHint}</p>
					{/if}
					<!-- The key is issued here, by the footer's button, so what it starts and why it
					     failed show beside it. -->
					{#if !keyMatches}
						{#if trialUsed}
							<InlineDanger title={settings_serverSetup_trialUsed()} />
							<button type="button" class="btn-secondary" onclick={changePlan}>
								{billing_lapsedBannerCta()}
							</button>
						{:else if generateError}
							<InlineDanger title={generateError} />
						{/if}
						{#if trialPending && !trialUsed}
							<p class="text-sm text-secondary">
								{settings_serverSetup_trialEndsNote({ date: trialEndsIfStarted })}
							</p>
						{/if}
					{/if}
				{/if}
			{/if}
		</form>
	</div>
</GenericModal>

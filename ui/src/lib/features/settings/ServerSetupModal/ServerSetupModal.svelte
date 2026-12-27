<script lang="ts">
	import { createForm } from '@tanstack/svelte-form';
	import type { ComponentProps } from 'svelte';
	import { Copy, Check, Mail, Server } from '@lucide/svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import {
		useSaveServerSetupMutation,
		useServersQuery,
		useServerUsageQuery,
		useUpdateServerMutation
	} from '#lib/features/servers/queries.ts';
	import {
		connectedIds,
		newerReport,
		newlyConnected,
		type ConnectionStatus
	} from '#lib/shared/components/setup/connection-status.ts';
	import SetupWithAi from '#lib/shared/components/setup/SetupWithAi.svelte';
	import SetupMethodStep from '#lib/shared/components/setup/SetupMethodStep.svelte';
	import {
		agentActions,
		agentInstallActions,
		backToMethod,
		isAgentStep,
		type AgentStep,
		agentSetupStatus,
		newAgentSetup,
		offersAiSetup,
		setupTabs,
		type AgentSetup,
		DEFAULT_CLI,
		type CliSource,
		type SetupMethod
	} from '#lib/shared/components/setup/setup-method.ts';
	import ServerTypeStep from './ServerTypeStep.svelte';
	import FeaturesStep from './steps/FeaturesStep.svelte';
	import ConfigureStep from './steps/ConfigureStep.svelte';
	import InstallOutcome from './steps/InstallOutcome.svelte';
	import InstallCommand from './steps/InstallCommand.svelte';
	import {
		keyPlanType,
		nonProductionSlotTaken,
		planTrial,
		productionSlotTaken,
		selfHostedPlans,
		trialEndDate
	} from './server-setup-plans.ts';
	import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
	import { wholeDollarPrice } from '#lib/features/billing/renewal.ts';
	import {
		DATABASE_PASSWORD_PLACEHOLDER,
		DEFAULT_VALUES,
		awaitsInstall,
		defaultServerName,
		LICENSE_KEY_PLACEHOLDER,
		SMTP_PASSWORD_PLACEHOLDER,
		formValuesFrom,
		fitsPowerShell,
		singleQuoted,
		type SetupFormValues
	} from './server-setup-form.ts';
	import { featureSections, type FeatureField } from './server-setup-features.ts';
	import { joinList } from '#lib/i18n/list.ts';
	import {
		useKeyTypeAccess,
		usePlanSwitch,
		type LicenseKeyType
	} from '../license-key-type.svelte.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { startSetupPayment } from '#lib/shared/billing/setup-payment.ts';
	import { getTrialDaysLeft } from '#lib/shared/utils/trial.ts';
	import { closeModal, modalState } from '#lib/shared/stores/modal-registry.ts';
	import { pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { redacted, trackEvent } from '#lib/shared/utils/analytics.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { isLicenseTrialPending } from '#lib/features/organizations/types.ts';
	import { ApiError } from '#lib/api/client.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { useCurrentUserQuery, useEmailVerificationPending } from '#lib/features/auth/queries.ts';
	import {
		useCreateLicenseKeyMutation,
		useCurrentLicenseKeyQuery,
		useEmailServerInstallCommandMutation,
		useInvoiceBillingStatusQuery,
		useServerInstallCommandQuery,
		type InstallMethod,
		type ServerInstallSettings,
		type ServerOs
	} from '#lib/features/billing/queries.ts';
	import {
		common_back,
		common_close,
		common_configure,
		common_copied,
		common_failedToCopy,
		common_features,
		common_install,
		common_next,
		daemons_emailInstallCommand,
		daemons_installCommandEmailed,
		daemons_installCopyCommand,
		daemons_installIveRunCommand,
		daemons_installReturnToCommands,
		settings_serverSetup_serverTypeStep,
		settings_serverSetup_defaultServerName,
		settings_serverSetup_generateKeyStartTrial,
		settings_serverSetup_generateKey,
		settings_serverSetup_planSwitchPending,
		settings_serverSetup_trialStarted,
		settings_serverSetup_trialThenPrice,
		settings_serverSetup_planTrialUntil,
		settings_serverSetup_keyMovesPlanAndReplacesKey,
		settings_serverSetup_airGappedSwitchesPlan,
		settings_serverSetup_airGappedSwitchesPlanTerms,
		settings_serverSetup_switchesKeyForAll,
		settings_serverSetup_airGappedTrialLock,
		settings_serverSetup_quoteEndsTrial,
		settings_serverSetup_airGappedCommitment,
		billing_rateYearly,
		billing_rateMonthly,
		settings_serverSetup_copyDownloadCommand,
		settings_serverSetup_copyServerCommand,
		settings_serverSetup_titleAddServer,
		settings_serverSetup_pickMethod,
		settings_serverSetup_publicUrlUseDaemonPoll,
		settings_serverSetup_publicUrlUseEmail,
		settings_serverSetup_publicUrlUseInvites,
		settings_serverSetup_title,
		settings_serverSetup_verifyNo,
		settings_serverSetup_verifyYes
	} from '#lib/paraglide/messages.js';
	import type { IconComponent } from '#lib/shared/utils/types.ts';

	/**
	 * Installs an org's self-hosted server: the features it should have, then the settings those
	 * features need, then the command Cloud builds from them with the license key filled in, then
	 * a wait for the server's first check-in. Same flow as the daemon install wizard, and the same
	 * waiting and troubleshooting views. An air-gapped (offline-key) server never checks in, so it
	 * ends on a local check instead of the wait.
	 */

	let smtpPassword = $state('');
	let databasePassword = $state('');

	let isOpen = $derived($modalState.name === 'server-setup');

	const configQuery = useConfigQuery();
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const organizationQuery = useOrganizationQuery();
	let checkedIn = $derived(organizationQuery.data?.license_checkin_at != null);
	// A server had checked in when the setup opened, so this one is another server. Read once per
	// open, so the first server checking in doesn't turn the setup into this one partway through.
	let addingServer = $state<boolean | null>(null);
	$effect(() => {
		if (!isOpen) {
			addingServer = null;
			return;
		}
		if (addingServer == null && organizationQuery.data != null) addingServer = checkedIn;
	});
	const serversQuery = useServersQuery(() => isOpen);
	const updateServerMutation = useUpdateServerMutation();
	const usageQuery = useServerUsageQuery(() => isOpen);
	let servers = $derived(serversQuery.data ?? []);
	let instanceUsage = $derived(usageQuery.data ?? null);
	// The server this setup saved: the installing row an online install's first check-in lands on,
	// or the air-gapped row the user marks running. The live-update stream refreshes it as the
	// install reports each stage.
	const saveSetupMutation = useSaveServerSetupMutation();
	let setupServerId = $state<string | null>(null);
	let savedSettings = $state<string | null>(null);
	// The name submitted with the setup, saved on its server with the settings.
	let serverName = $state('');
	let setupServer = $derived(servers.find((s) => s.id === setupServerId) ?? null);
	// The first key an org is issued starts its trial. Reading the key issues nothing, so the
	// install step's button is what starts it, and the mint fills this query's cache.
	let isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	let trialPending = $derived(isLicenseTrialPending(organizationQuery.data, isCloudDeployment));
	// A quote out, which accepting later turns into a subscription that ends the trial this starts.
	const invoiceBillingQuery = useInvoiceBillingStatusQuery(() => isOpen && trialPending);
	let quotePending = $derived(trialPending && invoiceBillingQuery.data?.pending_quote != null);
	// Not while past due: the server refuses an air-gapped org's key until the overdue invoice is
	// paid, and the Billing modal covers every page then, so nothing here could use the key.
	const keyQuery = useCurrentLicenseKeyQuery(
		() =>
			isOpen &&
			configQuery.data != null &&
			organizationQuery.data != null &&
			organizationQuery.data.plan_status !== 'past_due'
	);
	// The trial's length, which the button that starts it names.
	let trialDays = $derived(
		billingPlans.getMetadata(organizationQuery.data?.plan?.type ?? null).trial_days ?? 0
	);
	// The type of the key the org holds, if any.
	let heldKeyType = $derived(keyQuery.data?.key_type ?? null);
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
	// Under the button that issues the key, what issuing it commits the org to: the trial's end
	// and the price after it, then what the key changes. Issuing the key is where these take
	// effect, so they are said there rather than on the cards.
	let trialNote = $derived.by(() => {
		const org = organizationQuery.data;
		const planType = keyPlanType(airGapped, access, org);
		const plan = selfHostedPlans(purchasablePlans, org?.plan?.rate ?? 'Year').find(
			(option) => option.type === planType
		);
		if (!plan) return null;
		const end = trialEndDate(planTrial(plan, org, trialPending));
		if (!end) return null;
		const rate = plan.rate === 'Year' ? billing_rateYearly() : billing_rateMonthly();
		return {
			until: settings_serverSetup_planTrialUntil({ date: formatLongDate(end) }),
			then: settings_serverSetup_trialThenPrice({
				price: `${wholeDollarPrice(plan.base_cents)}${rate}`
			})
		};
	});
	// What the key changes: the plan an air-gapped key moves the org to, the key every server
	// needs when the type changes, and how long an air-gapped key holds the plan and the type (the
	// trial's end, then each paid period's `license_paid_through`).
	let keyNotes = $derived.by<string[]>(() => {
		const org = organizationQuery.data;
		const orgPlanType = org?.plan?.type ?? null;
		const replacesKey = heldKeyType != null && heldKeyType !== deployment;
		const movesTo =
			airGapped && access.available && access.switchesPlan && access.airGappedPlan
				? access.airGappedPlan
				: null;
		const notes: string[] = [];
		if (quotePending) notes.push(settings_serverSetup_quoteEndsTrial());
		if (movesTo) {
			const plan = billingPlans.getName(movesTo.type);
			notes.push(
				replacesKey
					? settings_serverSetup_keyMovesPlanAndReplacesKey({ plan })
					: settings_serverSetup_airGappedSwitchesPlan({ plan })
			);
			const end = trialEndDate(planTrial(movesTo, org, trialPending));
			if (orgPlanType && end) {
				notes.push(
					settings_serverSetup_airGappedSwitchesPlanTerms({
						current: billingPlans.getName(orgPlanType),
						date: formatLongDate(end)
					})
				);
			}
			return notes;
		}
		if (replacesKey) notes.push(settings_serverSetup_switchesKeyForAll());
		if (airGapped && access.available) {
			notes.push(
				access.isTrialing || trialPending
					? settings_serverSetup_airGappedTrialLock()
					: settings_serverSetup_airGappedCommitment()
			);
		}
		return notes;
	});
	// The key type chosen for this server. The install step issues a key of this type.
	let deployment = $state<LicenseKeyType>('Online');
	let airGapped = $derived(deployment === 'Offline');
	// The org holds a key of the chosen type, so the install step shows its command.
	let keyMatches = $derived(heldKeyType === deployment);
	// Air-gapped is chosen but the org can't have the key yet: the card says what unlocks it.
	let deploymentBlocked = $derived(airGapped && heldKeyType !== 'Offline' && !access.available);
	// The key's production servers are all running, so an online server set up here can only be
	// non-production: the check-in would refuse another production one, by the same rule. An
	// air-gapped server never checks in, so it isn't counted.
	let productionLocked = $derived(
		deployment === 'Online' && addingServer === true && productionSlotTaken(instanceUsage)
	);
	let allServersTaken = $derived(productionLocked && nonProductionSlotTaken(instanceUsage));
	const emailMutation = useEmailServerInstallCommandMutation();
	const verification = useEmailVerificationPending();
	// Set when an unverified user asks for the email. The server would refuse it, so the click
	// shows how to verify instead; the notice clears itself once the address is verified.
	let emailAskedUnverified = $state(false);
	// The agent's steps follow an AI setup method, and the rest a manual one.
	type Step = 'method' | AgentStep | 'deployment' | 'features' | 'configure' | 'install';
	// Until AI setup ships there is one method, so the steps start at the server type.
	let setupMethod = $state<SetupMethod | null>(null);
	let agentSetup = $state<AgentSetup>(newAgentSetup());
	let activeTab = $state<Step>('deployment');
	// How the server is installed, and for air-gapped its architecture and OS: each starts unset, so
	// the user picks every one before the command shows.
	let method = $state<InstallMethod | null>(null);
	// The settings the install step builds from, set when the form is submitted.
	let settings = $state<ServerInstallSettings | null>(null);
	let hasCopied = $state(false);
	let pickedCli = $state<CliSource>(DEFAULT_CLI);
	// The OS the server runs on, picked on the install step: it picks the commands' shell and
	// service manager.
	let os = $state<ServerOs>('linux');
	// The command is fetched as soon as the settings are, so the step opens without waiting.
	let requestSettings = $derived(settings && { ...settings, os, method });
	let existingDatabase = $derived(settings?.external_database != null);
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
		trackEvent('server_setup_verified', {
			running,
			method,
			os,
			plan: organizationQuery.data?.plan?.type ?? null
		});
		// An air-gapped server never checks in, so the user's yes is what marks it running.
		if (running && setupServer != null && !setupServer.confirmed_running)
			updateServerMutation.mutate({ ...setupServer, confirmed_running: true });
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

	// The settings behind the command shown are saved on the server the install creates, once per
	// change, so its install reports and first check-in land on that row.
	$effect(() => {
		if (activeTab !== 'install' || !requestSettings || !commandQuery.isSuccess) return;
		const request = { ...requestSettings, name: serverName || null };
		const saving = JSON.stringify(request);
		if (saving === savedSettings) return;
		savedSettings = saving;
		saveSetupMutation.mutate(request, {
			onSuccess: (server) => (setupServerId = server.id)
		});
	});

	// Otherwise the command keeps its placeholder, and the install step says why.
	let databasePasswordFits = $derived(os !== 'windows' || fitsPowerShell(databasePassword));

	// The key and the passwords are filled in here, so Cloud builds the command without them.
	function withSecrets(text: string): string {
		const key = keyQuery.data?.key;
		let filled = key ? text.replaceAll(LICENSE_KEY_PLACEHOLDER, key) : text;
		if (smtpPassword) filled = filled.replaceAll(SMTP_PASSWORD_PLACEHOLDER, smtpPassword);
		if (databasePassword && databasePasswordFits)
			// Both commands pass it to `scanopy server install` in single quotes, and the CLI encodes it
			// for the database URL.
			filled = filled.replaceAll(
				DATABASE_PASSWORD_PLACEHOLDER,
				singleQuoted(databasePassword, os === 'windows')
			);
		return filled;
	}

	let command = $derived.by(() => {
		const artifacts = commandQuery.data;
		if (!artifacts || !keyMatches || !keyQuery.data?.key || method == null) return null;
		const chosen = artifacts[method];
		if (!chosen) return null;
		// An air-gapped server has no npm command, so nothing to pick.
		const cli: CliSource = chosen.npm ? pickedCli : 'script';
		return {
			prepare: chosen.prepare ? withSecrets(chosen.prepare) : null,
			install: withSecrets((cli === 'npm' && chosen.npm) || chosen.install),
			cli,
			canSwitch: chosen.npm != null,
			installRequires: chosen.install_requires,
			removeDownload: chosen.remove_download ?? null
		};
	});

	const form = createForm(() => ({
		defaultValues: { ...DEFAULT_VALUES },
		// Which fields kept the user on the configure step. Names only, never values.
		onSubmitInvalid: ({ formApi }) => {
			const invalidFields = Object.entries(formApi.state.fieldMeta)
				.filter(([, meta]) => (meta?.errors?.length ?? 0) > 0)
				.map(([name]) => redacted(name));
			trackEvent('server_setup_step_blocked', { step: 'configure', invalid_fields: invalidFields });
		},
		onSubmit: ({ value }) => {
			serverName = value.server_name.trim();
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
				integrated_daemon: value.integrated_daemon,
				invites: value.invites,
				daemon_poll: value.daemon_poll,
				// The lock decides it whatever the field holds, so the command can't ask for a production
				// server the key has no room for.
				non_production: value.non_production || productionLocked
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
	let publicUrlBlank = $derived(needsPublicUrl && !values.public_url.trim());
	// The address field is shared, so a blank address's warning names the chosen features that need it.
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

	let sections = $derived(featureSections(hiddenFeatures, airGapped));
	let onFeatures = $derived(sections.on);
	let choiceFeatures = $derived(sections.choices);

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

	// The name starts at the server's own when the setup opens from its row, and otherwise at the
	// organization's next free default. Applied once per open, once the org and its servers load.
	let nameApplied = $state(false);
	$effect(() => {
		if (!isOpen) {
			nameApplied = false;
			return;
		}
		if (nameApplied || organizationQuery.data == null || !serversQuery.isSuccess) return;
		nameApplied = true;
		const opened = servers.find((s) => s.id === $modalState.id)?.name;
		form.setFieldValue(
			'server_name',
			opened ??
				defaultServerName(
					settings_serverSetup_defaultServerName({ organization: organizationQuery.data.name }),
					servers.filter((s) => !awaitsInstall(s.health)).map((s) => s.name)
				)
		);
	});

	// The deployment starts at the org's key type. An org with no key keeps the default, and the
	// key the install step issues is the one the user picks.
	let deploymentApplied = $state(false);
	$effect(() => {
		if (!isOpen) {
			deploymentApplied = false;
			airGappedRequested = false;
			return;
		}
		if (deploymentApplied || !keyQuery.isSuccess) return;
		deploymentApplied = true;
		if (keyQuery.data) deployment = keyQuery.data.key_type;
	});

	function chooseDeployment(type: LicenseKeyType) {
		deployment = type;
	}

	// Opened from a server's row: the setup starts from the settings that server was installed
	// with, so its command can be shown again. Applied after the defaults above, which would
	// otherwise overwrite it.
	let prefillServerId = $state<string | null>(null);
	$effect(() => {
		if (!isOpen) {
			prefillServerId = null;
			return;
		}
		if (prefillServerId == null || !planDefaultsApplied || !deploymentApplied) return;
		const server = servers.find((s) => s.id === prefillServerId);
		const saved = server?.install_settings;
		if (!serversQuery.isSuccess) return;
		const serverId = prefillServerId;
		prefillServerId = null;
		if (!saved) return;
		loadSettings(saved);
		serverName = server?.name ?? '';
		// Straight to that server's command. The settings are already on its row, so the save that
		// entering the install step runs is skipped: it would otherwise create an installing row.
		settings = saved;
		setupServerId = serverId;
		savedSettings = JSON.stringify({
			...saved,
			os,
			method,
			name: serverName || null
		});
		advancing = true;
	});

	function loadSettings(saved: ServerInstallSettings) {
		deployment = saved.air_gapped ? 'Offline' : 'Online';
		os = saved.os ?? 'linux';
		method = saved.os === 'windows' ? 'binary' : (saved.method ?? null);
		for (const [name, value] of Object.entries(formValuesFrom(saved))) {
			// The name is on the server's row, not in its saved settings, and is already prefilled.
			if (name === 'server_name') continue;
			form.setFieldValue(name as keyof SetupFormValues, value as never);
		}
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

	let manualTabs = $derived<ModalTab[]>([
		{ id: 'deployment', label: settings_serverSetup_serverTypeStep() },
		{ id: 'features', label: common_features(), disabled: deploymentBlocked },
		{ id: 'configure', label: common_configure(), disabled: deploymentBlocked },
		{ id: 'install', label: common_install(), disabled: settings == null }
	]);

	let tabs = $derived(setupTabs(setupMethod, manualTabs, agentSetup, status));

	function handleMethodNext() {
		if (setupMethod == null) return;
		trackEvent('setup_method_chosen', { target: 'server', method: setupMethod });
		activeTab = setupMethod === 'ai' ? 'agent' : 'deployment';
	}

	function switchToManual() {
		trackEvent('setup_with_ai_switched_to_manual', {
			target: 'server',
			command: agentSetupStatus(agentSetup)
		});
		setupMethod = 'manual';
		handleTabChange('deployment');
	}

	// Who runs the install that the last step shows. The user has picked a method by then.
	let installer = $derived.by<ComponentProps<typeof InstallOutcome>['installer'] | null>(() => {
		if (activeTab === 'agent-install') return { type: 'agent', onManual: switchToManual };
		return method && { type: 'user', method };
	});

	function resetProgress() {
		status = 'idle';
		verifyResult = null;
	}

	// The report on screen when the user went back to the commands. It belongs to the run they are
	// replacing, so the modal ignores it until the new run sends its own.
	let staleReportAt = $state<string | null>(null);
	let installReport = $derived(newerReport(setupServer?.install_report, staleReportAt));

	function returnToCommands() {
		staleReportAt = setupServer?.install_report?.at ?? null;
		resetProgress();
	}

	function handleTabChange(id: string) {
		if (
			id === 'method' ||
			isAgentStep(id) ||
			id === 'deployment' ||
			(id === 'features' && !deploymentBlocked) ||
			(id === 'configure' && !deploymentBlocked) ||
			(id === 'install' && settings != null)
		) {
			// The wait for the agent's server starts with its step and ends when the user leaves the agent.
			if (id === 'agent-install' && status !== 'connected') {
				resetProgress();
				status = 'waiting';
			} else if (isAgentStep(activeTab) && !isAgentStep(id)) resetProgress();
			activeTab = id;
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
		if (generating || method == null) return;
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
				if (error instanceof ApiError && error.code === 'billing_trial_start_failed')
					generateError = error.message;
				return;
			}
			// The server publishes license_key_issued for this request.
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
				values.disable_download_gateway && !hiddenFeatures.has('disable_download_gateway'),
			non_production: values.non_production || productionLocked
		};
		trackEvent('server_setup_step_completed', {
			step: 'features',
			...chosen,
			feature_count: Object.values(chosen).filter(Boolean).length,
			air_gapped: airGapped,
			needs_configure: needsSettings
		});
		activeTab = 'configure';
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
		// The copied download starts a new run: an earlier run's report isn't this one's progress.
		staleReportAt = setupServer?.install_report?.at ?? null;
		pushSuccess(common_copied());
		trackCopy('download');
	}

	// The install command carries the key, so a copy of it is a copy of the key.
	function onCopied() {
		hasCopied = true;
		pushSuccess(common_copied());
		trackCopy('install');
	}

	function trackCopy(step: 'download' | 'install') {
		trackEvent('server_setup_command_copied', {
			step,
			method,
			air_gapped: airGapped,
			os,
			cli_source: command?.canSwitch ? command.cli : null,
			plan: organizationQuery.data?.plan?.type ?? null
		});
	}

	function handleEmail() {
		if (!requestSettings || method == null) return;
		if (verification.pending) {
			emailAskedUnverified = true;
			return;
		}
		emailMutation.mutate(
			{ settings: requestSettings, method, cli: command?.cli },
			{
				onSuccess: () => {
					// The commands are in their inbox, so the footer moves on as it does after a copy.
					hasCopied = true;
					pushSuccess(daemons_installCommandEmailed());
				}
			}
		);
	}

	function handleInstalled() {
		if (airGapped) verifyResult = 'asking';
		else startWaiting();
		trackEvent('server_setup_command_run', { method, air_gapped: airGapped, os });
	}

	function startWaiting() {
		knownInstances = connectedIds(servers);
		status = 'waiting';
	}

	// The agent's server is one that hadn't connected when its first step opened.
	$effect(() => {
		if (!isAgentStep(activeTab) || knownInstances != null) return;
		if (!serversQuery.isSuccess || serversQuery.isFetching) return;
		knownInstances = connectedIds(servers);
	});

	// The saved server checking in is the arrival. A server that reinstalls onto a database it already
	// ran on keeps that database's id, so a checked-in server the key didn't list when the command ran
	// counts too. The live-update stream refreshes the list, so nothing polls.
	let knownInstances = $state<Set<string> | null>(null);
	let newServer = $derived(newlyConnected(servers, knownInstances));
	let arrived = $derived(setupServer?.first_seen_at != null || newServer != null);

	// The server records the check-in as `license_activated`, so arrival needs no client event.
	$effect(() => {
		if (isAgentStep(activeTab)) {
			if (status === 'connected' || agentSetup.state.type !== 'ready' || newServer == null) return;
			// The agent saved this server and chose how it runs. This form's own settings and check
			// aren't its.
			settings = null;
			verifyResult = null;
			setupServerId = newServer.id;
			agentSetup.state.command = 'connected';
			activeTab = 'agent-install';
		} else if (!((status === 'waiting' || status === 'trouble') && arrived)) return;
		status = 'connected';
	});

	function handleTimeout(reason?: 'troubleshoot') {
		if (status !== 'waiting') return;
		status = 'trouble';
		trackEvent(
			reason === 'troubleshoot' ? 'server_setup_troubleshoot_opened' : 'server_setup_timeout',
			{ method: installer?.type === 'user' ? installer.method : null, setup_method: setupMethod }
		);
	}

	function handleOpen() {
		// A server's own setup and a link to the server type have settled how it is set up.
		const isManual = !offersAiSetup() || $modalState.id != null || $modalState.tab === 'deployment';
		setupMethod = isManual ? 'manual' : null;
		agentSetup = newAgentSetup();
		knownInstances = null;
		activeTab = isManual ? 'deployment' : 'method';
		generateError = null;
		os = 'linux';
		method = null;
		pickedCli = DEFAULT_CLI;
		advancing = false;
		staleReportAt = null;
		// The last setup's server may have connected, which would end this one's wait at once.
		setupServerId = null;
		// An air-gapped setup reopened with the same settings still needs its server saved.
		savedSettings = null;
		resetProgress();
		resetCopied();
		serverName = '';
		// Opened from a link carries no source.
		prefillServerId = $modalState.id ?? null;
		trackEvent('server_setup_opened', { source: redacted($modalState.source ?? 'link') });
	}

	function handleClose() {
		trackEvent('server_setup_closed', {
			step: activeTab,
			status: verifyResult ? `verify_${verifyResult}` : status
		});
		closeModal();
	}

	let actions = $derived.by<ModalAction[]>(() => {
		if (activeTab === 'method') {
			return [
				{
					role: 'primary',
					label: common_next(),
					onClick: handleMethodNext,
					disabled: setupMethod == null
				}
			];
		}
		if (activeTab === 'agent') {
			return agentActions(agentSetup, 'server', status, {
				onBack: () => handleTabChange('method'),
				onNext: () => handleTabChange('agent-install'),
				onClose: handleClose
			});
		}
		if (activeTab === 'agent-install' && status !== 'connected') {
			return agentInstallActions(() => handleTabChange('agent'), handleClose);
		}
		if (activeTab === 'deployment') {
			return [
				...backToMethod(() => handleTabChange('method')),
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
					onClick: returnToCommands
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
					onClick: returnToCommands
				},
				{ role: 'cancel', label: common_close(), onClick: handleClose }
			];
		}
		// No key of the chosen type yet: issuing it is the step's one action, and the step shows it
		// itself, centered with what the trial costs beneath it, so the footer has none.
		if (!keyMatches) return [];
		return [
			...(hasEmail
				? [
						{
							role: 'secondary' as const,
							label: daemons_emailInstallCommand(),
							onClick: handleEmail,
							disabled: emailMutation.isPending || settings == null || method == null,
							tooltip: method == null ? settings_serverSetup_pickMethod() : undefined,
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
							tooltip: method == null ? settings_serverSetup_pickMethod() : undefined,
							icon: Copy
						}
		];
	});

	// Windows offers the binary only, so picking it settles the method. Linux asks again.
	function selectOs(value: ServerOs) {
		os = value;
		method = value === 'windows' ? 'binary' : null;
		resetCopied();
		trackEvent('server_setup_os_selected', { os: value });
	}
</script>

<GenericModal
	{isOpen}
	name="server-setup"
	title={addingServer ? settings_serverSetup_titleAddServer() : settings_serverSetup_title()}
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
				if (activeTab === 'method') handleMethodNext();
				else if (activeTab === 'deployment') handleDeploymentNext();
				else if (activeTab === 'features') handleFeaturesNext();
				else if (activeTab === 'configure') form.handleSubmit();
			}}
		>
			{#if activeTab === 'method'}
				<SetupMethodStep bind:method={setupMethod} target="server" />
			{:else if activeTab === 'agent'}
				<SetupWithAi target="server" bind:progress={agentSetup} onManual={switchToManual} />
			{:else if activeTab === 'deployment'}
				<ServerTypeStep
					bind:deployment
					{access}
					{heldKeyType}
					org={organizationQuery.data}
					{trialPending}
					{instanceUsage}
					onUpgradeForAirGapped={upgradeForAirGapped}
					onAddCardForAirGapped={addCardForAirGapped}
					onChangePlan={changePlan}
				/>
			{:else if activeTab === 'features'}
				<FeaturesStep
					{form}
					{onFeatures}
					{choiceFeatures}
					{airGapped}
					{allServersTaken}
					{productionLocked}
				/>
			{:else if activeTab === 'configure'}
				<ConfigureStep
					{form}
					{values}
					{needsPublicUrl}
					{publicUrlBlank}
					{publicUrlUses}
					adminContactShown={values.admin_contact && !hiddenFeatures.has('admin_contact')}
				/>
			{:else if installer && (installer.type === 'agent' || verifyResult != null || status !== 'idle')}
				<InstallOutcome
					{installer}
					{verifyResult}
					{status}
					{os}
					publicUrl={(settings ?? setupServer?.install_settings)?.public_url ?? null}
					report={installReport}
					onTimeout={handleTimeout}
				/>
			{:else}
				<InstallCommand
					{os}
					bind:method
					{airGapped}
					{existingDatabase}
					{databasePasswordFits}
					{command}
					{keyMatches}
					{generateError}
					{trialNote}
					{keyNotes}
					generateLabel={trialPending
						? settings_serverSetup_generateKeyStartTrial({ days: trialDays })
						: settings_serverSetup_generateKey()}
					{generating}
					generateDisabled={generating || method == null}
					onGenerate={generateKey}
					{emailAskedUnverified}
					onOsSelect={selectOs}
					onCliSwitch={(cli) => {
						pickedCli = cli;
						resetCopied();
					}}
					onChoiceChange={resetCopied}
					{onCopied}
					{onPrepareCopied}
					prepareCopied={copiedPrepare}
					report={installReport}
				/>
			{/if}
		</form>
	</div>
</GenericModal>

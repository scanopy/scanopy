<script lang="ts">
	import { untrack, tick } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import { useQueryClient } from '@tanstack/svelte-query';
	import { queryKeys } from '#lib/api/query-client.ts';
	import {
		connectedIds,
		newerReport,
		newlyConnected
	} from '#lib/shared/components/setup/connection-status.ts';
	import { validateForm } from '#lib/shared/components/forms/form-context.ts';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import EmailVerificationNotice from '#lib/features/auth/components/EmailVerificationNotice.svelte';
	import { useEmailVerificationPending } from '#lib/features/auth/queries.ts';
	import SetupWithAi from '#lib/shared/components/setup/SetupWithAi.svelte';
	import SetupMethodStep from '#lib/shared/components/setup/SetupMethodStep.svelte';
	import {
		agentActions,
		agentInstallActions,
		agentSetupStatus,
		backToMethod,
		isAgentStep,
		newAgentSetup,
		offersAiSetup,
		setupTabs,
		type AgentSetup,
		type CliSource,
		type SetupMethod
	} from '#lib/shared/components/setup/setup-method.ts';
	import ModalHeaderIcon from '#lib/shared/components/layout/ModalHeaderIcon.svelte';
	import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import { pushError, pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { common_failedToCopy } from '#lib/paraglide/messages.js';
	import { redacted, trackEvent } from '#lib/shared/utils/analytics.ts';
	import { daemonReachProblems, entities, subnetTypes } from '#lib/shared/stores/metadata.ts';
	import type { components } from '#lib/api/schema';
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import {
		Settings,
		Terminal,
		Loader2,
		ArrowLeft,
		Mail,
		Copy,
		Check,
		KeyRound
	} from '@lucide/svelte';
	import confetti from 'canvas-confetti';
	import type { DaemonMode } from '../../types/base';
	import { fillInstallArtifactsKey, installStepCommand } from '../../types/base';
	import {
		useProvisionDaemonMutation,
		useDaemonQuery,
		useDaemonsQuery,
		useDaemonInstallCommandQuery,
		useEmailInstallCommandMutation,
		useProvisionEligibilityQuery,
		type InstallCommandParams
	} from '../../queries';
	import { useConfigQuery, isCloud } from '#lib/shared/stores/config-query.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { useTestReachabilityMutation } from '../../queries';
	import { getVisibleFieldIds } from '../../config';
	import {
		buildDefaultValues,
		buildInstallConfig,
		daemonAddress,
		DEFAULT_DAEMON_PORT,
		detectOS,
		slugifySiteName,
		type DaemonOS
	} from '../../utils';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { daemonSetupState, type DaemonConnectionStatus } from '../../stores/daemon-setup';
	import ConfigureStep from './steps/ConfigureStep.svelte';
	import InstallStep from './steps/InstallStep.svelte';
	import { useOfflineInstall } from '../../offline-install.svelte';
	import AdvancedStep from './steps/AdvancedStep.svelte';
	import ProvisionRefusedNotice from './ProvisionRefusedNotice.svelte';
	import CredentialsStep, {
		type PendingCredential
	} from '#lib/features/credentials/components/CredentialsStep.svelte';
	import {
		isDaemonHostOnly as isDaemonHostOnlyTargets,
		type Credential,
		type IntegrationTarget
	} from '#lib/features/credentials/types/base.ts';
	import { useCredentialsQuery } from '#lib/features/credentials/queries.ts';
	import {
		integrationTargetFor,
		isLockedOnly,
		junctionHostIds,
		junctionHostsOnSite
	} from '#lib/features/credentials/utils/credentialTargets.ts';
	import { useHostsByIds } from '#lib/features/hosts/queries.ts';
	import {
		useDiscoveriesQuery,
		useUpdateDiscoveryMutation
	} from '#lib/features/discovery/queries.ts';
	import {
		common_close,
		common_configure,
		common_install,
		common_integrations,
		common_next,
		daemons_createDaemon,
		daemons_credentialWizardReturn,
		daemons_credentialWizardReturnToInstall,
		daemons_credentialWizardTargetRequired,
		daemons_provisioningDaemon,
		daemons_emailInstallCommand,
		daemons_verifyEmailToEmailCommand,
		daemons_installCommandEmailed,
		daemons_installIveRunCommand,
		daemons_installIveStartedDocker,
		daemons_installCopyCommand,
		daemons_installCopiedToastLinux,
		daemons_installCopiedToastDocker,
		daemons_installCopiedToastMac,
		daemons_installCopiedToastWindows,
		daemons_installBackToInstall,
		daemons_installReturnToCommands,
		daemons_testingConnectionTo
	} from '#lib/paraglide/messages.js';
	import { credentialTypes } from '#lib/shared/stores/metadata.ts';

	interface Props {
		isOpen?: boolean;
		onClose: () => void;
		onNavigate?: (tab: string) => void;
		name?: string;
		/** The site the wizard opens on, as when Home asks for a daemon on a site with none. */
		siteId?: string | null;
		/** The network the daemon is being installed for, from subnet create. The connected state says
		 *  whether the host is on it. */
		expectedCidr?: string | null;
	}

	let {
		isOpen = false,
		onClose,
		onNavigate,
		name = undefined,
		siteId = null,
		expectedCidr = null
	}: Props = $props();

	// Queries & mutations
	const configQuery = useConfigQuery();
	const organizationQuery = useOrganizationQuery();
	const provisionDaemonMutation = useProvisionDaemonMutation();

	// Derived data
	let isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	// A host with no internet access installs from the server's daemon bundle.
	const offlineInstall = useOfflineInstall();
	let org = $derived(organizationQuery.data);
	let isFirstDaemon = $derived(!org?.daemon_connected);
	// Snapshot: tracks whether wizard was opened as first-daemon flow.
	// Prevents reactivity from flipping showWaitingUI when FirstDaemonRegistered appears.
	let startedAsFirstDaemon = $state(false);

	// Email install command
	let hasEmail = $derived(configQuery.data?.has_email_service ?? false);
	const emailInstallMutation = useEmailInstallCommandMutation();
	const verification = useEmailVerificationPending();
	// Set when an unverified user asks for the email. The server would refuse it, so the click
	// shows how to verify instead; the notice clears itself once the address is verified.
	let emailAskedUnverified = $state(false);

	// Sites
	const sitesQuery = useSitesQuery();
	let sitesData = $derived(sitesQuery.data ?? []);

	// Site selection
	let selectedSiteId = $state('');
	let nameManuallyEdited = $state(false);

	// API key state
	let keyState = $state<string | null>(null);

	// Credentials is its own stepper step (activeTab === 'credentials'); the shared
	// CredentialsStep owns the credential list and persistence.
	let credentialsStep: ReturnType<typeof CredentialsStep> | undefined = $state();
	let pendingCredentials = $state<PendingCredential[]>([]);
	let credentialIds = $state<string[]>([]);
	// The socket defaults are seeded once per open, so a row the user removed stays removed
	// when they go back to Setup and forward again.
	let credentialsSeeded = $state(false);

	// The org's default credentials whose type targets only the daemon host (the Docker and
	// Podman sockets) are listed by default as existing rows, each targeting the daemon host (a
	// `<uuid>@127.0.0.1` token). Setup creates none of them.
	const credentialsQuery = useCredentialsQuery();
	async function defaultDaemonHostCredentials(): Promise<Credential[]> {
		const credentials = credentialsQuery.data ?? (await credentialsQuery.refetch()).data ?? [];
		return credentials.filter(
			(c) =>
				c.is_default &&
				isDaemonHostOnlyTargets(credentialTypes.getMetadata(c.credential_type.type)?.targets)
		);
	}
	// Hosts on the selected site each existing credential is already assigned to through the
	// host/credential junction, listed on its card as in the discovery modal.
	const assignedHostsQuery = useHostsByIds(() => junctionHostIds(credentialsQuery.data ?? []));
	let junctionHostsByCredential = $derived(
		junctionHostsOnSite(credentialsQuery.data ?? [], assignedHostsQuery.data ?? [], selectedSiteId)
	);
	// Rows are added after the hosts resolve, and the site can change, so this re-applies on
	// both. It writes only when a row's hosts differ, so it settles after one pass.
	$effect(() => {
		const byCredential = junctionHostsByCredential;
		const hostKey = (hosts?: { id: string }[]) => (hosts ?? []).map((h) => h.id).join(',');
		let changed = false;
		const next = pendingCredentials.map((p) => {
			if (!p.isExisting) return p;
			const assigned = byCredential.get(p.credential.id);
			if (hostKey(p.lockedHosts) === hostKey(assigned)) return p;
			changed = true;
			return { ...p, lockedHosts: assigned };
		});
		if (changed) pendingCredentials = next;
	});

	// Real new credentials being created. Drives the CTA count. Existing rows, the default
	// sockets among them, are not created and not counted; this matches the creation filter (see
	// getCredentialsForCreate / collectCredentialIds).
	let unsavedCredentialCount = $derived(
		pendingCredentials.filter((p) => !p.isExisting && !credentialIds.includes(p.credential.id))
			.length
	);

	// OS selection
	let selectedOS: DaemonOS = $state(detectOS());
	// Chosen on the Configure step: the integrations created next take its OS as their daemon OS,
	// and the Install step shows that OS's commands without offering a different one.
	function handleOsSelect(os: DaemonOS) {
		selectedOS = os;
		trackEvent('daemon_install_os_selected', { os });
	}
	let linuxMethod = $state<'binary' | 'docker'>('binary');
	let windowsMethod = $state<'exe' | 'msi'>('exe');
	let isDockerInstall = $derived(selectedOS === 'linux' && linuxMethod === 'docker');
	let pickedCli = $state<CliSource>('npm');

	function recordCopy() {
		trackEvent('daemon_install_command_copied', {
			os: selectedOS,
			method: isDockerInstall ? 'compose' : 'binary',
			cli_source: shownInstall?.cli ?? null,
			plan: org?.plan?.type ?? null
		});
	}
	let installCtaLabel = $derived(
		isDockerInstall ? daemons_installIveStartedDocker() : daemons_installIveRunCommand()
	);
	let hasCopied = $state(false);

	// Reset hasCopied when the install command changes (Advanced settings, credentials, etc.)
	let prevInstallCommand = $state('');
	$effect(() => {
		const cmd = currentInstallCommand ?? '';
		if (hasCopied && prevInstallCommand && cmd !== prevInstallCommand) {
			hasCopied = false;
		}
		prevInstallCommand = cmd;
	});

	// ServerPoll reachability state
	let serverPollReachable = $state<boolean | null>(null);
	let isTestingReachability = $state(false);
	let serverPollReachabilityResult = $state<
		components['schemas']['TestReachabilityResponse'] | null
	>(null);
	const testReachabilityMutation = useTestReachabilityMutation();

	// Connection waiting state
	let provisionedDaemonId = $state('');
	let isProvisioning = $state(false);

	// The server refuses another daemon on Free, and while no owner of the org has verified their email. It
	// says so up front, so the wizard stops on its first step instead of after the user has
	// configured everything.
	const provisionEligibilityQuery = useProvisionEligibilityQuery({
		enabled: () => isOpen && !provisionedDaemonId
	});
	let provisionRefused = $derived(
		!!provisionEligibilityQuery.data?.plan_required ||
			!!provisionEligibilityQuery.data?.email_verification_required
	);

	// Daemon identity (name + site) is frozen once Configure is left, so credentials — which
	// are created against the selected site — can't be orphaned by a later site change.
	let configureCommitted = $state(false);

	const discoveriesQuery = useDiscoveriesQuery();
	const updateDiscoveryMutation = useUpdateDiscoveryMutation();

	// Reactive form values (form.state.values is NOT tracked by $derived)
	let formValues = $state<Record<string, string | number | boolean>>(buildDefaultValues());
	// A copied folder is offered only for Server Poll: a Daemon Poll daemon dials out anyway.
	// Declared before installCommandQuery, which reads it when the query is created.
	let copiedFolder = $derived(offlineInstall.copiedFolder && formValues.mode === 'server_poll');

	// Advanced settings committed for the install-command builder. Set at provision and on
	// leaving the Advanced panel — the builder is a pure read, so changing these re-fetches the
	// command without re-minting the key.
	let committedInstallParams = $state<InstallCommandParams | null>(null);

	// Install commands come from the pure builder (with an <API_KEY> placeholder); the minted key
	// is substituted in for display. Regenerating them never rotates the key.
	const installCommandQuery = useDaemonInstallCommandQuery(
		() => provisionedDaemonId || null,
		() => ({
			...(committedInstallParams ?? { purpose: 'install' }),
			offline: offlineInstall.ready,
			copied_folder: copiedFolder
		}),
		{ enabled: () => !!provisionedDaemonId && !!committedInstallParams }
	);
	let installArtifacts = $derived.by(() =>
		installCommandQuery.data && keyState
			? fillInstallArtifactsKey(installCommandQuery.data, keyState)
			: null
	);
	// The server's command for the chosen method, or null until it and the key both exist.
	let shownInstall = $derived(
		installStepCommand(installCommandQuery.data, keyState, selectedOS, linuxMethod, pickedCli)
	);
	let currentInstallCommand = $derived(shownInstall?.command ?? null);
	// Set once the first command arrives, so the step stays up, controls included, while a change
	// to Online or Air-gapped (or the bundle arriving) fetches the next one.
	let installStepShown = $state(false);
	$effect(() => {
		if (currentInstallCommand) installStepShown = true;
	});
	let connectionStatus = $state<DaemonConnectionStatus>('idle');
	// Whether the connection wait runs. ServerPoll holds it until the server reaches the daemon.
	let waitProgressing = $state(false);

	// Daemon-specific queries for connection detection
	const queryClient = useQueryClient();
	// Connected, with no networks reported yet. Declared before the daemon query that reads it,
	// and set below from that query's own data. A $derived here would read `daemonNetworks` before
	// its declaration, because the query's `enabled` reads this on creation.
	// eslint-disable-next-line svelte/prefer-writable-derived
	let findingNetworks = $state(false);
	// The copied-folder download reports its stages on the daemon, which the install step shows.
	let downloadCopied = $state(false);
	const provisionedDaemonQuery = useDaemonQuery(() => provisionedDaemonId || null, {
		enabled: () =>
			(connectionStatus === 'waiting' ||
				connectionStatus === 'trouble' ||
				findingNetworks ||
				downloadCopied) &&
			!!provisionedDaemonId
	});

	// The networks the first scan covers. The daemon reports them right after its session starts, a
	// few seconds after it connects, so the poll runs on until they arrive.
	const subnetsQuery = useSubnetsQuery();
	let reportedNetworkIds = $derived(provisionedDaemonQuery.data?.interfaced_subnet_ids ?? []);
	let daemonNetworks = $derived(
		(subnetsQuery.data ?? []).filter(
			(s) =>
				reportedNetworkIds.includes(s.id) &&
				subnetTypes.getMetadata(s.subnet_type).network_scan_discovery_eligible
		)
	);
	$effect(() => {
		findingNetworks = connectionStatus === 'connected' && daemonNetworks.length === 0;
	});
	function getDefaultDaemonName(siteId: string): string {
		const site = sitesData.find((n) => n.id === siteId);
		if (site) {
			const slug = slugifySiteName(site.name);
			if (slug) return `scanopy-daemon-${slug}`;
		}
		return 'scanopy-daemon';
	}

	// Default to the first site whenever none of the user's sites is selected: on a first daemon,
	// where the picker is hidden, and when the configure step mounts late (after the email
	// verification notice clears) with nothing chosen.
	$effect(() => {
		if (sitesData.length > 0 && !sitesData.some((s) => s.id === selectedSiteId)) {
			selectedSiteId = sitesData[0].id;
		}
	});

	// Per-step funnel analytics: fire once each time a step becomes the active step
	let lastViewedStep = $state<string | null>(null);
	$effect(() => {
		if (!isOpen) {
			lastViewedStep = null;
			return;
		}
		if (activeTab !== lastViewedStep) {
			lastViewedStep = activeTab;
			trackEvent('daemon_wizard_step_viewed', { step: redacted(activeTab) });
		}
	});

	$effect(() => {
		if (selectedSiteId && !nameManuallyEdited) {
			const defaultName = getDefaultDaemonName(selectedSiteId);
			untrack(() => form.setFieldValue('name', defaultName));
		}
	});

	// TanStack Form
	const form = createForm(() => ({
		defaultValues: buildDefaultValues(),
		onSubmit: async () => {
			// No-op; submission is handled by step navigation
		}
	}));

	$effect(() => {
		const { unsubscribe } = form.store.subscribe(() => {
			formValues = { ...form.state.values } as Record<string, string | number | boolean>;
		});
		return unsubscribe;
	});

	// Derived commands.
	//
	// Integration targeting for this daemon, seeded onto its discovery row at provision
	// (`seed_credential_refs`) so the credential is probed on the first scan and assigned to a
	// host only once that probe succeeds. The scope is derived from the type's `targets`
	// metadata, not from the IP count alone — "no IPs" means site-wide for a broadcast-capable
	// type but "nothing chosen" for one that excludes Site, which yields no target at all.
	// The wizard validates the selection first, so a dropped target means an unusable one.
	let seedCredentialRefs = $derived(
		pendingCredentials.flatMap((p): IntegrationTarget[] => {
			// Only persisted credentials can be referenced: existing ones, and new ones once created.
			// A row listed only for its assigned hosts already runs on them; nothing to seed.
			if (!credentialIds.includes(p.credential.id) || isLockedOnly(p)) return [];
			const target = integrationTargetFor(
				p.credential.id,
				credentialTypes.getMetadata(p.credential.credential_type.type)?.targets,
				p.targetIps
			);
			return target ? [target] : [];
		})
	);
	// Persisted credentials whose current selection maps to no scope their type permits. A
	// `$derived` can't raise an error, so the write paths check this and refuse rather than
	// silently pushing a ref list with the credential missing.
	let untargetableCredentialNames = $derived(
		pendingCredentials
			.filter(
				(p) =>
					credentialIds.includes(p.credential.id) &&
					!isLockedOnly(p) &&
					integrationTargetFor(
						p.credential.id,
						credentialTypes.getMetadata(p.credential.credential_type.type)?.targets,
						p.targetIps
					) === null
			)
			.map((p) => p.credential.name)
	);
	// Check for form validation errors (only visible fields)
	let visibleFields = $derived(getVisibleFieldIds(formValues));
	let serverPollAddress = $derived(
		daemonAddress(
			String(formValues.daemonUrl ?? ''),
			Number(formValues.daemonPort) || DEFAULT_DAEMON_PORT,
			formValues.behindProxy === true
		)
	);
	let hasErrors = $derived.by(() => {
		const fieldMeta = form.state.fieldMeta;
		for (const fieldKey of Object.keys(fieldMeta)) {
			if (!visibleFields.has(fieldKey)) continue;
			const meta = fieldMeta[fieldKey];
			if (meta?.errors && meta.errors.length > 0) {
				return true;
			}
		}
		return false;
	});

	// --- Tab / step state ---
	// Steps: Setup method, then Connect your agent -> Install, or Configure -> Credentials (optional) -> Install.
	// Until AI setup ships there is one method, so the steps start at Configure.
	const firstStep = offersAiSetup() ? 'method' : 'configure';
	const initialMethod = offersAiSetup() ? null : 'manual';
	let setupMethod = $state<SetupMethod | null>(initialMethod);
	let agentSetup = $state<AgentSetup>(newAgentSetup());
	let activeTab = $state(firstStep);
	let furthestReached = $state(0);
	let showAdvanced = $state(false);

	let manualTabs: ModalTab[] = $derived([
		{ id: 'configure', label: common_configure(), icon: Settings },
		{
			id: 'credentials',
			label: common_integrations(),
			icon: KeyRound,
			disabled: furthestReached < 1
		},
		{
			id: 'install',
			label: common_install(),
			icon: Terminal,
			disabled: furthestReached < 1
		}
	]);

	let tabs = $derived(setupTabs(setupMethod, manualTabs, agentSetup, connectionStatus));

	function handleMethodNext() {
		if (setupMethod == null) return;
		trackEvent('setup_method_chosen', { target: 'daemon', method: setupMethod });
		activeTab = setupMethod === 'ai' ? 'agent' : 'configure';
	}

	function switchToManual() {
		trackEvent('setup_with_ai_switched_to_manual', {
			target: 'daemon',
			command: agentSetupStatus(agentSetup)
		});
		setupMethod = 'manual';
		handleTabChange('configure');
	}

	function handleTabChange(tabId: string) {
		showAdvanced = false;
		if (connectionStatus !== 'connected') {
			// The wait for the agent's daemon starts with its step and ends when the user leaves the agent.
			if (tabId === 'agent-install') setConnectionStatus('waiting');
			else if (isAgentStep(activeTab) && !isAgentStep(tabId)) setConnectionStatus('idle');
		}
		activeTab = tabId;
		// The Install step needs a provisioned daemon regardless of how it's reached — including
		// jumping straight here from the tab strip, skipping Credentials entirely. Kicked off
		// rather than awaited: GenericModal has already switched its tab strip, so blocking here
		// would leave the strip and the content out of step.
		if (tabId === 'install') void ensureProvisioned();
	}

	// --- Provisioning ---
	/**
	 * Provision the daemon record and its 1:1 key, seeding any credentials created in the
	 * Credentials step onto its discovery row. Runs on the way into the Install step — later
	 * than the daemon's identity is settled, because the credentials don't exist until then.
	 *
	 * Idempotent: once provisioned, further credential edits are pushed to the discovery row
	 * rather than re-provisioning, which would rotate the key out from under a command the user
	 * may already have copied.
	 */
	async function ensureProvisioned() {
		if (provisionedDaemonId) {
			await syncSeededCredentialRefs();
			return;
		}
		if (isProvisioning) return;

		const daemonName = (form.state.values['name'] as string) ?? 'daemon';
		const mode = (form.state.values['mode'] as DaemonMode) ?? 'daemon_poll';

		// Both modes provision a record bound 1:1 to a fresh key. ServerPoll also
		// captures the reachable URL the server dials; DaemonPoll dials out, so it
		// has none. Install commands are fetched separately from the builder.
		const isServerPoll = mode === 'server_poll';
		isProvisioning = true;
		try {
			const result = await provisionDaemonMutation.mutateAsync({
				name: daemonName,
				site_id: selectedSiteId,
				mode,
				...(isServerPoll ? serverPollAddress : { url: null }),
				seed_credential_refs: seedCredentialRefs,
				os: selectedOS
			});
			keyState = result.daemon_api_key;
			provisionedDaemonId = result.daemon.id;
			committedInstallParams = installCommandParams();
		} catch {
			// The API client reports the failure.
		} finally {
			isProvisioning = false;
		}
	}

	/**
	 * Push credential targeting onto an already-provisioned daemon's discovery row — for the user
	 * who reaches Install, goes back, and adds or removes a credential. Without this the seeded
	 * refs would silently keep the state they had at provision time.
	 */
	async function syncSeededCredentialRefs() {
		// Reachable without going through the wizard's validation — the Install tab can be
		// clicked directly after a credential's targets were edited. Refuse rather than write a
		// ref list that has quietly dropped it.
		if (untargetableCredentialNames.length > 0) {
			pushError(
				daemons_credentialWizardTargetRequired({
					credentials: untargetableCredentialNames.join(', ')
				})
			);
			return;
		}
		const refs = seedCredentialRefs;
		const discoveries = await discoveriesQuery.refetch();
		const discovery = (discoveries.data ?? []).find((d) => d.daemon_id === provisionedDaemonId);
		if (!discovery) return;

		const fingerprint = (targets: IntegrationTarget[]) =>
			JSON.stringify(
				targets
					.map((t) => `${t.scope}:${t.credential_id}:${t.scope === 'Hosts' ? t.ips.join('+') : ''}`)
					.sort()
			);
		if (fingerprint(discovery.integration_targets) === fingerprint(refs)) return;

		try {
			await updateDiscoveryMutation.mutateAsync({ ...discovery, integration_targets: refs });
		} catch {
			// The API client reports the failure. This is a background sync, so the
			// generic message loses the hint about checking discovery settings.
		}
	}

	/** The advanced settings the builder should fold into the install command. */
	function installCommandParams(values = formValues): InstallCommandParams {
		const cfg = buildInstallConfig(values);
		return {
			purpose: 'install',
			log_level: cfg.log_level ?? undefined,
			log_file: cfg.log_file ?? undefined,
			heartbeat_interval: cfg.heartbeat_interval ?? undefined,
			bind_address: cfg.bind_address ?? undefined,
			allow_self_signed_certs: cfg.allow_self_signed_certs ?? undefined,
			accept_invalid_scan_certs: cfg.accept_invalid_scan_certs ?? undefined,
			interfaces: cfg.interfaces ?? undefined
			// No credential_refs: the install command never carries targeting. That param is for
			// manual seeding only; UI installs get their targeting from the daemon's discovery row.
		};
	}

	/**
	 * Leave the Advanced panel, folding any changes into the emitted install command. The
	 * builder is a pure read, so this re-fetches the command — it never re-mints the key.
	 */
	function closeAdvanced() {
		showAdvanced = false;
		committedInstallParams = installCommandParams();
	}

	// --- Navigation handlers ---
	async function handleNext() {
		if (activeTab === 'configure') {
			// Provisioning would be refused; the notice above the form says why.
			if (provisionRefused || !selectedSiteId) return;
			const fields = getVisibleFieldIds(formValues);
			const isValid = await validateForm(form, fields);

			if (!isValid) return;

			// ServerPoll: Next tests the address. On Cloud it has to be reachable. A self-hosted server
			// tests only a reverse proxy's certificate, because the proxy may not be set up yet.
			const isBehindProxy = serverPollAddress.listen_port != null;
			if (
				formValues.mode === 'server_poll' &&
				(isCloudDeployment || isBehindProxy) &&
				serverPollReachable !== true
			) {
				const daemonUrlBase = String(formValues.daemonUrl ?? '');
				if (!daemonUrlBase) return;
				isTestingReachability = true;
				serverPollReachabilityResult = null;
				try {
					const result = await testReachabilityMutation.mutateAsync({
						url: serverPollAddress.url,
						check_health: false,
						behind_proxy: isBehindProxy
					});
					const isProxyCertificate =
						result.problem != null &&
						daemonReachProblems.getMetadata(result.problem).is_proxy_certificate;
					if (isCloudDeployment || isProxyCertificate) {
						serverPollReachable = result.reachable;
						serverPollReachabilityResult = result;
						if (!result.reachable) return; // stay on step, result shown inline
					}
				} catch {
					if (isCloudDeployment) {
						serverPollReachable = false;
						serverPollReachabilityResult = {
							reachable: false,
							error: 'Failed to test reachability'
						};
						return;
					}
				} finally {
					isTestingReachability = false;
				}
			}

			trackEvent('daemon_wizard_step_completed', { step: 'configure' });

			// Provisioning happens on the way into Install, not here: every daemon gets a
			// server-side record with a fresh 1:1 key, and the credentials created in the next
			// step are seeded onto its discovery row by that same call.
			configureCommitted = true;
			if (furthestReached < 1) furthestReached = 1;
			// Advance to the Credentials step (step 2). It's optional — the user can
			// Skip to Install (step 3), which is also unlocked.
			activeTab = 'credentials';
			if (!credentialsSeeded) {
				credentialsSeeded = true;
				await tick();
				await credentialsStep?.addExistingCredentials(await defaultDaemonHostCredentials());
			}
		}
	}

	// --- Connection waiting ---
	/** The Setup page polls for the daemon while its install runs, so it gets the status too. */
	function setConnectionStatus(status: DaemonConnectionStatus) {
		connectionStatus = status;
		daemonSetupState.set({ connectionStatus: status });
	}

	function startWaitingTimeout() {
		waitProgressing = true;
	}

	function getCopiedToastMessage(): string {
		if (selectedOS === 'linux' && linuxMethod === 'docker')
			return daemons_installCopiedToastDocker();
		if (selectedOS === 'macos') return daemons_installCopiedToastMac();
		if (selectedOS === 'windows') return daemons_installCopiedToastWindows();
		return daemons_installCopiedToastLinux();
	}

	async function handleCopyCommand() {
		if (!currentInstallCommand) return;
		try {
			await copyText(currentInstallCommand);
			hasCopied = true;
			recordCopy();
			pushSuccess(getCopiedToastMessage());
		} catch (error) {
			pushWarning(common_failedToCopy({ error: String(error) }));
		}
	}

	function handleInstalled() {
		setConnectionStatus('waiting');
		trackEvent('daemon_install_confirmed');

		// Every mode starts the wait at once. A ServerPoll wait that runs out tests the daemon's URL,
		// which names why the server can't reach it.
		startWaitingTimeout();
	}

	// The report on screen when the user went back to the commands. It belongs to the run they are
	// replacing, so the wizard ignores it until the new run sends its own.
	let staleReportAt = $state<string | null>(null);
	let installReport = $derived(
		newerReport(provisionedDaemonQuery.data?.install_report, staleReportAt)
	);

	function handleReviewCommands() {
		staleReportAt = provisionedDaemonQuery.data?.install_report?.at ?? null;
		connectionStatus = 'idle';
		// Don't update store — polling continues via org query
	}

	function handleViewDiscovery() {
		onNavigate?.('topology');
		handleOnClose();
	}

	function handleProgressComplete(reason?: 'troubleshoot') {
		if (connectionStatus === 'waiting') {
			setConnectionStatus('trouble');
			trackEvent(
				reason === 'troubleshoot'
					? 'daemon_install_troubleshoot_opened'
					: 'daemon_connection_timeout',
				{ setup_method: setupMethod }
			);
		}
	}

	function handleReviewCommandsFromTrouble() {
		staleReportAt = provisionedDaemonQuery.data?.install_report?.at ?? null;
		connectionStatus = 'idle';
		trackEvent('daemon_trouble_review_commands');
	}

	function handleEnableSelfSigned() {
		form.setFieldValue('allowSelfSignedCerts', true);
		// Read from the form directly: `formValues` syncs through the store subscription.
		committedInstallParams = installCommandParams({
			...form.state.values,
			allowSelfSignedCerts: true
		} as Record<string, string | number | boolean>);
		connectionStatus = 'idle';
		trackEvent('daemon_trouble_enable_self_signed');
	}

	// Setup by the user's AI agent. The agent creates the daemon and picks its site, so the one it
	// set up is the first to connect of those that hadn't when the step opened.
	let knownDaemons = $state<Set<string> | null>(null);
	const daemonsQuery = useDaemonsQuery({ enabled: () => isOpen && isAgentStep(activeTab) });
	$effect(() => {
		if (!isAgentStep(activeTab) || knownDaemons != null) return;
		if (!daemonsQuery.isSuccess || daemonsQuery.isFetching) return;
		knownDaemons = connectedIds(daemonsQuery.data);
	});
	let agentDaemon = $derived.by(() => {
		if (!isAgentStep(activeTab) || connectionStatus === 'connected') return null;
		if (agentSetup.state.type !== 'ready') return null;
		return newlyConnected(daemonsQuery.data ?? [], knownDaemons);
	});
	$effect(() => {
		if (!agentDaemon) return;
		provisionedDaemonId = agentDaemon.id;
		selectedSiteId = agentDaemon.site_id;
		if (agentSetup.state.type === 'ready') agentSetup.state.command = 'connected';
		activeTab = 'agent-install';
		untrack(markConnected);
	});

	function markConnected() {
		setConnectionStatus('connected');
		// The connection poll refreshes only this daemon's own query. The Daemons table reads the list
		// pages, which still hold the daemon as never seen. Refetch rather than patch: the server
		// derives its status.
		queryClient.invalidateQueries({ queryKey: queryKeys.daemons.all });
		waitProgressing = false;
		confetti({ particleCount: 100, spread: 70, origin: { y: 0.6 } });
		trackEvent('daemon_connected');
	}

	// While waiting, the live-update stream refetches the provisioned daemon when it reports an
	// install stage or first checks in. Its networks have no live update, so after it connects the
	// daemon and its subnets are polled every 5s until they arrive.
	$effect(() => {
		if (findingNetworks && provisionedDaemonId) {
			const interval = setInterval(() => {
				provisionedDaemonQuery.refetch();
				subnetsQuery.refetch();
			}, 5000);
			return () => clearInterval(interval);
		}
	});

	// Detect connection when the daemon first checks in. Every daemon is provisioned before the
	// Install step, and registration claims that record rather than creating a new one, so
	// `last_seen` becoming non-null is the arrival signal for both modes.
	$effect(() => {
		if (
			(connectionStatus === 'waiting' || connectionStatus === 'trouble') &&
			provisionedDaemonId &&
			provisionedDaemonQuery.data?.last_seen
		) {
			markConnected();
		}
	});

	// --- Close / Open ---
	function handleOnClose() {
		trackEvent('daemon_wizard_closed');

		daemonSetupState.set({ connectionStatus: 'idle' });

		waitProgressing = false;

		// The key and the daemon it is bound to go together: keeping the daemon id while dropping
		// the key left a reopened wizard skipping provisioning with no key to show.
		keyState = null;
		provisionedDaemonId = '';
		committedInstallParams = null;
		isProvisioning = false;
		configureCommitted = false;
		nameManuallyEdited = false;
		activeTab = firstStep;
		setupMethod = initialMethod;
		agentSetup = newAgentSetup();
		pickedCli = 'npm';
		furthestReached = 0;
		showAdvanced = false;
		credentialsSeeded = false;
		pendingCredentials = [];
		credentialIds = [];
		connectionStatus = 'idle';
		serverPollReachable = null;
		isTestingReachability = false;
		serverPollReachabilityResult = null;

		// Reset form fields to defaults so advanced overrides don't persist
		const defaults = buildDefaultValues();
		for (const [key, value] of Object.entries(defaults)) {
			form.setFieldValue(key, value);
		}

		onClose();
	}

	function handleOpen() {
		knownDaemons = null;
		trackEvent('daemon_wizard_opened');
		staleReportAt = null;
		downloadCopied = false;
		nameManuallyEdited = false;
		activeTab = firstStep;
		setupMethod = initialMethod;
		agentSetup = newAgentSetup();
		pickedCli = 'npm';
		furthestReached = 0;
		showAdvanced = false;
		credentialsSeeded = false;
		connectionStatus = 'idle';
		startedAsFirstDaemon = isFirstDaemon;
		serverPollReachable = null;
		serverPollReachabilityResult = null;
		configureCommitted = false;
		installStepShown = false;
		hasCopied = false;
		if (siteId) selectedSiteId = siteId;
	}

	let colorHelper = entities.getColorHelper('Daemon');
	let title = daemons_createDaemon();

	async function handleCredentialsContinue() {
		const ids = await credentialsStep?.collectCredentialIds();
		if (ids === null || ids === undefined) return; // validation failed
		trackEvent('daemon_wizard_step_completed', {
			step: 'credentials',
			skipped: ids.length === 0,
			types_selected: new Set(pendingCredentials.map((p) => p.credential.credential_type.type))
				.size,
			credentials_attached: ids.length
		});
		// Provision after the credentials exist, so they're seeded onto the
		// daemon's discovery row in the same call.
		await ensureProvisioned();
		activeTab = 'install';
	}

	function handleEmailInstallCommand() {
		if (!committedInstallParams) return;
		if (verification.pending) {
			emailAskedUnverified = true;
			return;
		}
		// The server rebuilds the command from the same params the
		// on-screen command came from; it never takes rendered text.
		emailInstallMutation.mutate(
			{
				daemon_id: provisionedDaemonId,
				...committedInstallParams,
				offline: offlineInstall.ready,
				copied_folder: copiedFolder,
				os: selectedOS,
				docker: isDockerInstall,
				cli: shownInstall?.cli ?? 'script',
				api_key: keyState
			},
			{
				// The command is in their inbox, so the footer moves on as it does after a copy.
				onSuccess: () => {
					hasCopied = true;
					pushSuccess(daemons_installCommandEmailed());
				}
			}
		);
	}

	let actions = $derived.by<ModalAction[]>(() => {
		if (activeTab === 'method') {
			return [
				{
					role: 'primary',
					label: common_next(),
					onClick: handleMethodNext,
					disabled: provisionRefused || setupMethod == null,
					large: true
				}
			];
		}
		if (activeTab === 'agent') {
			return agentActions(agentSetup, 'daemon', connectionStatus, {
				onBack: () => handleTabChange('method'),
				onNext: () => handleTabChange('agent-install'),
				onClose: handleOnClose
			});
		}
		if (activeTab === 'agent-install' && connectionStatus !== 'connected') {
			return agentInstallActions(() => handleTabChange('agent'), handleOnClose);
		}
		if (activeTab === 'credentials') {
			return [
				{
					role: 'primary',
					label:
						unsavedCredentialCount > 0
							? daemons_credentialWizardReturn({ count: unsavedCredentialCount })
							: daemons_credentialWizardReturnToInstall(),
					onClick: handleCredentialsContinue,
					disabled: credentialsStep?.busy || isProvisioning
				}
			];
		}
		if (showAdvanced) {
			return [
				{
					role: 'primary',
					label: daemons_installBackToInstall(),
					onClick: closeAdvanced,
					icon: ArrowLeft
				}
			];
		}
		if (activeTab === 'configure') {
			return [
				...backToMethod(() => handleTabChange('method')),
				{
					role: 'primary',
					label: isTestingReachability
						? daemons_testingConnectionTo({
								url: String(formValues.daemonUrl ?? ''),
								port: String(formValues.daemonPort || DEFAULT_DAEMON_PORT)
							})
						: common_next(),
					onClick: handleNext,
					disabled: isTestingReachability || provisionRefused || !selectedSiteId,
					large: true,
					busy: isTestingReachability
				}
			];
		}
		if (activeTab !== 'install' && activeTab !== 'agent-install') return [];
		if (connectionStatus === 'connected') {
			return [{ role: 'primary', label: common_close(), onClick: handleOnClose }];
		}
		if (connectionStatus === 'waiting' || connectionStatus === 'trouble') {
			return [
				{
					role: 'secondary',
					label: daemons_installReturnToCommands(),
					onClick: handleReviewCommands
				},
				{ role: 'cancel', label: common_close(), onClick: handleOnClose }
			];
		}
		// Air-gapped with no bundle: the step shows only the download command, and the install
		// command (online until the bundle arrives) isn't the one to copy, email or confirm.
		if (offlineInstall.blocked) {
			return [{ role: 'cancel', label: common_close(), onClick: handleOnClose }];
		}
		return [
			...(hasEmail && currentInstallCommand && committedInstallParams
				? [
						{
							role: 'secondary' as const,
							label: daemons_emailInstallCommand(),
							onClick: handleEmailInstallCommand,
							disabled: emailInstallMutation.isPending,
							icon: Mail
						}
					]
				: []),
			hasCopied
				? { role: 'primary', label: installCtaLabel, onClick: handleInstalled, icon: Check }
				: {
						role: 'primary',
						label: daemons_installCopyCommand(),
						onClick: handleCopyCommand,
						disabled: !currentInstallCommand,
						busy: !currentInstallCommand,
						icon: Copy
					}
		];
	});
</script>

<GenericModal
	{isOpen}
	{title}
	{name}
	size="full"
	fixedHeight={true}
	onClose={handleOnClose}
	onOpen={handleOpen}
	{tabs}
	{activeTab}
	tabStyle="stepper"
	onTabChange={handleTabChange}
	{actions}
>
	{#snippet headerIcon()}
		<ModalHeaderIcon Icon={entities.getIconComponent('Daemon')} color={colorHelper.color} />
	{/snippet}

	<div class="flex min-h-0 flex-1 flex-col overflow-hidden">
		{#if showAdvanced}
			<div class="flex-1 overflow-auto p-4 sm:p-6">
				<AdvancedStep {form} {formValues} {selectedOS} {linuxMethod} />
			</div>
		{:else if activeTab === 'credentials'}
			<CredentialsStep
				bind:this={credentialsStep}
				siteId={selectedSiteId}
				bind:pendingCredentials
				bind:credentialIds
				daemonOs={selectedOS}
				daemonName={String(formValues.name ?? '')}
				assignedRowsRemovable
			/>
		{:else}
			<div class="flex-1 overflow-auto p-4 sm:p-6">
				{#key activeTab}
					{#if activeTab === 'method' || activeTab === 'configure'}
						{#if provisionRefused && provisionEligibilityQuery.data}
							<!-- The configure fields stay hidden: none of the options uses them. -->
							<ProvisionRefusedNotice
								eligibility={provisionEligibilityQuery.data}
								onClose={() => onClose()}
							/>
						{:else if activeTab === 'method'}
							<SetupMethodStep bind:method={setupMethod} target="daemon" />
						{:else}
							<ConfigureStep
								{form}
								{selectedOS}
								onOsSelect={handleOsSelect}
								osLocked={credentialIds.length > 0}
								{formValues}
								{selectedSiteId}
								onSiteChange={(id) => (selectedSiteId = id)}
								onNameInput={() => (nameManuallyEdited = true)}
								identityLocked={configureCommitted}
								{isFirstDaemon}
								onReachabilityChange={(r) => {
									serverPollReachable = r;
									if (r === null) serverPollReachabilityResult = null;
								}}
								bind:reachabilityResult={serverPollReachabilityResult}
							/>
						{/if}
					{:else if activeTab === 'agent'}
						<SetupWithAi target="daemon" bind:progress={agentSetup} onManual={switchToManual} />
					{:else if activeTab === 'agent-install' || installStepShown}
						<InstallStep
							installer={activeTab === 'agent-install'
								? { type: 'agent', onManual: switchToManual }
								: { type: 'user' }}
							{selectedOS}
							onOsSelect={(os) => (selectedOS = os)}
							{linuxMethod}
							onLinuxMethodChange={(method) => (linuxMethod = method)}
							{windowsMethod}
							onWindowsMethodChange={(method) => (windowsMethod = method)}
							command={currentInstallCommand ?? ''}
							cli={shownInstall?.cli ?? null}
							onCliSwitch={(cli) => (pickedCli = cli)}
							offline={offlineInstall.offline}
							onOfflineChange={offlineInstall.setOffline}
							{copiedFolder}
							onCopiedFolderChange={formValues.mode === 'server_poll'
								? offlineInstall.setCopiedFolder
								: undefined}
							onCopiedFolderDownloadCopied={() => (downloadCopied = true)}
							bundle={offlineInstall.bundle}
							{hasErrors}
							isFirstDaemon={startedAsFirstDaemon}
							{connectionStatus}
							onViewDiscovery={handleViewDiscovery}
							{daemonNetworks}
							{expectedCidr}
							onAdvanced={() => (showAdvanced = true)}
							artifacts={installArtifacts}
							daemonMode={(formValues.mode as DaemonMode) ?? 'daemon_poll'}
							daemonName={String(formValues.name ?? 'scanopy-daemon')}
							logFilePath={String(formValues.logFile ?? '')}
							daemonUrl={serverPollAddress.url}
							{provisionedDaemonId}
							{installReport}
							{waitProgressing}
							onStartWaitingTimeout={startWaitingTimeout}
							onProgressComplete={handleProgressComplete}
							onReviewCommands={handleReviewCommandsFromTrouble}
							onEnableSelfSigned={handleEnableSelfSigned}
							onCopied={() => {
								hasCopied = true;
								recordCopy();
								pushSuccess(getCopiedToastMessage());
							}}
						>
							{#snippet belowCommand()}
								{#if emailAskedUnverified}
									<EmailVerificationNotice body={daemons_verifyEmailToEmailCommand()} />
								{/if}
							{/snippet}
						</InstallStep>
					{:else}
						<!-- Provisioning or the install-command fetch is in flight (reaching Install via
						     the tab strip doesn't await it). Show nothing until the server's command and
						     the key both exist. -->
						<div class="flex flex-1 items-center justify-center gap-3 p-6 text-muted">
							<Loader2 class="h-4 w-4 animate-spin" />
							{daemons_provisioningDaemon()}
						</div>
					{/if}
				{/key}
			</div>
		{/if}
	</div>
</GenericModal>

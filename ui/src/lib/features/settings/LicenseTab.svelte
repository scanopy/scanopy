<script lang="ts">
	import { usePreloadStripe } from '#lib/features/billing/stripe.svelte.ts';
	import { RefreshCw } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import LicenseInstancesCard from './LicenseInstancesCard.svelte';
	import AirGappedBlockerNotice from './AirGappedBlockerNotice.svelte';
	import {
		useCurrentLicenseKeyQuery,
		useRotateLicenseKeyMutation
	} from '#lib/features/billing/queries.ts';
	import { useKeyTypeAccess, useKeyTypeSwitch, usePlanSwitch } from './license-key-type.svelte.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import {
		hasLicensedPlan,
		isLicenseTrialPending,
		isPlanLapsed
	} from '#lib/features/organizations/types.ts';
	import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
	import { ApiError } from '#lib/api/client.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { canPay, getTrialDaysLeft } from '#lib/shared/utils/trial.ts';
	import { useIssueSummaryQuery } from '#lib/features/issues/queries.ts';
	import { pushSuccess } from '#lib/shared/stores/feedback.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import { formatLongDate, formatTimestamp } from '#lib/shared/utils/formatting.ts';
	import { startSetupPayment } from '#lib/shared/billing/setup-payment.ts';
	import type { components } from '#lib/api/schema';
	import {
		apiKeys_rotateKey,
		billing_addPaymentMethod,
		common_airGapped,
		common_continue,
		common_license,
		common_never,
		common_online,
		common_tier,
		settings_billing_license_airGappedCurrentUntil,
		settings_billing_license_keyTypeLabel,
		settings_billing_license_lastCheckIn,
		settings_billing_license_onlineLockedUntil,
		settings_billing_license_trialEnds,
		settings_billing_license_validThrough,
		settings_billing_license_viewSelfHostedPlans,
		settings_billing_license_rotateConfirm,
		settings_billing_license_rotateTitle,
		settings_billing_license_rotated,
		settings_billing_license_selfHostedPlanRequired,
		settings_billing_license_setUpAirGappedServer,
		settings_billing_license_setUpOnlineServer,
		settings_billing_license_setUpServer,
		settings_billing_license_useCloudInstead,
		settings_billing_license_switchAirGappedConfirm,
		settings_billing_license_switchAirGappedTrialConfirm,
		settings_serverSetup_airGappedSwitchesPlan,
		settings_billing_license_trialStartsAtSetup,
		settings_serverSetup_trialUsed,
		settings_billing_license_switchOnlineConfirm,
		settings_billing_license_switchTitle,
		settings_billing_payInvoice
	} from '#lib/paraglide/messages.js';

	type LicenseKeyType = components['schemas']['LicenseKeyType'];

	let {
		onClose,
		licensedPlanPending = false
	}: {
		onClose: () => void;
		/** A licensed plan was just picked and the org hasn't caught up: show the key, not the preview. */
		licensedPlanPending?: boolean;
	} = $props();

	const organizationQuery = useOrganizationQuery();
	let org = $derived(organizationQuery.data);
	const configQuery = useConfigQuery();
	let isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);

	const rotateMutation = useRotateLicenseKeyMutation();

	// Wait for the real org to carry the plan: minting before the checkout webhook
	// lands returns 403 NotLicensed. The tab opens on a provisional signal from the
	// plan picker, so this can be false for the first second or two.
	//
	// The first key issued starts the trial, so a pending trial waits for server setup, which
	// says so before it asks for the key. Opening this tab never starts one.
	let trialPending = $derived(isLicenseTrialPending(org, isCloudDeployment));
	let trialDays = $derived(billingPlans.getMetadata(org?.plan?.type ?? null).trial_days ?? 0);
	const keyQuery = useCurrentLicenseKeyQuery(
		() => org != null && hasLicensedPlan(org) && !trialPending
	);
	// The key was refused because the trial has been used and no plan chosen since.
	let trialUsed = $derived(
		keyQuery.error instanceof ApiError && keyQuery.error.code === 'billing_subscription_required'
	);
	// A disabled query keeps its last data, and AppShell drops it only after this
	// renders, so a key left over from a license plan is never read off a cloud plan.
	let keyData = $derived(org != null && hasLicensedPlan(org) ? keyQuery.data : undefined);
	let currentKey = $derived(keyData?.key ?? null);
	let keyType = $derived<LicenseKeyType>(keyData?.key_type ?? 'Online');
	// An org on a cloud plan sees the tab as a preview of what a self-hosted plan
	// gives it: the same controls, disabled.
	let preview = $derived(org != null && !hasLicensedPlan(org) && !licensedPlanPending);
	// Until a server has used the key there is nothing to rotate it away from, and
	// "Last check-in: Never" says nothing the empty server list doesn't.
	let hasCheckedIn = $derived(org?.license_checkin_at != null);

	let planType = $derived(org?.plan?.type ?? null);
	const access = useKeyTypeAccess(
		() => org,
		() => keyType,
		() => preview
	);
	const keySwitch = useKeyTypeSwitch();
	const planSwitch = usePlanSwitch();
	let isTrialing = $derived(access.isTrialing);
	let openInvoiceUrl = $derived(access.openInvoiceUrl);
	let airGappedBlocker = $derived(access.blocker);
	let airGappedCurrentUntil = $derived(access.currentUntil);
	// A lapsed org is told its plan ended and its key has stopped by
	// PlanLapsedBanner, which renders in this modal's frame. No date is quoted on
	// the card: after a write-off it is in the past, and after an ordinary lapse
	// it is a deadline the org can no longer act on.
	let isLapsed = $derived(!preview && org != null && isPlanLapsed(org));
	// The card prompt is a billing Issue whose fix is a card. On a license plan the trial Issue
	// opens for the whole trial. A card just added marks the cached org before the webhook reaches
	// the server, so `canPay` hides the prompt until the Issue closes.
	const issueSummaryQuery = useIssueSummaryQuery({
		enabled: () => isCloudDeployment && !preview && org != null && hasLicensedPlan(org)
	});
	const cardIssueTypes: components['schemas']['IssueDiscriminants'][] = [
		'MissingPaymentMethod',
		'TrialEndingWithoutPayment'
	];
	let missingCard = $derived(
		!preview &&
			!canPay(org) &&
			(issueSummaryQuery.data?.open ?? []).some((issue) =>
				cardIssueTypes.includes(issue.issue_type)
			)
	);

	let keyTypeOptions = $derived([
		{
			value: 'Online',
			label: common_online(),
			disabled: access.switchBackDate != null,
			tooltip: access.switchBackDate
				? settings_billing_license_onlineLockedUntil({ date: access.switchBackDate })
				: undefined
		},
		{
			value: 'Offline',
			label: common_airGapped(),
			disabled: !access.available,
			popover: airGappedBlocker ? airGappedPopover : undefined
		}
	]);

	// Withheld once lapsed: the banner above already says the licence ended,
	// and a "Valid through" date beside it either sits in the past or reads as
	// a deadline the org can no longer meet.
	let validThrough = $derived(
		!preview && !isLapsed && org?.license_paid_through
			? formatLongDate(org.license_paid_through)
			: null
	);
	let lastCheckIn = $derived(
		org?.license_checkin_at ? formatTimestamp(org.license_checkin_at) : common_never()
	);

	let showRotateConfirm = $state(false);
	let pendingType = $state<LicenseKeyType | null>(null);

	let switchConfirmMessage = $derived.by(() => {
		if (pendingType === 'Online') return settings_billing_license_switchOnlineConfirm();
		if (isTrialing && access.switchesPlan && access.airGappedPlan)
			return `${settings_serverSetup_airGappedSwitchesPlan({ plan: billingPlans.getName(access.airGappedPlan.type) })} ${settings_billing_license_switchAirGappedTrialConfirm()}`;
		if (isTrialing) return settings_billing_license_switchAirGappedTrialConfirm();
		return settings_billing_license_switchAirGappedConfirm();
	});

	async function handleRotate() {
		showRotateConfirm = false;
		try {
			await rotateMutation.mutateAsync();
			pushSuccess(settings_billing_license_rotated());
			trackEvent('license_key_rotated');
		} catch {
			// The API client toasts the error.
		}
	}

	function handleTypeChange(value: string) {
		const next = value as LicenseKeyType;
		if (keySwitch.switching || next === keyType) return;
		pendingType = next;
	}

	// The dialog stays open, its Continue spinning, until the key lands or the switch fails.
	async function handleConfirmSwitch() {
		const target = pendingType;
		if (!target) return;
		// An air-gapped key on a plan without it moves the trial to the plan with it first.
		const plan = target === 'Offline' && access.switchesPlan ? access.airGappedPlan : null;
		if (plan && !(await planSwitch.switchPlan(plan))) {
			pendingType = null;
			return;
		}
		await keySwitch.switchKeyType(target, { source: 'license_tab' });
		pendingType = null;
	}

	function handleAddPaymentMethod() {
		startSetupPayment({ org, source: 'license_tab', trialDaysLeft: getTrialDaysLeft(org) });
	}

	function addCardForAirGapped() {
		startSetupPayment({
			org,
			source: 'license_tab',
			trialDaysLeft: getTrialDaysLeft(org),
			forAirGapped: true
		});
	}

	function openSelfHostedPlans() {
		triggerUpgrade({
			source: 'settings_license_preview',
			surface: 'billing_tab',
			hosting: 'self_hosted',
			reopenSettings: true,
			beforeModal: () => onClose()
		});
	}

	function openCloudPlans() {
		triggerUpgrade({
			source: 'switch_to_cloud_license',
			surface: 'billing_tab',
			hosting: 'cloud',
			reopenSettings: true,
			beforeModal: () => onClose()
		});
	}

	function openPlanPicker() {
		triggerUpgrade({
			source: 'settings_license',
			feature: 'air_gapped_deployment',
			hosting: 'self_hosted',
			surface: 'billing_tab',
			reopenSettings: true,
			beforeModal: () => onClose()
		});
	}

	// Stripe.js is ready before anyone opens the payment dialog from here.
	usePreloadStripe();
</script>

{#snippet airGappedPopover()}
	{#if airGappedBlocker}
		<AirGappedBlockerNotice
			blocker={airGappedBlocker}
			{openInvoiceUrl}
			onChangePlan={openPlanPicker}
			onAddPaymentMethod={addCardForAirGapped}
		/>
	{/if}
{/snippet}

<div class="flex min-h-0 flex-1 flex-col">
	<div class="flex-1 overflow-auto p-6">
		{#if org}
			{#if preview}
				<p class="mb-4 text-sm text-secondary">
					{settings_billing_license_selfHostedPlanRequired()}
					<button type="button" onclick={openSelfHostedPlans} class="text-link hover:underline">
						{settings_billing_license_viewSelfHostedPlans()}
					</button>
				</p>
			{/if}
			<fieldset
				disabled={preview}
				class="m-0 min-w-0 space-y-6 border-0 p-0"
				class:opacity-60={preview}
			>
				<InfoCard title={common_license()}>
					<div class="space-y-4">
						<dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 text-sm">
							{#if !preview}
								<dt class="text-secondary">{common_tier()}</dt>
								<dd class="font-medium text-primary">{billingPlans.getName(planType)}</dd>
							{/if}
							{#if validThrough}
								<!-- During a trial the date is the trial's end, not how long a paid licence runs. -->
								<dt class="text-secondary">
									{isTrialing
										? settings_billing_license_trialEnds()
										: settings_billing_license_validThrough()}
								</dt>
								<dd class="flex flex-wrap items-center gap-3 text-primary">
									<span>{validThrough}</span>
									<!-- Whatever is required to keep that date moving, beside the
									     date itself rather than in a card further down. -->
									{#if openInvoiceUrl}
										<!-- eslint-disable svelte/no-navigation-without-resolve -->
										<a
											href={openInvoiceUrl}
											target="_blank"
											rel="external noopener noreferrer"
											class="text-link hover:underline"
										>
											{settings_billing_payInvoice()}
										</a>
										<!-- eslint-enable svelte/no-navigation-without-resolve -->
									{:else if missingCard}
										<button
											type="button"
											class="text-link hover:underline"
											onclick={handleAddPaymentMethod}
										>
											{billing_addPaymentMethod()}
										</button>
									{/if}
								</dd>
							{/if}
							{#if hasCheckedIn}
								<dt class="text-secondary">{settings_billing_license_lastCheckIn()}</dt>
								<dd class="text-primary">{lastCheckIn}</dd>
							{/if}
						</dl>

						<div class="space-y-3 border-t pt-3" style="border-color: var(--color-border)">
							<div>
								<p class="text-sm text-secondary">{settings_billing_license_keyTypeLabel()}</p>
								<div class="mt-1">
									<SegmentedControl
										options={keyTypeOptions}
										selected={keyType}
										onchange={handleTypeChange}
										size="md"
										disabled={preview ||
											trialPending ||
											keySwitch.switching ||
											planSwitch.switching}
									/>
								</div>
							</div>

							<!-- Why Air-gapped is unavailable lives in its popover. This line is
							     only for an org already holding an air-gapped key: it says what
							     that key locks. -->
							{#if !preview && airGappedCurrentUntil}
								<p class="text-sm text-secondary">
									{settings_billing_license_airGappedCurrentUntil({
										date: formatLongDate(airGappedCurrentUntil)
									})}
								</p>
							{/if}

							<!-- The key reaches a server only through the setup's install command, which
							     carries it. The preview shows the same button, disabled. -->
							{#if currentKey || preview}
								<div class="flex flex-wrap items-center gap-2">
									<button
										type="button"
										class="btn-primary"
										onclick={() => openModal('server-setup', { source: 'license_tab' })}
										disabled={!currentKey}
									>
										{keyType === 'Offline'
											? settings_billing_license_setUpAirGappedServer()
											: settings_billing_license_setUpOnlineServer()}
									</button>
									{#if hasCheckedIn}
										<button
											type="button"
											class="btn-secondary flex items-center gap-2"
											onclick={() => (showRotateConfirm = true)}
											disabled={!currentKey || rotateMutation.isPending}
										>
											<RefreshCw class="h-4 w-4" />
											{apiKeys_rotateKey()}
										</button>
									{/if}
								</div>
							{:else if trialPending}
								<!-- The server setup starts the trial, and says so before it does. -->
								<p class="text-sm text-secondary">
									{settings_billing_license_trialStartsAtSetup({ days: trialDays })}
								</p>
								<button
									type="button"
									class="btn-primary"
									onclick={() => openModal('server-setup', { source: 'license_tab' })}
								>
									{settings_billing_license_setUpServer()}
								</button>
							{:else if trialUsed}
								<InlineDanger title={settings_serverSetup_trialUsed()} />
							{/if}
						</div>
					</div>
				</InfoCard>

				<!-- Only an online key checks in, so only an online key has servers to list,
				     and none can until there is a key. The preview keeps it, like the install hint. -->
				{#if keyType === 'Online' && (currentKey || preview)}
					<LicenseInstancesCard enabled={hasLicensedPlan(org)} />
				{/if}
			</fieldset>
			{#if !preview}
				<button type="button" class="text-sm text-link hover:underline" onclick={openCloudPlans}>
					{settings_billing_license_useCloudInstead()}
				</button>
			{/if}
		{/if}
	</div>
</div>

<ConfirmationDialog
	isOpen={showRotateConfirm}
	title={settings_billing_license_rotateTitle()}
	message={settings_billing_license_rotateConfirm()}
	confirmLabel={apiKeys_rotateKey()}
	variant="danger"
	onConfirm={handleRotate}
	onCancel={() => (showRotateConfirm = false)}
	onClose={() => (showRotateConfirm = false)}
/>

<ConfirmationDialog
	isOpen={pendingType != null && switchConfirmMessage !== ''}
	title={settings_billing_license_switchTitle()}
	message={switchConfirmMessage}
	confirmLabel={common_continue()}
	variant="info"
	busy={keySwitch.switching || planSwitch.switching}
	onConfirm={handleConfirmSwitch}
	onCancel={() => (pendingType = null)}
	onClose={() => (pendingType = null)}
/>

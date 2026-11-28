<script lang="ts">
	import { usePreloadStripe } from '#lib/features/billing/stripe.svelte.ts';
	import { Copy, RefreshCw } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import DocsHint from '#lib/shared/components/feedback/DocsHint.svelte';
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import LicenseInstancesCard from './LicenseInstancesCard.svelte';
	import {
		useCreateLicenseKeyMutation,
		useCurrentLicenseKeyQuery,
		useEndTrialMutation,
		useInvoiceBillingStatusQuery,
		useRotateLicenseKeyMutation
	} from '#lib/features/billing/queries.ts';
	import { priceToCharge } from '#lib/features/billing/pricing.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { hasLicensedPlan, isPlanLapsed } from '#lib/features/organizations/types.ts';
	import type { Organization } from '#lib/features/organizations/types.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { canPay, getTrialDaysLeft, isMissingPaymentMethod } from '#lib/shared/utils/trial.ts';
	import { pushError, pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { copyText } from '#lib/shared/utils/clipboard.ts';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import { formatLongDate, formatTimestamp } from '#lib/shared/utils/formatting.ts';
	import { startSetupPayment } from '#lib/shared/billing/setup-payment.ts';
	import { waitForOrgUpdate } from '#lib/shared/billing/wait-for-org-update.ts';
	import type { components } from '#lib/api/schema';
	import {
		apiKeys_rotateKey,
		billing_addPaymentMethod,
		billing_requestAccepted,
		common_airGapped,
		common_continue,
		common_copied,
		common_copy,
		common_failedToCopy,
		common_license,
		common_never,
		common_online,
		common_tier,
		settings_billing_changePlan,
		settings_billing_license_airGappedCurrentUntil,
		settings_billing_license_airGappedNeedsCard,
		settings_billing_license_airGappedOpenInvoice,
		settings_billing_license_airGappedPastDue,
		settings_billing_license_installHint,
		settings_billing_license_installLinkText,
		settings_billing_license_keyLabel,
		settings_billing_license_keyTypeChanged,
		settings_billing_license_keyTypeLabel,
		settings_billing_license_lastCheckIn,
		settings_billing_license_offlineKeyUpsell,
		settings_billing_license_onlineLockedUntil,
		settings_billing_license_trialEnds,
		settings_billing_license_validThrough,
		settings_billing_license_viewSelfHostedPlans,
		settings_billing_license_paymentDeclined,
		settings_billing_license_rotateConfirm,
		settings_billing_license_rotateTitle,
		settings_billing_license_rotated,
		settings_billing_license_selfHostedPlanRequired,
		settings_billing_license_setUpServer,
		settings_billing_license_switchAirGappedConfirm,
		settings_billing_license_switchConfirm,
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

	const createKeyMutation = useCreateLicenseKeyMutation();
	const rotateMutation = useRotateLicenseKeyMutation();
	const endTrialMutation = useEndTrialMutation();

	// Wait for the real org to carry the plan: minting before the checkout webhook
	// lands returns 403 NotLicensed. The tab opens on a provisional signal from the
	// plan picker, so this can be false for the first second or two.
	const keyQuery = useCurrentLicenseKeyQuery(() => org != null && hasLicensedPlan(org));
	// A disabled query keeps its last data, and AppShell drops it only after this
	// renders, so a key left over from a license plan is never read off a cloud plan.
	let keyData = $derived(org != null && hasLicensedPlan(org) ? keyQuery.data : undefined);
	let currentKey = $derived(keyData?.key ?? null);
	let keyType = $derived<LicenseKeyType>(keyData?.key_type ?? 'Online');
	// An org on a cloud plan sees the tab as a preview of what a self-hosted plan
	// gives it: the same controls, disabled, with a placeholder key.
	let preview = $derived(org != null && !hasLicensedPlan(org) && !licensedPlanPending);
	let maskedKey = $derived(
		currentKey ? `${currentKey.slice(0, 8)}${'•'.repeat(32)}` : preview ? '•'.repeat(40) : ''
	);
	// Until a server has used the key there is nothing to rotate it away from, and
	// "Last check-in: Never" says nothing the empty server list doesn't.
	let hasCheckedIn = $derived(org?.license_checkin_at != null);

	let planType = $derived(org?.plan?.type ?? null);
	let airGappedIncluded = $derived(
		billingPlans.getMetadata(planType).features?.air_gapped_deployment === true
	);
	// Either way to pay: an air-gapped key needs a paid subscription, and a
	// buyer paying against a purchase order gets there without a card.
	let hasCard = $derived(canPay(org));
	let isTrialing = $derived(org?.plan_status === 'trialing');
	let isPastDue = $derived(org?.plan_status === 'past_due');
	// A lapsed org is told its plan ended and its key has stopped by
	// PlanLapsedBanner, which renders in this modal's frame. No date is quoted on
	// the card: after a write-off it is in the past, and after an ordinary lapse
	// it is a deadline the org can no longer act on.
	let isLapsed = $derived(!preview && org != null && isPlanLapsed(org));
	// The server also refuses an air-gapped mint until the subscription is out of
	// trial, but choosing the option during a trial is what ends the trial. A card
	// on file is the one thing the user has to do first.
	//
	// A declined card stays attached, so `hasCard` on its own keeps the option
	// live for an org whose payment just failed. The server would then refuse the
	// mint after the switch had already retired their online key.
	//
	// An open invoice is the same story ahead of time: the server caps an
	// air-gapped key at what has been paid for, so while one is outstanding
	// there is nothing left to mint.
	const invoiceBillingQuery = useInvoiceBillingStatusQuery(
		() => isCloudDeployment && org != null && hasLicensedPlan(org)
	);
	let hasOpenInvoice = $derived(invoiceBillingQuery.data?.open_invoice != null);
	let openInvoiceUrl = $derived(invoiceBillingQuery.data?.open_invoice?.hosted_invoice_url ?? null);
	let airGappedAvailable = $derived(airGappedIncluded && hasCard && !isPastDue && !hasOpenInvoice);
	// The date an air-gapped key stays current until, which is also the date both
	// locks lift: the plan change and the switch back to an online key. Read from
	// the org rather than recomputed, so this line cannot disagree with the
	// server's refusal.
	let airGappedCurrentUntil = $derived(org?.air_gapped_key_current_until ?? null);
	let missingCard = $derived(isMissingPaymentMethod(org, isCloudDeployment));
	let chargeAmount = $derived(priceToCharge(org));

	// An air-gapped key carries its expiry, so an org running one stays on it until
	// the period it has paid for is over. The server enforces the refusal; the
	// disabled option says so before the click.
	let switchBackDate = $derived(
		keyType === 'Offline' &&
			org?.license_paid_through != null &&
			Date.now() < Date.parse(org.license_paid_through)
			? formatLongDate(org.license_paid_through)
			: null
	);

	// Why Air-gapped can't be picked, in the order the server would refuse it.
	// Shown in a popover on the option itself, with the action that unlocks it.
	// Nothing when the org already holds an air-gapped key: the line under the
	// selector says what that key locks instead.
	let airGappedBlocker = $derived.by((): 'plan' | 'payment' | 'pastDue' | 'openInvoice' | null => {
		if (preview || airGappedCurrentUntil) return null;
		if (!airGappedIncluded) return 'plan';
		if (!hasCard) return 'payment';
		if (isPastDue) return 'pastDue';
		if (hasOpenInvoice) return 'openInvoice';
		return null;
	});

	let keyTypeOptions = $derived([
		{
			value: 'Online',
			label: common_online(),
			disabled: switchBackDate != null,
			tooltip: switchBackDate
				? settings_billing_license_onlineLockedUntil({ date: switchBackDate })
				: undefined
		},
		{
			value: 'Offline',
			label: common_airGapped(),
			disabled: !airGappedAvailable,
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
	let switching = $state(false);

	let switchConfirmMessage = $derived.by(() => {
		if (pendingType === 'Online') return settings_billing_license_switchOnlineConfirm();
		if (isTrialing && chargeAmount != null) {
			return settings_billing_license_switchConfirm({ amount: chargeAmount });
		}
		return settings_billing_license_switchAirGappedConfirm();
	});

	async function copyKey(key: string, type: LicenseKeyType) {
		try {
			await copyText(key);
			pushSuccess(common_copied());
			// An air-gapped key never calls home, so a copy for the current
			// paid-through date is the only sign its renewal reached the server.
			trackEvent('license_key_copied', {
				key_type: type,
				license_paid_through: org?.license_paid_through ?? null
			});
		} catch (error) {
			pushWarning(common_failedToCopy({ error: String(error) }));
		}
	}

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
		if (switching || next === keyType) return;
		pendingType = next;
	}

	/** The invoice for the first cycle has been paid, past whatever the trial covered. */
	function paidPastTrial(o: Organization): boolean {
		if (!o.license_paid_through) return false;
		if (!o.trial_end_date) return true;
		return new Date(o.license_paid_through).getTime() > new Date(o.trial_end_date).getTime();
	}

	async function handleConfirmSwitch() {
		const target = pendingType;
		pendingType = null;
		if (!target) return;
		switching = true;
		try {
			if (target === 'Offline' && isTrialing) {
				// The server refuses an air-gapped key until the subscription is paid, so
				// charge first and let the webhooks land before asking for the key.
				await endTrialMutation.mutateAsync();
				// Both outcomes end the wait. A decline advances neither paid-through
				// nor the status to active, so waiting only on success burns every
				// attempt and then reports the opposite of what happened.
				//
				// The flag rides on an object because a plain boolean would be
				// narrowed to its initial value: the assignment happens inside the
				// predicate, where TypeScript cannot see it.
				const outcome = { declined: false };
				const settled = await waitForOrgUpdate(
					(o) => {
						if (o.plan_status === 'past_due') {
							outcome.declined = true;
							return true;
						}
						return o.plan_status === 'active' && paidPastTrial(o);
					},
					{ intervalMs: 500 }
				);
				// Neither outcome landed inside the window. The charge may still go
				// through, so this cannot claim it either way.
				if (!settled) {
					pushWarning(billing_requestAccepted());
					return;
				}
				// Leave the key type alone. The switch retires the key they are
				// running, and nothing has been paid for the one they asked for.
				if (outcome.declined) {
					pushError(settings_billing_license_paymentDeclined());
					return;
				}
			}
			await createKeyMutation.mutateAsync(target);
			pushSuccess(settings_billing_license_keyTypeChanged());
			trackEvent('license_key_type_changed', { key_type: target });
		} catch {
			// The API client toasts the failure.
		} finally {
			switching = false;
		}
	}

	function handleAddPaymentMethod() {
		startSetupPayment({ org, source: 'license_tab', trialDaysLeft: getTrialDaysLeft(org) });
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

	function openPlanPicker() {
		triggerUpgrade({
			source: 'settings_license',
			surface: 'billing_tab',
			reopenSettings: true,
			beforeModal: () => onClose()
		});
	}

	// Stripe.js is ready before anyone opens the payment dialog from here.
	usePreloadStripe();
</script>

{#snippet airGappedPopover()}
	<div class="space-y-2 px-3 py-2 text-xs text-secondary">
		{#if airGappedBlocker === 'plan'}
			<p>{settings_billing_license_offlineKeyUpsell()}</p>
			<button type="button" class="text-link hover:underline" onclick={openPlanPicker}>
				{settings_billing_changePlan()}
			</button>
		{:else if airGappedBlocker === 'payment'}
			<p>{settings_billing_license_airGappedNeedsCard()}</p>
			<button type="button" class="text-link hover:underline" onclick={handleAddPaymentMethod}>
				{billing_addPaymentMethod()}
			</button>
		{:else if airGappedBlocker === 'pastDue'}
			<p>{settings_billing_license_airGappedPastDue()}</p>
		{:else if airGappedBlocker === 'openInvoice'}
			<p>{settings_billing_license_airGappedOpenInvoice()}</p>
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
			{/if}
		{/if}
	</div>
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
										disabled={preview || switching || createKeyMutation.isPending}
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

							<div>
								<label class="text-sm text-secondary" for="license-key">
									{settings_billing_license_keyLabel()}
								</label>
								<div class="mt-1 flex flex-wrap items-center gap-2">
									<input
										id="license-key"
										class="input-field min-w-0 flex-1 basis-full font-mono text-sm sm:min-w-[16rem] sm:basis-0"
										value={maskedKey}
										readonly
									/>
									<button
										type="button"
										class="btn-primary flex items-center gap-2"
										onclick={() => currentKey && copyKey(currentKey, keyType)}
										disabled={!currentKey}
									>
										<Copy class="h-4 w-4" />
										{common_copy()}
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
								<!-- What to do with the key, once there is one. The preview keeps it as
								     part of showing what a self-hosted plan gives. -->
								{#if currentKey || preview}
									<DocsHint
										class="mt-2"
										text={settings_billing_license_installHint()}
										href="https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial"
										linkText={settings_billing_license_installLinkText()}
										disabled={preview}
									/>
								{/if}
								<!-- Online keys only: the setup waits for a check-in, and an air-gapped key
								     never makes one. -->
								{#if currentKey && keyType === 'Online' && !hasCheckedIn}
									<button
										type="button"
										class="btn-primary mt-3"
										onclick={() => openModal('server-setup')}
									>
										{settings_billing_license_setUpServer()}
									</button>
								{/if}
							</div>
						</div>
					</div>
				</InfoCard>

				<!-- Only an online key checks in, so only an online key has servers to list,
				     and none can until there is a key. The preview keeps it, like the install hint. -->
				{#if keyType === 'Online' && (currentKey || preview)}
					<LicenseInstancesCard enabled={hasLicensedPlan(org)} />
				{/if}
			</fieldset>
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
	onConfirm={handleConfirmSwitch}
	onCancel={() => (pendingType = null)}
	onClose={() => (pendingType = null)}
/>

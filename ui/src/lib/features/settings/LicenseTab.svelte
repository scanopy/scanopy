<script lang="ts">
	import { usePreloadStripe } from '#lib/features/billing/stripe.svelte.ts';
	import { RefreshCw } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import LicenseInstancesCard from './LicenseInstancesCard.svelte';
	import {
		useCurrentLicenseKeyQuery,
		useLicenseInstancesQuery,
		useRotateLicenseKeyMutation,
		useWrittenOffInvoice
	} from '#lib/features/billing/queries.ts';
	import { useKeyTypeAccess } from './license-key-type.svelte.ts';
	import {
		nonProductionSlotTaken,
		productionSlotTaken
	} from './ServerSetupModal/server-setup-plans.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { useCan } from '#lib/features/auth/access.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import {
		hasLicensedPlan,
		isLicenseTrialPending,
		isPlanLapsed
	} from '#lib/features/organizations/types.ts';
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
		billing_lapsedBannerAskOwner,
		billing_lapsedBannerCta,
		settings_billing_license_lapsedChoosePlan,
		settings_billing_license_lapsedPayToRestore,
		billing_addPaymentMethod,
		common_license,
		common_never,
		common_tier,
		settings_billing_license_airGappedCurrentUntil,
		settings_billing_license_lastCheckIn,
		settings_billing_license_trialEnds,
		settings_billing_license_validThrough,
		settings_billing_license_viewSelfHostedPlans,
		settings_billing_license_rotateConfirm,
		settings_billing_license_rotateTitle,
		settings_billing_license_rotated,
		settings_billing_license_rotatedKeyHelp,
		settings_billing_license_selfHostedPlanRequired,
		settings_billing_license_addServer,
		settings_billing_license_allServerSlotsTaken,
		settings_billing_license_setUpAirGappedServer,
		settings_billing_license_setUpOnlineServer,
		settings_billing_license_setUpServer,
		settings_billing_license_useCloudInstead,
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

	// Wait for the real org to carry the plan: reading before the checkout webhook lands returns
	// 403 NotLicensed. The tab opens on a provisional signal from the plan picker, so this can be
	// false for the first second or two. Reading issues no key and starts no trial: server setup
	// does both, and says so first.
	let trialPending = $derived(isLicenseTrialPending(org, isCloudDeployment));
	const keyQuery = useCurrentLicenseKeyQuery(() => org != null && hasLicensedPlan(org));
	// A disabled query keeps its last data, and AppShell drops it only after this
	// renders, so a key left over from a license plan is never read off a cloud plan.
	let keyData = $derived(org != null && hasLicensedPlan(org) ? keyQuery.data : undefined);
	// The org has no key yet (`null`), so the tab offers server setup, which issues one.
	let noKey = $derived(keyData === null);
	let currentKey = $derived(keyData?.key ?? null);
	let keyType = $derived<LicenseKeyType>(keyData?.key_type ?? 'Online');
	// An org on a cloud plan sees the tab as a preview of what a self-hosted plan
	// gives it: the same controls, disabled.
	let preview = $derived(org != null && !hasLicensedPlan(org) && !licensedPlanPending);
	// Until a server has used the key there is nothing to rotate it away from, and
	// "Last check-in: Never" says nothing the empty server list doesn't.
	let hasCheckedIn = $derived(org?.license_checkin_at != null);
	// Every slot on an online key is held, so a new server would be refused at its first check-in.
	// The Servers card shares this query and is where a slot is freed.
	const instancesQuery = useLicenseInstancesQuery(
		() => org != null && hasLicensedPlan(org) && hasCheckedIn
	);
	let allServersTaken = $derived(
		keyType === 'Online' &&
			productionSlotTaken(instancesQuery.data?.usage) &&
			nonProductionSlotTaken(instancesQuery.data?.usage)
	);

	let planType = $derived(org?.plan?.type ?? null);
	const access = useKeyTypeAccess(
		() => org,
		() => keyType,
		() => preview
	);
	let isTrialing = $derived(access.isTrialing);
	let openInvoiceUrl = $derived(access.openInvoiceUrl);
	let airGappedCurrentUntil = $derived(access.currentUntil);
	// A lapsed org is told its plan ended and its key has stopped by
	// PlanLapsedBanner, which renders in this modal's frame. No date is quoted on
	// the card: after a write-off it is in the past, and after an ordinary lapse
	// it is a deadline the org can no longer act on.
	let isLapsed = $derived(!preview && org != null && isPlanLapsed(org));
	// What brings a lapsed key back: paying the written-off invoice, or choosing a plan. Only an
	// owner can do either.
	const can = useCan();
	let isOwner = $derived(can('Billing', 'Write'));
	const writtenOffInvoice = useWrittenOffInvoice();
	let writtenOffInvoiceUrl = $derived(writtenOffInvoice.current?.hosted_invoice_url ?? null);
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
	// Set once a rotation lands, so the new key, which the rotation puts in the key query, shows
	// below the button to copy.
	let showRotatedKey = $state(false);
	async function handleRotate() {
		showRotateConfirm = false;
		try {
			await rotateMutation.mutateAsync();
			showRotatedKey = true;
			pushSuccess(settings_billing_license_rotated());
			trackEvent('license_key_rotated');
		} catch {
			// The API client toasts the error.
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

	function openPlansAfterLapse() {
		triggerUpgrade({
			source: 'license_tab_lapsed',
			surface: 'billing_tab',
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

	// Stripe.js is ready before anyone opens the payment dialog from here.
	usePreloadStripe();
</script>

<!-- Until a server checks in, the org can still move to Scanopy Cloud instead of running one. -->
{#snippet useCloudButton()}
	<button type="button" class="btn-secondary" onclick={openCloudPlans}>
		{settings_billing_license_useCloudInstead()}
	</button>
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
							     carries it. The preview shows the same button, disabled. A lapsed
							     plan's key has stopped, so there is nothing to install or rotate:
							     the lapse banner says why and opens the plans. -->
							{#if (currentKey || preview) && !isLapsed}
								<div class="flex flex-wrap items-center gap-2">
									<!-- A disabled button fires no pointer events, so the tooltip sits on a wrapper. -->
									<span
										use:tooltip
										data-tooltip={allServersTaken
											? settings_billing_license_allServerSlotsTaken()
											: null}
									>
										<button
											type="button"
											class="btn-primary"
											onclick={() => openModal('server-setup', { source: 'license_tab' })}
											disabled={!currentKey || allServersTaken}
										>
											<!-- An online key that has checked in already runs a server: this one is another. -->
											{keyType === 'Offline'
												? settings_billing_license_setUpAirGappedServer()
												: hasCheckedIn
													? settings_billing_license_addServer()
													: settings_billing_license_setUpOnlineServer()}
										</button>
									</span>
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
									{:else if !preview}
										{@render useCloudButton()}
									{/if}
								</div>
								{#if showRotatedKey && currentKey}
									<div class="space-y-1">
										<CopyableValue value={currentKey} />
										<p class="text-xs text-tertiary">
											{settings_billing_license_rotatedKeyHelp()}
										</p>
									</div>
								{/if}
							{:else if isLapsed}
								<!-- The banner says why the key stopped; this is what starts it again. -->
								{#if !isOwner}
									<p class="text-sm text-secondary">{billing_lapsedBannerAskOwner()}</p>
								{:else if writtenOffInvoiceUrl}
									<p class="text-sm text-secondary">
										{settings_billing_license_lapsedPayToRestore()}
									</p>
									<!-- eslint-disable svelte/no-navigation-without-resolve -->
									<a
										href={writtenOffInvoiceUrl}
										target="_blank"
										rel="external noopener noreferrer"
										class="btn-primary inline-flex"
									>
										{settings_billing_payInvoice()}
									</a>
									<!-- eslint-enable svelte/no-navigation-without-resolve -->
								{:else}
									<p class="text-sm text-secondary">
										{settings_billing_license_lapsedChoosePlan()}
									</p>
									<button type="button" class="btn-primary" onclick={openPlansAfterLapse}>
										{billing_lapsedBannerCta()}
									</button>
								{/if}
							{:else if trialPending || noKey}
								<!-- The server setup issues the first key, and starts the trial when it has not started,
								     saying so before it does. -->
								<div class="flex flex-wrap items-center gap-2">
									<button
										type="button"
										class="btn-primary"
										onclick={() => openModal('server-setup', { source: 'license_tab' })}
									>
										{settings_billing_license_setUpServer()}
									</button>
									{@render useCloudButton()}
								</div>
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

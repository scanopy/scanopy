<script lang="ts">
	import { untrack } from 'svelte';
	import { usePreloadStripe } from '#lib/features/billing/stripe.svelte.ts';
	import BillingPlanForm from '#lib/features/billing/BillingPlanForm.svelte';
	import RenewalConfirmModal from '#lib/features/billing/RenewalConfirmModal.svelte';
	import {
		linkedPlan,
		planMoveWarning,
		renewalSummary,
		type RenewalSummary
	} from '#lib/features/billing/renewal.ts';
	import type { BillingPlan, PlanPickerHosting } from '#lib/features/billing/types.ts';
	import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
	import { planPickerHelpers } from '#lib/features/billing/plan-features.ts';
	import { fetchTermUnpaid, useCheckoutMutation } from '#lib/features/billing/queries.ts';
	import { onboardingStore } from '#lib/features/auth/stores/onboarding.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { redacted, trackEvent } from '#lib/shared/utils/analytics.ts';
	import { waitForOrgUpdate } from '#lib/shared/billing/wait-for-org-update.ts';
	import type { PaymentFormSource } from '#lib/shared/billing/setup-payment.ts';
	import {
		isPlanLapsed,
		isBillingPlanActive,
		type Organization
	} from '#lib/features/organizations/types.ts';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import { isLicenseSigningAvailable, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { modalState } from '#lib/shared/stores/modal-registry.ts';
	import { billingOverModal, openBillingModal } from '#lib/features/billing/stores.ts';
	import {
		canPay,
		isInTrial,
		isReturningCustomer as isReturningCustomerOrg
	} from '#lib/shared/utils/trial.ts';

	let {
		isOpen = false,
		dismissible = true,
		onClose,
		name = undefined
	}: {
		isOpen?: boolean;
		dismissible?: boolean;
		/** Receives the plan the user just picked, so the caller can react to it without
		 *  waiting for the organization query to catch up. Undefined on a plain dismiss. */
		onClose: (selectedPlan?: BillingPlan) => void;
		name?: string;
	} = $props();

	const {
		billingPlanHelpers,
		featureHelpers,
		productAreaHelpers,
		integrationHelpers,
		limitHelpers
	} = planPickerHelpers;

	const plansData = purchasablePlans;

	// TanStack Query for organization
	const organizationQuery = useOrganizationQuery();
	let organization = $derived(organizationQuery.data);

	const configQuery = useConfigQuery();
	let signingAvailable = $derived(
		configQuery.data != null && isLicenseSigningAvailable(configQuery.data)
	);
	// A server with no signing key cannot mint a license, so its self-hosted tiers
	// are unbuyable. Dropping them empties the Self-Hosted tab, which is why the
	// hosting toggle goes with them.
	let pickablePlans = $derived(
		signingAvailable
			? plansData
			: plansData.filter((p) => billingPlanHelpers.getMetadata(p.type)?.license_plan == null)
	);

	// A trial with a cancellation scheduled still runs, and a switch keeps it.
	let isCurrentlyTrialing = $derived(isInTrial(organization));

	// Only orgs that have never had a paid subscription or a trial see trial offers.
	let isReturningCustomer = $derived(isReturningCustomerOrg(organization));
	// The plan the org holds, unless no subscription ever started on it: then
	// its card offers the trial instead of saying "Your current plan". Free has
	// no subscription and is still the current plan.
	let currentPlanType = $derived(
		organization == null ||
			(organization.plan_status == null &&
				billingPlanHelpers.getMetadata(organization.plan.type)?.is_stripe_managed === true)
			? null
			: organization.plan.type
	);

	// Mutations
	const checkoutMutation = useCheckoutMutation();

	function pickerTab(hosting: string | undefined): PlanPickerHosting | null {
		return hosting === 'SelfHosted' ? 'self_hosted' : hosting === 'Cloud' ? 'cloud' : null;
	}

	// An org on a Stripe-managed plan (live or lapsed) opens on that plan's
	// hosting. A lapsed org keeps its plan, so a licensed one lands on
	// Self-Hosted from that alone. Otherwise the tab requested at signup
	// (`?hosting=self_hosted`), else Cloud.
	let planHosting = $derived.by((): PlanPickerHosting | null => {
		const meta = billingPlanHelpers.getMetadata(organization?.plan?.type ?? null);
		if (meta?.is_stripe_managed !== true) return null;
		return pickerTab(meta.hosting);
	});
	// A linked plan opens on its own tab, so Cancel on its confirm step leaves it in view.
	let linkedPlanType = $derived($modalState.name === name ? $modalState.prefill?.plan : undefined);
	let linkedHosting = $derived(
		linkedPlanType ? pickerTab(billingPlanHelpers.getMetadata(linkedPlanType)?.hosting) : null
	);
	// An opener can ask for a tab (Settings → License asks for Cloud), which wins
	// over the current plan's.
	let requestedHosting = $derived(
		(($billingOverModal?.modal === 'billing-plan'
			? $billingOverModal.entityData?.hosting
			: $modalState.name === name
				? $modalState.entityData?.hosting
				: undefined) as PlanPickerHosting | undefined) ?? linkedHosting
	);
	let initialHosting = $derived<PlanPickerHosting>(
		!signingAvailable
			? 'cloud'
			: (requestedHosting ?? planHosting ?? $onboardingStore.hosting ?? 'cloud')
	);

	// A paid plan picked with no payment dialog to follow: the renewal terms, shown before
	// "Confirm" buys it. Worked out once, when the step opens: the purchase updates the org, and
	// the terms on screen stay the ones that were confirmed.
	let confirming = $state<{ summary: RenewalSummary; warning: string | null } | null>(null);
	// Reopened, the picker starts on the plans again.
	$effect(() => {
		if (!isOpen) confirming = null;
	});

	async function handlePlanSelect(plan: BillingPlan) {
		// The cards are disabled until the org is there.
		if (organization == null) return;
		// Every paid plan is bought in the app. The payment-method dialog collects the card
		// first (and offers invoice billing on self-hosted plans) unless the plan starts with
		// no card: a license trial the org can still take. A cloud trial converts on the
		// card, so it needs one first, whether it starts here or an org already trialing
		// switches onto a cloud plan; the switch keeps the trial running.
		const cloudPlan = billingPlanHelpers.getMetadata(plan.type)?.license_plan == null;
		const needsCardFirst = isCurrentlyTrialing
			? cloudPlan
			: isReturningCustomer || plan.trial_days === 0 || cloudPlan;
		if (plan.base_cents > 0 && needsCardFirst && !canPay(organization)) {
			// Closed without the plan: nothing is bought yet, so the page must not lock
			// onto Settings over the dialog. The lock follows the webhook.
			onClose();
			openBillingModal('payment-method', {
				plan,
				source: 'plan_picker' satisfies PaymentFormSource
			});
			return;
		}

		// A paid plan is bought from the confirm step, which shows what renews. Free commits no
		// charge and is applied at once.
		if (plan.base_cents > 0) await openConfirmStep(plan, organization);
		else await buyPlan(plan);
	}

	async function openConfirmStep(plan: BillingPlan, org: Organization) {
		let termUnpaid: boolean | null;
		try {
			termUnpaid = await fetchTermUnpaid(org);
		} catch {
			// The API client toasts the failure. No confirm step: its terms could be wrong.
			return;
		}
		// Closed while the invoice was being read.
		if (!isOpen) return;
		confirming = {
			summary: renewalSummary(plan, org, { payment: 'method_on_file', termUnpaid }),
			warning: planMoveWarning(org, plan)
		};
	}

	/** Buys `plan` with the payment method on file. A failure leaves the confirm step open to try
	 *  again. */
	async function buyPlan(plan: BillingPlan) {
		// Poll until the selected plan lands, not just any active plan: a switch between
		// two active plans (e.g. self-hosted ↔ cloud) would otherwise stop on the old one.
		const planApplied = (org: Parameters<typeof isBillingPlanActive>[0]) =>
			isBillingPlanActive(org) && org.plan?.type === plan.type;
		try {
			const metadata = billingPlanHelpers.getMetadata(plan.type);
			// The recommendation on the tab this plan's card sits on.
			const recommendations = organization?.plan_recommendation;
			const recommendedPlan =
				(metadata?.hosting === 'SelfHosted'
					? recommendations?.self_hosted?.plan
					: recommendations?.cloud?.plan) ?? null;
			trackEvent('plan_selected', {
				plan: plan.type,
				is_commercial: metadata?.is_commercial ?? false,
				recommended_plan: recommendedPlan === null ? null : redacted(recommendedPlan),
				followed_recommendation: recommendedPlan === plan.type
			});

			await checkoutMutation.mutateAsync(plan);
			confirming = null;
			// The signup's hosting choice has opened the picker on its tab; from here
			// the org's own plan does that.
			onboardingStore.clearHosting();
			onClose(plan);
			// The plan lands through the subscription webhook, so a single refetch races it
			// and reads stale state (e.g. plan_status still null, so the Billing tab offers no
			// card until a reload). Poll until the org reflects the plan. Closing first is
			// safe: onClose sets planJustActivated, suppressing reopen. 500 ms steps: the
			// Settings modal opens on the picked plan's intent flag and clears it when the
			// org confirms, so the poll is what ends the provisional state. The default
			// 2000 ms leaves it standing too long.
			void waitForOrgUpdate(planApplied, { intervalMs: 500 });
		} catch {
			// The mutation toasts the failure.
		}
	}

	// A link can name the plan (`?modal=billing-plan&plan=…`), as an AI agent's server setup does. The
	// picker then goes straight to that plan's confirm step, or to the card it needs first. Once per
	// open, so Cancel leaves the plans on screen.
	let linkedPlanOpened = $state(false);
	$effect(() => {
		if (!isOpen) {
			linkedPlanOpened = false;
			return;
		}
		if (!linkedPlanType || linkedPlanOpened || organization == null || configQuery.data == null)
			return;
		linkedPlanOpened = true;
		const plan = linkedPlan(pickablePlans, linkedPlanType, organization, currentPlanType);
		if (plan) untrack(() => void handlePlanSelect(plan));
	});

	// Stripe.js is ready before anyone opens the payment dialog from here.
	usePreloadStripe(() => isOpen);
</script>

<!-- The plan picker shows no banners of any kind. -->
<GenericModal
	{isOpen}
	title=""
	{name}
	noBanners
	onClose={dismissible ? () => onClose() : null}
	size="max"
	preventCloseOnClickOutside={!dismissible}
	showCloseButton={false}
	floatingCloseButton={dismissible}
	borderless={true}
	compactPadding={true}
>
	<div class="flex min-h-0 flex-1 flex-col">
		<BillingPlanForm
			plans={billingPlanHelpers.getMetadata(organization?.plan?.type ?? null)?.is_free
				? pickablePlans
				: pickablePlans.filter((p) => billingPlanHelpers.getMetadata(p.type)?.is_free !== true)}
			{billingPlanHelpers}
			{featureHelpers}
			{productAreaHelpers}
			{integrationHelpers}
			{limitHelpers}
			showHosting={signingAvailable}
			{initialHosting}
			onPlanSelect={handlePlanSelect}
			isOrgLoaded={organization != null}
			{isReturningCustomer}
			{isCurrentlyTrialing}
			{currentPlanType}
			currentPlanLapsed={organization != null && isPlanLapsed(organization)}
			airGappedLockedUntil={organization?.air_gapped_key_current_until ?? null}
			recommendation={organization?.plan_recommendation ?? null}
		/>
	</div>
</GenericModal>

<!-- Stacked over the picker: what renews, confirmed before the plan is bought. -->
<RenewalConfirmModal
	summary={confirming?.summary ?? null}
	warning={confirming?.warning}
	listsFeatures={false}
	busy={checkoutMutation.isPending}
	onConfirm={() => confirming && buyPlan(confirming.summary.plan)}
	onClose={() => (confirming = null)}
/>

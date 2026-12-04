import type { components } from '#lib/api/schema';
import {
	useCheckoutMutation,
	useCreateLicenseKeyMutation,
	useInvoiceBillingStatusQuery
} from '#lib/features/billing/queries.ts';
import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
import type { BillingPlan } from '#lib/features/billing/types.ts';
import { waitForOrgUpdate } from '#lib/shared/billing/wait-for-org-update.ts';
import { hasLicensedPlan, type Organization } from '#lib/features/organizations/types.ts';
import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
import { pushSuccess } from '#lib/shared/stores/feedback.ts';
import { billingPlans } from '#lib/shared/stores/metadata.ts';
import { trackEvent } from '#lib/shared/utils/analytics.ts';
import { formatLongDate } from '#lib/shared/utils/formatting.ts';
import { canPay } from '#lib/shared/utils/trial.ts';
import { settings_billing_license_keyTypeChanged } from '#lib/paraglide/messages.js';

export type LicenseKeyType = components['schemas']['LicenseKeyType'];

/** Why an air-gapped key can't be chosen, in the order the server would refuse it. */
export type AirGappedBlocker = 'plan' | 'payment' | 'pastDue' | 'openInvoice';

/**
 * What the org may do with its key type: whether an air-gapped key is open to it and, if not,
 * why, and how long an air-gapped key it holds keeps it from switching back. Settings > License
 * and the server setup's deployment choice both read it, so the two can't disagree.
 */
export function useKeyTypeAccess(
	getOrg: () => Organization | undefined,
	getKeyType: () => LicenseKeyType,
	getPreview: () => boolean = () => false
) {
	const configQuery = useConfigQuery();
	const isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	const org = $derived(getOrg());

	const airGappedIncluded = $derived(
		billingPlans.getMetadata(org?.plan?.type ?? null).features?.air_gapped_deployment === true
	);
	// Either way to pay: an air-gapped key needs a paid subscription, and a buyer paying against a
	// purchase order gets there without a card.
	const hasCard = $derived(canPay(org));
	const isTrialing = $derived(org?.plan_status === 'trialing');
	// A trial covers an air-gapped key with no card: the key runs until the trial ends. That holds
	// for a trial still to start, which the key request itself starts.
	const trialCovers = $derived(
		isTrialing ||
			(org != null && hasLicensedPlan(org) && org.plan_status == null && org.trial_end_date == null)
	);
	const isPastDue = $derived(org?.plan_status === 'past_due');
	// Out of trial, an air-gapped key needs a way to pay: it covers only what has been paid for.
	//
	// A declined card stays attached, so `hasCard` on its own keeps the option live for an org
	// whose payment just failed. The server would then refuse the mint after the switch had
	// already retired their online key.
	//
	// An open invoice is the same story ahead of time: the server caps an air-gapped key at what
	// has been paid for, so while one is outstanding there is nothing left to mint.
	const invoiceBillingQuery = useInvoiceBillingStatusQuery(
		() => isCloudDeployment && org != null && hasLicensedPlan(org)
	);
	const hasOpenInvoice = $derived(invoiceBillingQuery.data?.open_invoice != null);
	const openInvoiceUrl = $derived(
		invoiceBillingQuery.data?.open_invoice?.hosted_invoice_url ?? null
	);
	// The lowest self-hosted plan with air-gapped keys, at the org's billing rate.
	const airGappedPlan = $derived(
		purchasablePlans.find((plan) => {
			const planMetadata = billingPlans.getMetadata(plan.type);
			return (
				planMetadata.license_plan != null &&
				planMetadata.features?.air_gapped_deployment === true &&
				plan.rate === org?.plan?.rate
			);
		}) ?? null
	);
	// A trial on a plan without air-gapped keys moves to the plan with them when the key is issued:
	// the trial carries over, so nothing is charged.
	const switchesPlan = $derived(
		!airGappedIncluded && trialCovers && airGappedPlan != null && !isPastDue && !hasOpenInvoice
	);
	const available = $derived(
		((airGappedIncluded && (hasCard || trialCovers)) || switchesPlan) &&
			!isPastDue &&
			!hasOpenInvoice
	);
	// The date an air-gapped key stays current until, which is also the date both locks lift: the
	// plan change and the switch back to an online key. Read from the org rather than recomputed,
	// so it cannot disagree with the server's refusal.
	const currentUntil = $derived(org?.air_gapped_key_current_until ?? null);
	// An air-gapped key carries its expiry, so an org running one stays on it until the period it
	// has paid for is over.
	const switchBackDate = $derived(
		getKeyType() === 'Offline' &&
			org?.license_paid_through != null &&
			Date.now() < Date.parse(org.license_paid_through)
			? formatLongDate(org.license_paid_through)
			: null
	);
	// Nothing when the org already holds an air-gapped key: what that key locks is said instead.
	const blocker = $derived.by((): AirGappedBlocker | null => {
		if (getPreview() || currentUntil) return null;
		if (switchesPlan) return null;
		if (!airGappedIncluded) return 'plan';
		if (!hasCard && !trialCovers) return 'payment';
		if (isPastDue) return 'pastDue';
		if (hasOpenInvoice) return 'openInvoice';
		return null;
	});
	return {
		get airGappedIncluded() {
			return airGappedIncluded;
		},
		get available() {
			return available;
		},
		/** Issuing an air-gapped key first moves the org to {@link airGappedPlan}. */
		get switchesPlan() {
			return switchesPlan;
		},
		get airGappedPlan() {
			return airGappedPlan;
		},
		get blocker() {
			return blocker;
		},
		get isTrialing() {
			return isTrialing;
		},
		get openInvoiceUrl() {
			return openInvoiceUrl;
		},
		get currentUntil() {
			return currentUntil;
		},
		get switchBackDate() {
			return switchBackDate;
		}
	};
}

/** Switches the org's key type. A trial covers an air-gapped key until it ends, so nothing is charged. */
export function useKeyTypeSwitch() {
	const createKeyMutation = useCreateLicenseKeyMutation();
	let switching = $state(false);

	/** Resolves true once the org holds a key of `target`'s type. */
	async function switchKeyType(
		target: LicenseKeyType,
		options: { source: 'license_tab' | 'server_setup' }
	): Promise<boolean> {
		switching = true;
		try {
			await createKeyMutation.mutateAsync(target);
			pushSuccess(settings_billing_license_keyTypeChanged());
			trackEvent('license_key_type_changed', { key_type: target, source: options.source });
			return true;
		} catch {
			// The API client toasts the failure.
			return false;
		} finally {
			switching = false;
		}
	}

	return {
		get switching() {
			return switching || createKeyMutation.isPending;
		},
		switchKeyType
	};
}

/**
 * Moves the org to `plan` and waits until the org shows it, so the key issued next is checked
 * against the new plan. During a trial the trial carries over. Resolves false when the change
 * hasn't shown up after the wait; the API client toasts a refused change.
 */
export function usePlanSwitch() {
	const checkoutMutation = useCheckoutMutation();

	async function switchPlan(plan: BillingPlan): Promise<boolean> {
		try {
			await checkoutMutation.mutateAsync(plan);
		} catch {
			return false;
		}
		return waitForOrgUpdate((org) => org.plan?.type === plan.type && org.plan_status != null, {
			intervalMs: 500
		});
	}

	return {
		get switching() {
			return checkoutMutation.isPending;
		},
		switchPlan
	};
}

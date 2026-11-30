import type { components } from '#lib/api/schema';
import {
	useCreateLicenseKeyMutation,
	useEndTrialMutation,
	useInvoiceBillingStatusQuery
} from '#lib/features/billing/queries.ts';
import { priceToCharge } from '#lib/features/billing/pricing.ts';
import { hasLicensedPlan, type Organization } from '#lib/features/organizations/types.ts';
import { waitForOrgUpdate } from '#lib/shared/billing/wait-for-org-update.ts';
import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
import { pushError, pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
import { billingPlans } from '#lib/shared/stores/metadata.ts';
import { trackEvent } from '#lib/shared/utils/analytics.ts';
import { formatLongDate } from '#lib/shared/utils/formatting.ts';
import { canPay } from '#lib/shared/utils/trial.ts';
import {
	billing_requestAccepted,
	settings_billing_license_keyTypeChanged,
	settings_billing_license_paymentDeclined
} from '#lib/paraglide/messages.js';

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
	const isPastDue = $derived(org?.plan_status === 'past_due');
	// The server also refuses an air-gapped mint until the subscription is out of trial, but
	// choosing the option during a trial is what ends the trial. A card on file is the one thing
	// the user has to do first.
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
	const available = $derived(airGappedIncluded && hasCard && !isPastDue && !hasOpenInvoice);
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
		if (!airGappedIncluded) return 'plan';
		if (!hasCard) return 'payment';
		if (isPastDue) return 'pastDue';
		if (hasOpenInvoice) return 'openInvoice';
		return null;
	});
	const chargeAmount = $derived(priceToCharge(org));

	return {
		get airGappedIncluded() {
			return airGappedIncluded;
		},
		get available() {
			return available;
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
		},
		get chargeAmount() {
			return chargeAmount;
		}
	};
}

/** The invoice for the first cycle has been paid, past whatever the trial covered. */
function paidPastTrial(o: Organization): boolean {
	if (!o.license_paid_through) return false;
	if (!o.trial_end_date) return true;
	return new Date(o.license_paid_through).getTime() > new Date(o.trial_end_date).getTime();
}

/**
 * Switches the org's key type. Going air-gapped during a trial charges first: the server refuses
 * an air-gapped key until the subscription is paid, so the trial ends and the payment webhooks
 * land before the key is asked for.
 */
export function useKeyTypeSwitch() {
	const createKeyMutation = useCreateLicenseKeyMutation();
	const endTrialMutation = useEndTrialMutation();
	let switching = $state(false);

	/** Resolves true once the org holds a key of `target`'s type. */
	async function switchKeyType(
		target: LicenseKeyType,
		options: { isTrialing: boolean; source: 'license_tab' | 'server_setup' }
	): Promise<boolean> {
		switching = true;
		try {
			if (target === 'Offline' && options.isTrialing) {
				await endTrialMutation.mutateAsync();
				// Both outcomes end the wait. A decline advances neither paid-through nor the status
				// to active, so waiting only on success burns every attempt and then reports the
				// opposite of what happened.
				//
				// The flag rides on an object because a plain boolean would be narrowed to its
				// initial value: the assignment happens inside the predicate, where TypeScript
				// cannot see it.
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
				// Neither outcome landed inside the window. The charge may still go through, so this
				// cannot claim it either way.
				if (!settled) {
					pushWarning(billing_requestAccepted());
					return false;
				}
				// Leave the key type alone. The switch retires the key they are running, and
				// nothing has been paid for the one they asked for.
				if (outcome.declined) {
					pushError(settings_billing_license_paymentDeclined());
					return false;
				}
			}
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

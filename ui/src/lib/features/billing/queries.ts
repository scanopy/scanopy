/**
 * TanStack Query hooks for Billing
 */

import { createQuery, createMutation } from '@tanstack/svelte-query';
import { queryKeys, queryClient } from '#lib/api/query-client.ts';
import { apiClient } from '#lib/api/client.ts';
import type { BillingPlan, BillingRate } from './types';
import type { components } from '#lib/api/schema';
import { pushSuccess } from '#lib/shared/stores/feedback.ts';
import { requireSuccess, unwrapData } from '#lib/api/query-helpers.ts';
import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
import { hasLicensedPlan, type Organization } from '#lib/features/organizations/types.ts';
import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
import { useCan } from '#lib/features/auth/access.ts';

type PauseDuration = components['schemas']['PauseDuration'];
type CancelSubscriptionRequest = components['schemas']['CancelSubscriptionRequest'];
type CancelSubscriptionResponse = components['schemas']['CancelSubscriptionResponse'];
type LicenseKeyType = components['schemas']['LicenseKeyType'];
type LicenseKeyResponse = components['schemas']['LicenseKeyResponse'];
type LicenseInstancesResponse = components['schemas']['LicenseInstancesResponse'];

/**
 * Query hook for fetching current billing plans
 */
export function useBillingPlansQuery() {
	return createQuery(() => ({
		queryKey: queryKeys.billing.plans(),
		queryFn: async () => {
			return unwrapData(await apiClient.GET('/api/billing/plans'));
		}
	}));
}

/**
 * Mutation hook for checkout
 */
export function useCheckoutMutation() {
	return createMutation(() => ({
		mutationFn: async (plan: BillingPlan) => {
			return unwrapData(
				await apiClient.POST('/api/billing/checkout', {
					body: { plan, url: window.location.origin }
				})
			);
		},
		onSuccess: (data: string) => {
			// A plan change on an invoice-billed org voids the old invoice
			// server-side, so the cached open invoice now points at something
			// that cannot be paid. The void is synchronous inside /checkout,
			// so this races no webhook.
			invalidateInvoiceBilling();
			// Non-URL response means plan was changed directly (existing subscriber)
			if (!data.startsWith('http')) {
				pushSuccess(data);
			}
		}
	}));
}

/**
 * Mutation hook for opening customer portal
 */
export function useCustomerPortalMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			return unwrapData(
				await apiClient.POST('/api/billing/portal', {
					body: window.location.origin
				})
			);
		}
	}));
}

/**
 * Mutation hook to create a SetupIntent for in-app card collection.
 * Returns the client secret used to mount the Stripe Payment Element.
 */
/** Create a SetupIntent for the payment-method form and return its client secret. */
export async function createSetupIntent(): Promise<string> {
	const setupIntent = unwrapData(
		await apiClient.POST('/api/billing/payment-method-setup-intent', {})
	);
	return setupIntent.client_secret;
}

export function useCreateSetupIntentMutation() {
	return createMutation(() => ({
		mutationFn: createSetupIntent
	}));
}

/**
 * Save the card form's billing details before the card is entered: Stripe refuses an invalid
 * tax ID here, while the buyer is still on that step.
 */
export function useSaveBillingDetailsMutation() {
	return createMutation(() => ({
		mutationFn: async (billingDetails: components['schemas']['CardBillingDetails']) => {
			requireSuccess(
				await apiClient.POST('/api/billing/billing-details', { body: billingDetails })
			);
			return true;
		}
	}));
}

/**
 * Mutation hook to finalize a client-confirmed SetupIntent — sets the collected
 * card as the customer's default payment method and flips has_payment_method.
 */
export function useFinalizePaymentMethodMutation() {
	return createMutation(() => ({
		mutationFn: async ({
			setupIntentId,
			billingDetails
		}: {
			setupIntentId: string;
			billingDetails: components['schemas']['CardBillingDetails'];
		}) => {
			requireSuccess(
				await apiClient.POST('/api/billing/finalize-payment-method', {
					body: { setup_intent_id: setupIntentId, billing_details: billingDetails }
				})
			);
			return true;
		},
		onSuccess: () => {
			// Finalize has confirmed with Stripe that the card is on the
			// customer. The org row records it when the `payment_method.attached`
			// webhook lands, so reflect it in the cache now and let the banners
			// clear; the next refetch reads the server's own value.
			queryClient.setQueryData<Organization>(queryKeys.organizations.current(), (old) =>
				old && !old.has_payment_method ? { ...old, has_payment_method: true } : old
			);
		}
	}));
}

/**
 * Mutation hook for changing plan
 */
export function useChangePlanMutation() {
	return createMutation(() => ({
		mutationFn: async ({ plan, rate }: { plan: BillingPlan; rate: BillingRate }) => {
			return unwrapData(
				await apiClient.POST('/api/billing/change-plan', {
					body: { plan, rate }
				})
			);
		},
		onSuccess: (data: string) => {
			pushSuccess(data);
		}
	}));
}

/**
 * Mutation hook for pausing the subscription
 */
export function usePauseSubscriptionMutation() {
	return createMutation(() => ({
		mutationFn: async (duration_days: PauseDuration) => {
			return unwrapData(
				await apiClient.POST('/api/billing/pause', {
					body: { duration_days }
				})
			);
		}
		// No onSuccess toast — the call site fires it AFTER waitForOrgUpdate
		// confirms the org actually flipped to paused. The API 200 only means
		// Stripe accepted the request, not that downstream state is consistent.
	}));
}

/**
 * Mutation hook for resuming a paused subscription
 */
export function useResumeSubscriptionMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			return unwrapData(await apiClient.POST('/api/billing/resume', {}));
		}
		// No onSuccess toast — call site fires it after waitForOrgUpdate.
	}));
}

/**
 * Mutation hook for reactivating a subscription pending cancellation
 */
export function useReactivateSubscriptionMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			return unwrapData(await apiClient.POST('/api/billing/reactivate', {}));
		}
		// No onSuccess toast — call site fires it after waitForOrgUpdate.
	}));
}

/**
 * Mutation hook for self-serve trial extend (+7 days, once per lifetime)
 */
export function useExtendTrialMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			return unwrapData(await apiClient.POST('/api/billing/extend-trial', {}));
		}
		// No onSuccess toast — call site fires it after waitForOrgUpdate.
	}));
}

/**
 * Mutation hook for in-app subscription cancel.
 * Returns the period_end so the modal can render the retention disclosure.
 */
export function useCancelSubscriptionMutation() {
	return createMutation(() => ({
		mutationFn: async (request: CancelSubscriptionRequest): Promise<CancelSubscriptionResponse> => {
			return unwrapData(await apiClient.POST('/api/billing/cancel', { body: request }));
		}
	}));
}

/**
 * Query hook for the live save-offer coupon terms.
 * Returns null when STRIPE_SAVE_OFFER_COUPON_ID is unset — the cancel
 * modal hides the discount panel in that case.
 */
export function useSaveOfferCouponQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.billing.saveOfferCoupon(),
		enabled: enabled(),
		queryFn: async () => {
			const result = await apiClient.GET('/api/billing/save-offer-coupon', {});
			requireSuccess(result);
			return result.data?.data ?? null;
		}
	}));
}

/**
 * Mutation hook for the discount save offer.
 * Server returns 400 with a clear message when STRIPE_SAVE_OFFER_COUPON_ID
 * is unset; the auto-toast pipeline surfaces the error.
 */
export function useApplyDiscountSaveOfferMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			return unwrapData(await apiClient.POST('/api/billing/cancel/apply-discount', {}));
		}
		// No onSuccess toast — call site fires it after waitForOrgUpdate confirms
		// `org.last_discount_at` is populated, so success is tied to the actual
		// downstream write rather than the Stripe acknowledgement.
	}));
}

/**
 * Query hook for the key this org has issued right now, with its type, or `null` before it has
 * one. Reading never issues a key or starts a trial: the server setup's install step does.
 */
export function useCurrentLicenseKeyQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.licenses.currentKey(),
		enabled: enabled(),
		queryFn: async (): Promise<LicenseKeyResponse | null> => {
			const result = await apiClient.GET('/api/v1/licenses/keys/current', {});
			requireSuccess(result);
			return result.data?.data ?? null;
		}
	}));
}

export type ServerInstallSettings = components['schemas']['ServerInstallSettings'];
export type InstallMethod = components['schemas']['InstallMethod'];
export type ServerArch = components['schemas']['ServerArch'];
export type ServerDistro = components['schemas']['ServerDistro'];
export type ServerOs = components['schemas']['ServerOs'];

/**
 * Query hook for the server install command built from `settings`, one per method, with the
 * `<LICENSE_KEY>` placeholder the caller fills from {@link useCurrentLicenseKeyQuery}.
 */
export function useServerInstallCommandQuery(
	settings: () => ServerInstallSettings | null,
	enabled: () => boolean = () => true
) {
	return createQuery(() => ({
		queryKey: queryKeys.licenses.installCommand(settings()),
		enabled: enabled() && settings() != null,
		queryFn: async () => {
			// A POST body, so none of the settings land in a URL.
			return unwrapData(
				await apiClient.POST('/api/v1/licenses/install-command', { body: settings()! })
			);
		}
	}));
}

/** Mutation hook that emails the current user the install command, with the org's key in it. */
export function useEmailServerInstallCommandMutation() {
	return createMutation(() => ({
		mutationFn: async (request: components['schemas']['EmailServerInstallCommandRequest']) => {
			requireSuccess(
				await apiClient.POST('/api/v1/licenses/email-install-command', { body: request })
			);
		}
	}));
}

/** Records that the user copied one of the server setup's commands. Telemetry only. */
export function useServerInstallCommandCopiedMutation() {
	return createMutation(() => ({
		mutationFn: async (
			request: components['schemas']['ServerInstallCommandCopiedRequest']
		): Promise<void> => {
			requireSuccess(
				await apiClient.POST('/api/v1/licenses/install-command-copied', { body: request })
			);
		}
	}));
}

/** Records whether the user says their air-gapped server is running. Telemetry only. */
export function useServerSetupVerifiedMutation() {
	return createMutation(() => ({
		mutationFn: async (
			request: components['schemas']['ServerSetupVerifiedRequest']
		): Promise<void> => {
			requireSuccess(await apiClient.POST('/api/v1/licenses/server-verified', { body: request }));
		}
	}));
}

/**
 * Mutation hook that sets which key type this org uses. A different type retires
 * the previous key and mints the new one; the same type returns the current key.
 * A plan without the key type returns 403; the API client toasts it.
 */
export function useCreateLicenseKeyMutation() {
	return createMutation(() => ({
		mutationFn: async (key_type: LicenseKeyType): Promise<LicenseKeyResponse> => {
			return unwrapData(
				await apiClient.POST('/api/v1/licenses/keys', {
					body: { key_type }
				})
			);
		},
		// A read still in flight would land after the response and put back the key from
		// before the request.
		onMutate: () => queryClient.cancelQueries({ queryKey: queryKeys.licenses.currentKey() }),
		// The response is the org's current key, so the tab shows the new key
		// without a second round trip.
		onSuccess: (data: LicenseKeyResponse) => {
			queryClient.setQueryData(queryKeys.licenses.currentKey(), data);
		}
	}));
}

/**
 * Mutation hook that retires every online key issued so far. Servers still on an
 * old key stop receiving entitlements until they're given a newly copied one.
 */
export function useRotateLicenseKeyMutation() {
	return createMutation(() => ({
		mutationFn: async (): Promise<LicenseKeyResponse> => {
			return unwrapData(await apiClient.POST('/api/v1/licenses/keys/rotate', {}));
		},
		// As for a new key: a read in flight would put back the retired one.
		onMutate: () => queryClient.cancelQueries({ queryKey: queryKeys.licenses.currentKey() }),
		// The response is the new key, so the tab shows it without a second round trip.
		onSuccess: (data: LicenseKeyResponse) => {
			queryClient.setQueryData(queryKeys.licenses.currentKey(), data);
			queryClient.invalidateQueries({ queryKey: queryKeys.organizations.current() });
		}
	}));
}

/**
 * Query hook for previewing plan change overage
 */
export function useChangePlanPreviewQuery(plan: () => BillingPlan | null) {
	return createQuery(() => ({
		queryKey: [...queryKeys.billing.plans(), 'preview', plan()],
		queryFn: async () => {
			const planValue = plan();
			if (!planValue) return null;
			return unwrapData(
				await apiClient.GET('/api/billing/change-plan/preview', {
					params: { query: { plan: JSON.stringify(planValue) } }
				})
			);
		},
		enabled: !!plan()
	}));
}

type InvoiceBillingRequest = components['schemas']['InvoiceBillingRequest'];
type InvoiceBillingStatus = components['schemas']['InvoiceBillingStatus'];
type InvoiceSummary = components['schemas']['InvoiceSummary'];

/**
 * Query hook for invoice billing state on a self-hosted plan: whether the
 * org pays by invoice, its PO number, the unpaid invoice, and an open quote.
 *
 * Only runs on Scanopy Cloud. A licensed self-hosted server holds the
 * same licensed plan but has no Stripe, and the endpoint refuses it with
 * `billing_setup_incomplete`.
 */
export function useInvoiceBillingStatusQuery(enabled: () => boolean = () => true) {
	const configQuery = useConfigQuery();
	return createQuery(() => ({
		queryKey: queryKeys.billing.invoiceBilling(),
		enabled: (configQuery.data ? isCloud(configQuery.data) : false) && enabled(),
		queryFn: async (): Promise<InvoiceBillingStatus> => {
			return unwrapData(await apiClient.GET('/api/billing/invoice-billing', {}));
		}
	}));
}

/** The invoice-billing state, read only where the endpoint allows it: an Owner of a licensed org. */
function useOwnerInvoiceBillingStatusQuery() {
	const organizationQuery = useOrganizationQuery();
	const can = useCan();
	return useInvoiceBillingStatusQuery(
		() =>
			can('Billing', 'Read') &&
			organizationQuery.data != null &&
			hasLicensedPlan(organizationQuery.data)
	);
}

/**
 * Whether this org has a quote out that it has not yet accepted.
 *
 * The card prompts (banner, trial modal) ask an org to add a payment method
 * it is already in the middle of arranging another way, so they read this and
 * stand down. Gated on a licensed plan and an Owner, because the endpoint refuses
 * everyone else, and shares its cache entry with the Billing tab's own copy, so a licensed
 * org pays for one request however many callers read it.
 */
export function useHasPendingQuote(): { current: boolean; loading: boolean } {
	const query = useOwnerInvoiceBillingStatusQuery();
	return {
		get current() {
			return query.data?.pending_quote != null;
		},
		get loading() {
			return query.isLoading;
		}
	};
}

/**
 * The invoice this org defaulted on and we wrote off, if any. While one
 * stands the server refuses payment terms, so the places that offer invoice
 * billing read this and offer a card instead.
 *
 * Gated and cached like {@link useHasPendingQuote}.
 */
export function useWrittenOffInvoice(): { current: InvoiceSummary | null } {
	const query = useOwnerInvoiceBillingStatusQuery();
	return {
		get current() {
			return query.data?.written_off_invoice ?? null;
		}
	};
}

/**
 * Refresh the invoice-billing state and the org together. Exported for the
 * paths that change an invoice without a mutation of their own: paying on
 * Stripe's hosted page, and a plan change that voids the old invoice.
 */
export function invalidateInvoiceBilling() {
	queryClient.invalidateQueries({ queryKey: queryKeys.billing.invoiceBilling() });
	queryClient.invalidateQueries({ queryKey: queryKeys.organizations.current() });
}

/**
 * Mutation hook that switches the org to paying by invoice, either sending
 * the first invoice now or opening a quote. The API client toasts failures.
 */
export function useSetUpInvoiceBillingMutation() {
	return createMutation(() => ({
		mutationFn: async (request: InvoiceBillingRequest): Promise<string> => {
			return unwrapData(await apiClient.POST('/api/billing/invoice-billing', { body: request }));
		},
		onSuccess: invalidateInvoiceBilling
	}));
}

/**
 * Mutation hook that accepts the open quote. The invoice carries whatever PO
 * number the billing account holds; `useUpdatePoNumberMutation` is the one
 * place that sets it.
 */
export function useAcceptQuoteMutation() {
	return createMutation(() => ({
		mutationFn: async (): Promise<string> => {
			return unwrapData(await apiClient.POST('/api/billing/quote/accept', {}));
		},
		onSuccess: invalidateInvoiceBilling
	}));
}

/** Mutation hook that cancels the open quote. */
export function useCancelQuoteMutation() {
	return createMutation(() => ({
		mutationFn: async () => {
			requireSuccess(await apiClient.DELETE('/api/billing/quote', {}));
		},
		onSuccess: invalidateInvoiceBilling
	}));
}

/** Mutation hook that replaces the PO number printed on future invoices. */
export function useUpdatePoNumberMutation() {
	return createMutation(() => ({
		mutationFn: async (poNumber: string | null) => {
			requireSuccess(
				await apiClient.PUT('/api/billing/po-number', {
					body: { po_number: poNumber }
				})
			);
		},
		onSuccess: invalidateInvoiceBilling
	}));
}

/** Download the open quote as a PDF through the backend. */
export async function downloadQuotePdf(quoteNumber: string | null): Promise<void> {
	const { data } = await apiClient.GET('/api/billing/quote/pdf', { parseAs: 'blob' });
	if (!data) return;
	const url = URL.createObjectURL(data as Blob);
	const link = document.createElement('a');
	link.href = url;
	link.download = `scanopy-quote-${quoteNumber ?? 'draft'}.pdf`;
	document.body.appendChild(link);
	link.click();
	document.body.removeChild(link);
	URL.revokeObjectURL(url);
}

/**
 * Query hook for the server instances running this org's online license key.
 * Enabled only where the License tab shows a key, as with the key query.
 */
export function useLicenseInstancesQuery(enabled: () => boolean = () => true) {
	return createQuery(() => ({
		queryKey: queryKeys.licenses.instances(),
		enabled: enabled(),
		queryFn: async (): Promise<LicenseInstancesResponse> => {
			return unwrapData(await apiClient.GET('/api/v1/licenses/instances', {}));
		}
	}));
}

/**
 * Mutation hook that deletes a server instance from the key, freeing its slot.
 */
export function useDeleteLicenseInstanceMutation() {
	return createMutation(() => ({
		mutationFn: async (id: string) => {
			requireSuccess(
				await apiClient.DELETE('/api/v1/licenses/instances/{id}', {
					params: { path: { id } }
				})
			);
			return true;
		},
		onSuccess: () => {
			queryClient.invalidateQueries({ queryKey: queryKeys.licenses.instances() });
		}
	}));
}

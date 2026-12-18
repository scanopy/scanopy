<script lang="ts">
	import { Lock } from '@lucide/svelte';
	import AppBanner from './AppBanner.svelte';
	import { useCan } from '#lib/features/auth/access.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { hasLicensedPlan, isPlanLapsed } from '#lib/features/organizations/types.ts';
	import {
		useInvoiceBillingStatusQuery,
		useWrittenOffInvoice
	} from '#lib/features/billing/queries.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import { isCloud, useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import { triggerUpgrade } from '#lib/features/billing/trigger-upgrade.ts';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import {
		common_billing,
		billing_lapsedBannerAskOwner,
		billing_lapsedBannerBody,
		billing_lapsedBannerCta,
		settings_billing_license_lapsed,
		settings_billing_license_lapsedQuote,
		settings_billing_license_lapsedUnpaid,
		settings_billing_payInvoice
	} from '#lib/paraglide/messages.js';

	// A lapsed org (subscription ended, no paid plan chosen since) keeps its
	// plan and browses read-only. The backend refuses its writes; this banner
	// is the standing explanation and, for owners, the way back. It never
	// dismisses: the state it describes only ends with a plan choice.
	//
	// It is the one place the lapse is explained. The licensed wording is about the key.
	const can = useCan();
	const organizationQuery = useOrganizationQuery();
	const configQuery = useConfigQuery();
	const writtenOffInvoice = useWrittenOffInvoice();

	let org = $derived(organizationQuery.data);
	let isCloudDeployment = $derived(configQuery.data ? isCloud(configQuery.data) : false);
	let isOwner = $derived(can('Billing', 'Write'));
	let shouldShow = $derived(isCloudDeployment && org != null && isPlanLapsed(org));
	let plan = $derived(billingPlans.getName(org?.plan?.type ?? null));
	// The plan ended because an invoice was written off, not because a trial or
	// a cancelled subscription ran out. Every lapse leaves the paid-through date
	// in the past, so only the invoice itself tells them apart.
	let unpaid = $derived(writtenOffInvoice.current != null);
	// A quote out is the way back this org already started: accepting it on the Billing tab starts
	// the plan again, so the banner opens that tab rather than the picker.
	const invoiceBillingQuery = useInvoiceBillingStatusQuery(
		() => shouldShow && org != null && hasLicensedPlan(org)
	);
	let quotePending = $derived(
		org != null && hasLicensedPlan(org) && invoiceBillingQuery.data?.pending_quote != null
	);
	let message = $derived.by(() => {
		if (org == null || !hasLicensedPlan(org)) return billing_lapsedBannerBody({ plan });
		if (unpaid) return settings_billing_license_lapsedUnpaid({ plan });
		return quotePending
			? settings_billing_license_lapsedQuote({ plan })
			: settings_billing_license_lapsed({ plan });
	});
	let body = $derived(isOwner ? message : `${message} ${billing_lapsedBannerAskOwner()}`);
	// Settling the written-off invoice brings the plan back, so it outranks choosing a new one.
	let invoiceUrl = $derived(writtenOffInvoice.current?.hosted_invoice_url ?? null);
</script>

{#if shouldShow}
	<AppBanner variant="danger" icon={Lock} {body}>
		{#snippet actions()}
			{#if isOwner && invoiceUrl}
				<!-- eslint-disable svelte/no-navigation-without-resolve -->
				<a
					href={invoiceUrl}
					target="_blank"
					rel="external noopener noreferrer"
					class="ml-2 rounded-sm px-2 py-0.5 text-xs font-medium underline hover:no-underline"
				>
					{settings_billing_payInvoice()}
				</a>
				<!-- eslint-enable svelte/no-navigation-without-resolve -->
			{:else if isOwner && quotePending}
				<button
					onclick={() => openModal('settings', { tab: 'billing' })}
					class="ml-2 rounded-sm px-2 py-0.5 text-xs font-medium underline hover:no-underline"
				>
					{common_billing()}
				</button>
			{:else if isOwner}
				<button
					onclick={() => triggerUpgrade({ source: 'plan_lapsed_banner', surface: 'app_banner' })}
					class="ml-2 rounded-sm px-2 py-0.5 text-xs font-medium underline hover:no-underline"
				>
					{billing_lapsedBannerCta()}
				</button>
			{/if}
		{/snippet}
	</AppBanner>
{/if}

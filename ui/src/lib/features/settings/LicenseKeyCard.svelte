<script lang="ts">
	import { RefreshCw } from '@lucide/svelte';
	import InfoCard from '#lib/shared/components/data/InfoCard.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import {
		useInvoiceBillingStatusQuery,
		useRotateLicenseKeyMutation
	} from '#lib/features/billing/queries.ts';
	import { useCan } from '#lib/features/auth/access.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { hasLicensedPlan, isPlanLapsed } from '#lib/features/organizations/types.ts';
	import { billingPlans } from '#lib/shared/stores/metadata.ts';
	import {
		isCloud,
		isLicenseSigningAvailable,
		useConfigQuery
	} from '#lib/shared/stores/config-query.ts';
	import { pushSuccess } from '#lib/shared/stores/feedback.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import { licenseKeyVisible } from './license-key.ts';
	import {
		apiKeys_rotateKey,
		settings_billing_license_airGappedCurrentUntil,
		settings_billing_license_airGappedNextKeyAwaitsInvoice,
		settings_billing_license_keyTitle,
		settings_billing_license_rotateConfirm,
		settings_billing_license_rotateTitle,
		settings_billing_license_rotated,
		settings_billing_license_rotatedKeyHelp
	} from '#lib/paraglide/messages.js';

	/**
	 * The Billing tab's license key card for an org on a self-hosted plan: how long an air-gapped
	 * key stays current, and rotating the key once a server has used it. The plan, its dates and
	 * what pays for it are on the Billing tab around it, and servers are set up on their own page.
	 */

	const organizationQuery = useOrganizationQuery();
	let org = $derived(organizationQuery.data);
	const configQuery = useConfigQuery();
	const can = useCan();
	let visible = $derived(
		org != null &&
			hasLicensedPlan(org) &&
			!isPlanLapsed(org) &&
			licenseKeyVisible({
				isOwner: can('License', 'Read'),
				isDemoOrg: billingPlans.getMetadata(org.plan?.type ?? null).is_demo === true,
				isCloudDeployment: configQuery.data ? isCloud(configQuery.data) : false,
				signingAvailable: configQuery.data != null && isLicenseSigningAvailable(configQuery.data)
			})
	);
	// Read from the org, not from the key: an air-gapped key can't be minted while an invoice is
	// open, and this card shows that state rather than asking for the key.
	let currentUntil = $derived(visible ? (org?.air_gapped_key_current_until ?? null) : null);
	const invoiceBillingQuery = useInvoiceBillingStatusQuery(() => currentUntil != null);
	let hasOpenInvoice = $derived(invoiceBillingQuery.data?.open_invoice != null);
	// Until a server has used the key there is nothing to rotate it away from.
	let hasCheckedIn = $derived(visible && org?.license_checkin_at != null);

	const rotateMutation = useRotateLicenseKeyMutation();
	let showRotateConfirm = $state(false);
	// The key a rotation returned, shown below the button to copy.
	let rotatedKey = $state<string | null>(null);
	async function handleRotate() {
		showRotateConfirm = false;
		try {
			rotatedKey = (await rotateMutation.mutateAsync()).key;
			pushSuccess(settings_billing_license_rotated());
		} catch {
			// The API client toasts the error.
		}
	}
</script>

{#if hasCheckedIn || currentUntil}
	<InfoCard title={settings_billing_license_keyTitle()}>
		<div class="space-y-3">
			{#if currentUntil}
				<p class="text-sm text-secondary">
					{settings_billing_license_airGappedCurrentUntil({ date: formatLongDate(currentUntil) })}
				</p>
				{#if hasOpenInvoice}
					<p class="text-sm text-secondary">
						{settings_billing_license_airGappedNextKeyAwaitsInvoice()}
					</p>
				{/if}
			{/if}
			{#if hasCheckedIn}
				<button
					type="button"
					class="btn-secondary flex items-center gap-2"
					onclick={() => (showRotateConfirm = true)}
					disabled={rotateMutation.isPending}
				>
					<RefreshCw class="h-4 w-4" />
					{apiKeys_rotateKey()}
				</button>
			{/if}
			{#if rotatedKey}
				<div class="space-y-1">
					<CopyableValue value={rotatedKey} />
					<p class="text-xs text-tertiary">{settings_billing_license_rotatedKeyHelp()}</p>
				</div>
			{/if}
		</div>
	</InfoCard>
{/if}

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

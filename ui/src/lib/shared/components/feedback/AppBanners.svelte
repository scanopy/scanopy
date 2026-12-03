<script lang="ts">
	// The app's banner stack, in one place.
	//
	// These render in the main app when it is reachable, and inside the Settings
	// modal frame when the app is gated behind it. The caller decides *where*;
	// which banners show is decided only here, so the two surfaces cannot drift.
	// Exactly one instance should be mounted at a time: AppBanner keeps its
	// dismissed state locally, so a second copy would not follow a dismissal.
	//
	// A banner means Scanopy is blocked right now. Something to act on that blocks
	// nothing yet is an Issue, which the Issues tab lists and the Bell counts.
	//
	// Every condition reads one of the global query hooks, which work anywhere
	// under the provider in +layout.svelte.
	import EmailVerificationBanner from './EmailVerificationBanner.svelte';
	import PostStripeWelcomeBanner from './PostStripeWelcomeBanner.svelte';
	import PlanLapsedBanner from './PlanLapsedBanner.svelte';
	import PlanEndedBanner from './PlanEndedBanner.svelte';
	import DemoBanner from './DemoBanner.svelte';
	import LicenseLockedBanner from './LicenseLockedBanner.svelte';
	import LicensePendingBanner from './LicensePendingBanner.svelte';
	import NonProductionBanner from './NonProductionBanner.svelte';
	import IssuesBanner from '#lib/features/issues/components/IssuesBanner.svelte';
	import { useEmailVerificationPending } from '#lib/features/auth/queries.ts';
	import { useOrganizationQuery } from '#lib/features/organizations/queries.ts';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';

	let {
		issuesAvailable = false
	}: {
		/** The main app is reachable, so the Issues it would link to are too. False inside the
		 *  Settings modal frame, which carries the stack while the app is gated. */
		issuesAvailable?: boolean;
	} = $props();

	const emailVerification = useEmailVerificationPending();
	const organizationQuery = useOrganizationQuery();
	const configQuery = useConfigQuery();

	let organization = $derived(organizationQuery.data);
	// The production or non-production count that is over its limit, which the locked banner
	// names on the refused server. A null limit is a plan with no cap.
	let instanceOverrun = $derived.by(() => {
		const usage = configQuery.data?.license_instances;
		if (!usage) return null;
		if (usage.limit != null && usage.active > usage.limit) {
			return { active: usage.active, limit: usage.limit };
		}
		const nonProductionLimit = usage.non_production_limit;
		if (nonProductionLimit != null && usage.non_production_active > nonProductionLimit) {
			return { active: usage.non_production_active, limit: nonProductionLimit };
		}
		return null;
	});
</script>

{#if emailVerification.pending && emailVerification.email}
	<EmailVerificationBanner email={emailVerification.email} />
{/if}
<!-- These gate themselves on org state. -->
<PostStripeWelcomeBanner />
<PlanLapsedBanner />
<PlanEndedBanner />
{#if organization?.plan?.type === 'Demo'}
	<DemoBanner />
{/if}
<!-- Mutually exclusive by construction: a license that is locked is not also pending. -->
{#if configQuery.data?.license_status === 'expired' || configQuery.data?.license_status === 'invalid'}
	<LicenseLockedBanner
		status={configQuery.data.license_status}
		refusedFor={instanceOverrun}
		problem={configQuery.data.license_problem}
	/>
{:else if configQuery.data?.license_status === 'pending'}
	<LicensePendingBanner problem={configQuery.data.license_problem} />
{/if}
{#if configQuery.data?.non_production}
	<NonProductionBanner />
{/if}
<IssuesBanner enabled={issuesAvailable} priority="Critical" />
<IssuesBanner enabled={issuesAvailable} priority="Deadline" />

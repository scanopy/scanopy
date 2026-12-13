<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Cloud, CloudOff, ExternalLink } from '@lucide/svelte';
	import HoverPopover from '#lib/shared/components/data/HoverPopover.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import { purchasablePlans } from '#lib/features/billing/fixture-plans.ts';
	import { wholeDollarPrice } from '#lib/features/billing/renewal.ts';
	import type { BillingPlan } from '#lib/features/billing/types.ts';
	import type { Organization } from '#lib/features/organizations/types.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { billingPlans, features } from '#lib/shared/stores/metadata.ts';
	import { docsUrl } from '#lib/shared/utils/docs.ts';
	import { formatLongDate } from '#lib/shared/utils/formatting.ts';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import {
		billing_rateMonthly,
		billing_rateYearly,
		common_airGapped,
		common_online,
		settings_billing_license_onlineLockedUntil,
		settings_serverSetup_airGappedCommitment,
		settings_serverSetup_airGappedSwitchesPlan,
		settings_serverSetup_airGappedSwitchesPlanTerms,
		settings_serverSetup_airGappedTrialLock,
		settings_serverSetup_planAddsHint,
		settings_serverSetup_planAddsLinkText,
		settings_serverSetup_deploymentAirGappedDescription,
		settings_serverSetup_deploymentOnlineDescription,
		settings_serverSetup_includedInPlan,
		settings_serverSetup_serversInUse,
		settings_serverSetup_switchesKeyForAll,
		settings_serverSetup_usedOfLimit,
		settings_serverSetup_outboundConnectionsHint,
		settings_serverSetup_outboundConnectionsLinkText,
		settings_serverSetup_planTrialStarts,
		settings_serverSetup_planTrialUntil,
		settings_serverSetup_thenPrice,
		settings_serverSetup_plusTax
	} from '#lib/paraglide/messages.js';
	import AirGappedBlockerNotice from '../AirGappedBlockerNotice.svelte';
	import type { LicenseKeyType, useKeyTypeAccess } from '../license-key-type.svelte.ts';
	import { keyPlanType, planTrial, selfHostedPlans, trialEndDate } from './server-setup-plans.ts';
	import type { InstanceUsage } from '#lib/features/servers/queries.ts';

	/**
	 * The setup's first step: which key the server runs on, each card with its plan's price and trial.
	 * Air-gapped shows on every plan, disabled with what unlocks it.
	 */
	let {
		deployment = $bindable(),
		access,
		heldKeyType,
		org,
		trialPending,
		instanceUsage,
		onUpgradeForAirGapped,
		onAddCardForAirGapped,
		onChangePlan
	}: {
		deployment: LicenseKeyType;
		access: ReturnType<typeof useKeyTypeAccess>;
		heldKeyType: LicenseKeyType | null;
		org: Organization | undefined;
		trialPending: boolean;
		instanceUsage: InstanceUsage | null;
		onUpgradeForAirGapped: () => void;
		onAddCardForAirGapped: () => void;
		onChangePlan: () => void;
	} = $props();

	let airGapped = $derived(deployment === 'Offline');
	let orgPlanType = $derived(org?.plan?.type ?? null);
	let rate = $derived(org?.plan?.rate ?? 'Year');
	let plans = $derived(selfHostedPlans(purchasablePlans, rate));
	// The plan an air-gapped key needs: the org's own when it includes one, otherwise the one the
	// key moves it to.
	let airGappedPlanType = $derived(keyPlanType(true, access, org));
	// A plan switch happens only on a trial, and the air-gapped key holds the org to the new plan
	// until the trial ends: the running trial's end, or a trial still to start, its full length.
	let switchTrialEnd = $derived.by(() => {
		const plan = access.airGappedPlan;
		const end = plan ? trialEndDate(planTrial(plan, org, trialPending)) : null;
		return end ? formatLongDate(end) : null;
	});

	/**
	 * What `planType` adds over the org's own plan, by name, for a card on a plan the org isn't on.
	 * The air-gapped feature itself is the card's subject, so it is left out. Empty on the org's plan.
	 */
	function addedFeatures(planType: string | null): string[] {
		if (!planType || !orgPlanType || planType === orgPlanType) return [];
		return (billingPlans.getMetadata(planType).incremental_features ?? [])
			.filter(
				(key) =>
					key !== 'air_gapped_deployment' && features.getMetadata(key)?.listed_on_plans !== false
			)
			.map((key) => features.getName(key));
	}

	const OUTBOUND_CONNECTIONS_DOCS = '/docs/reference/outbound-connections/';
	// The Online card's footer sentence, split where the link goes.
	const outboundParts = settings_serverSetup_outboundConnectionsHint().split('%link%');

	// Once the org holds a key, its plan already covers another server of that type: the card says
	// so in place of a price, and only a card that changes the plan shows one.
	function includedInPlan(planType: string | null): boolean {
		return heldKeyType != null && planType != null && planType === orgPlanType;
	}

	function usedOf(used: number, limit: number | null | undefined): string {
		return limit == null ? String(used) : settings_serverSetup_usedOfLimit({ used, limit });
	}

	/** The trial `plan` starts or is in, as its card's price line words it. */
	function trialLabel(plan: BillingPlan): string | null {
		const trial = planTrial(plan, org, trialPending);
		if (trial?.type === 'starts') return settings_serverSetup_planTrialStarts({ days: trial.days });
		if (trial?.type === 'until')
			return settings_serverSetup_planTrialUntil({ date: formatLongDate(trial.date) });
		return null;
	}
</script>

{#snippet deploymentCard(
	type: LicenseKeyType,
	Icon: IconComponent,
	title: string,
	description: string,
	disabled: boolean,
	why: { tooltip?: string; popover?: Snippet },
	planType: string | null,
	details: Snippet | null,
	footer: Snippet | null
)}
	{@const selected = deployment === type}
	{@const plan = plans.find((option) => option.type === planType) ?? null}
	{@const trial = plan ? trialLabel(plan) : null}
	{@const added = addedFeatures(planType)}
	{@const included = includedInPlan(planType)}
	<!-- Why a card can't be picked sits on a wrapper: a disabled input fires no pointer events. -->
	<HoverPopover content={why.popover ?? null} class="flex">
		<div
			class="card-static card flex-1 p-0 {selected ? 'card-selected' : ''} {disabled
				? 'opacity-60'
				: ''}"
			use:tooltip
			data-tooltip={why.tooltip ?? null}
		>
			<label
				class="flex h-full items-start gap-3 p-4 {disabled
					? 'cursor-not-allowed'
					: 'cursor-pointer'}"
				for="server-setup-deployment-{type}"
			>
				<input
					type="radio"
					id="server-setup-deployment-{type}"
					name="server-setup-deployment"
					class="checkbox-card mt-1 h-4 w-4 shrink-0"
					checked={selected}
					{disabled}
					onchange={() => (deployment = type)}
				/>
				<div
					class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {selected
						? 'bg-blue-500/20 text-blue-400'
						: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
				>
					<Icon class="h-5 w-5" />
				</div>
				<div class="min-w-0 flex-1 space-y-3">
					<div>
						<div class="flex items-baseline justify-between gap-3">
							<span class="text-sm font-medium text-primary">{title}</span>
							{#if plan}
								<span class="text-xs text-tertiary">{billingPlans.getName(plan.type)}</span>
							{/if}
						</div>
						{#if plan && included}
							<p class="mt-1 text-sm text-success">
								{settings_serverSetup_includedInPlan({ plan: billingPlans.getName(plan.type) })}
							</p>
						{:else if plan}
							{@const price = `${wholeDollarPrice(plan.base_cents)}${plan.rate === 'Year' ? billing_rateYearly() : billing_rateMonthly()}`}
							<!-- A trial leads: what this costs now is nothing. The price after it follows, so it
							     is never news when the trial ends. -->
							{#if trial}
								<p class="mt-1 text-base font-medium text-success">{trial}</p>
								<p class="text-sm text-tertiary">
									{settings_serverSetup_thenPrice({ price })}
									{settings_serverSetup_plusTax()}
								</p>
							{:else}
								<p class="mt-1">
									<span class="text-base font-medium text-primary">{price}</span>
									<span class="text-sm text-tertiary">{settings_serverSetup_plusTax()}</span>
								</p>
							{/if}
						{/if}
						<p class="mt-1 text-sm text-secondary">{description}</p>
						{#if heldKeyType != null && type !== heldKeyType}
							<p class="mt-1 text-sm text-warning">{settings_serverSetup_switchesKeyForAll()}</p>
						{/if}
					</div>
					{@render details?.()}
					{#if plan && added.length > 0}
						<!-- What the price difference buys is in the plan comparison. -->
						{@const addsParts = settings_serverSetup_planAddsHint({
							plan: billingPlans.getMetadata(plan.type).short_name,
							currentPlan: orgPlanType ? billingPlans.getMetadata(orgPlanType).short_name : ''
						}).split('%link%')}
						<p
							class="border-t pt-3 text-xs text-secondary"
							style="border-color: var(--color-border)"
						>
							{addsParts[0]}<button
								type="button"
								class="text-link hover:underline"
								onclick={onChangePlan}>{settings_serverSetup_planAddsLinkText()}</button
							>{addsParts[1] ?? ''}
						</p>
					{:else if footer}
						<p
							class="border-t pt-3 text-xs text-secondary"
							style="border-color: var(--color-border)"
						>
							{@render footer()}
						</p>
					{/if}
				</div>
			</label>
		</div>
	</HoverPopover>
{/snippet}

<!-- The Air-gapped option's popover, with the action that unlocks the key. -->
{#snippet airGappedPopover()}
	{#if access.blocker}
		<AirGappedBlockerNotice
			blocker={access.blocker}
			openInvoiceUrl={access.openInvoiceUrl}
			onChangePlan={onUpgradeForAirGapped}
			onAddPaymentMethod={onAddCardForAirGapped}
		/>
	{/if}
{/snippet}

<!-- Once picked, what an air-gapped key commits the org to. On a trial, the key runs until the
     trial ends. -->
{#snippet airGappedDetails()}
	{#if airGapped && heldKeyType !== 'Offline' && access.available}
		{#if access.switchesPlan && access.airGappedPlan && orgPlanType && switchTrialEnd}
			<InlineInfo
				title={settings_serverSetup_airGappedSwitchesPlan({
					plan: billingPlans.getName(access.airGappedPlan.type)
				})}
				body={settings_serverSetup_airGappedSwitchesPlanTerms({
					current: billingPlans.getName(orgPlanType),
					date: switchTrialEnd
				})}
			/>
		{:else if access.isTrialing || trialPending}
			<!-- The key locks the plan and the key type until its period ends: the trial's end, then
			     each paid period's (`license_paid_through`). -->
			<InlineInfo title={settings_serverSetup_airGappedTrialLock()} />
		{:else}
			<InlineInfo title={settings_serverSetup_airGappedCommitment()} />
		{/if}
	{/if}
{/snippet}

<!-- Where an online server's connections are listed, for opening them in a firewall. -->
{#snippet onlineFooter()}
	{outboundParts[0]}<a
		href={docsUrl(OUTBOUND_CONNECTIONS_DOCS)}
		target="_blank"
		rel="external noopener noreferrer"
		class="text-link hover:underline"
		>{settings_serverSetup_outboundConnectionsLinkText()}<ExternalLink
			class="ml-0.5 inline h-3 w-3"
		/></a
	>{outboundParts[1] ?? ''}
{/snippet}

<div class="space-y-3">
	{#if heldKeyType != null && instanceUsage}
		<p class="text-sm text-secondary">
			{settings_serverSetup_serversInUse({
				production: usedOf(instanceUsage.active, instanceUsage.limit),
				nonProduction: usedOf(
					instanceUsage.non_production_active,
					instanceUsage.non_production_limit
				)
			})}
		</p>
	{/if}
	<div class="grid gap-3 sm:grid-cols-2">
		{@render deploymentCard(
			'Online',
			Cloud as IconComponent,
			common_online(),
			settings_serverSetup_deploymentOnlineDescription(),
			access.switchBackDate != null,
			{
				tooltip: access.switchBackDate
					? settings_billing_license_onlineLockedUntil({ date: access.switchBackDate })
					: undefined
			},
			orgPlanType,
			null,
			onlineFooter
		)}
		{@render deploymentCard(
			'Offline',
			CloudOff as IconComponent,
			common_airGapped(),
			settings_serverSetup_deploymentAirGappedDescription(),
			heldKeyType !== 'Offline' && access.blocker != null,
			{ popover: heldKeyType !== 'Offline' && access.blocker ? airGappedPopover : undefined },
			airGappedPlanType,
			airGappedDetails,
			null
		)}
	</div>
</div>

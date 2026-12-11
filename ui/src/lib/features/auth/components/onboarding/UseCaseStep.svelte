<script lang="ts">
	import { type OnboardingUseCase, getUseCases } from '../../types/base';
	import { useConfigQuery, isCommunity, isCloud } from '#lib/shared/stores/config-query.ts';
	import { offeredUseCases, onboardingStore } from '../../stores/onboarding';
	import { trackEvent } from '#lib/shared/utils/analytics.ts';
	import { useCases } from '#lib/shared/stores/metadata.ts';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import MessageWithLinks from '#lib/shared/components/data/MessageWithLinks.svelte';
	import { slot } from '#lib/shared/components/data/MessageWithSlots.svelte';
	import { PRICING_URL } from '#lib/shared/utils/site-links.ts';
	import billingPlansJson from '#lib/data/billing-plans.json';
	import {
		auth_scanopyLogo,
		common_back,
		onboarding_alreadyHaveAccount,
		onboarding_cloudBusinessOnlyBody,
		onboarding_cloudBusinessOnlyTitle,
		onboarding_commercialNoticeBody,
		onboarding_commercialOfferingLinkText,
		onboarding_commercialNoticeTitle,
		onboarding_howWillYouUse,
		onboarding_logInHere,
		onboarding_understandContinue,
		onboarding_useCommunity
	} from '#lib/paraglide/messages.js';

	let {
		isOpen,
		onNext,
		onClose,
		onSwitchToLogin = null
	}: {
		isOpen: boolean;
		onNext: () => void;
		onClose: () => void;
		onSwitchToLogin?: (() => void) | null;
	} = $props();

	/** Where a home user installs Scanopy Community. */
	const COMMUNITY_INSTALL_URL =
		'https://scanopy.net/docs/self-hosted-server/installation/?edition=community';

	/** Community's seat and site limits, read from the plan fixture so the notice follows them. */
	const community = billingPlansJson.find((plan) => plan.id === 'Community')?.metadata;

	const configQuery = useConfigQuery();
	let configData = $derived(configQuery.data);

	const useCaseIds = offeredUseCases();

	let selectedUseCase = $state<OnboardingUseCase | null>($onboardingStore.useCase);

	/**
	 * What stands between the choice and the next step, in place of the options. A Community
	 * server's commercial notice can be passed. Cloud is for businesses, so a home network ends the
	 * sign-up there.
	 */
	type Notice = 'commercial' | 'cloud_business_only';
	let notice = $state<Notice | null>(null);
	/** The choice the notice is about, sent once the user goes on. */
	let pending = $state<OnboardingUseCase | null>(null);

	/** The notice a choice needs before the next step, if any. */
	function noticeFor(useCase: OnboardingUseCase): Notice | null {
		if (!configData) return null;
		// Scanopy Community is licensed for home use; anyone else is pointed at the license.
		if (isCommunity(configData) && useCase !== 'homelab') return 'commercial';
		if (isCloud(configData) && useCase === 'homelab') return 'cloud_business_only';
		return null;
	}

	function selectUseCase(useCase: OnboardingUseCase) {
		selectedUseCase = useCase;
		const needed = noticeFor(useCase);
		if (needed) {
			pending = useCase;
			notice = needed;
			return;
		}
		proceed(useCase);
	}

	function proceed(useCase: OnboardingUseCase) {
		trackEvent('onboarding_use_case_selected', {
			use_case: useCase,
			// Plan-picker tab the signup link asked for (`?hosting=`), or null.
			hosting: onboardingStore.getState().hosting
		});
		onboardingStore.setUseCase(useCase);
		onNext();
	}

	function backToOptions() {
		notice = null;
		pending = null;
	}

	function goOn() {
		if (pending) proceed(pending);
	}

	function goToCommunity() {
		trackEvent('onboarding_cloud_business_only', { action: 'went_to_community' });
		window.open(COMMUNITY_INSTALL_URL, '_blank', 'noopener');
	}

	let actions = $derived.by<ModalAction[]>(() => {
		if (notice === 'commercial') {
			return [
				{ role: 'secondary', label: common_back(), shortcut: 'B', onClick: backToOptions },
				{ role: 'primary', label: onboarding_understandContinue(), onClick: goOn }
			];
		}
		if (notice === 'cloud_business_only') {
			return [
				{ role: 'secondary', label: common_back(), shortcut: 'B', onClick: backToOptions },
				{ role: 'primary', label: onboarding_useCommunity(), onClick: goToCommunity }
			];
		}
		return [];
	});
</script>

<GenericModal
	{isOpen}
	title={onboarding_howWillYouUse()}
	{onClose}
	size="xl"
	centerTitle={true}
	showBackdrop={false}
	showCloseButton={false}
	preventCloseOnClickOutside={true}
	{actions}
	footerLayout="stack"
>
	{#snippet headerIcon()}
		<img src="/logos/scanopy-logo.png" alt={auth_scanopyLogo()} class="h-8 w-8" />
	{/snippet}

	{#snippet footerNote()}
		{#if onSwitchToLogin}
			<p class="text-center text-sm text-secondary">
				{onboarding_alreadyHaveAccount()}
				<button
					type="button"
					onclick={onSwitchToLogin}
					class="link-tap font-medium text-blue-400 hover:text-blue-300"
				>
					{onboarding_logInHere()}
				</button>
			</p>
		{/if}
	{/snippet}

	<div class="flex min-h-0 flex-1 flex-col">
		<div class="flex-1 overflow-y-auto p-4 sm:p-6">
			{#if notice && pending}
				<!-- The choice, then what it means. The buttons sit in the footer. -->
				{@const colors = getUseCases()[pending].colors}
				{@const Icon = useCases.getIconComponent(pending)}
				<div class="space-y-4">
					<div class="card-static card flex items-center gap-4 p-4 ring-2 {colors.ring}">
						<div
							class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg {colors.bg} {colors.text}"
						>
							<Icon class="h-5 w-5" />
						</div>
						<div class="font-medium text-primary">{useCases.getName(pending)}</div>
					</div>
					{#if notice === 'commercial'}
						<InlineWarning title={onboarding_commercialNoticeTitle()}>
							<p class="mt-1 text-sm">
								<MessageWithLinks
									text={onboarding_commercialNoticeBody({ link: slot('link') })}
									links={{
										link: { href: PRICING_URL, label: onboarding_commercialOfferingLinkText() }
									}}
								/>
							</p>
						</InlineWarning>
					{:else}
						<InlineInfo
							title={onboarding_cloudBusinessOnlyTitle()}
							body={onboarding_cloudBusinessOnlyBody({
								seats: community?.included_seats ?? 1,
								sites: community?.included_sites ?? 1
							})}
						/>
					{/if}
				</div>
			{:else}
				<div class="grid gap-3">
					{#each useCaseIds as useCaseId (useCaseId)}
						{@const colors = getUseCases()[useCaseId].colors}
						{@const isSelected = selectedUseCase === useCaseId}
						{@const Icon = useCases.getIconComponent(useCaseId)}
						{@const description = useCases.getDescription(useCaseId)}
						<div class="card p-0 transition-all {isSelected ? `ring-2 ${colors.ring}` : ''}">
							<button
								type="button"
								class="flex w-full items-center gap-4 rounded-lg p-4 text-left {isSelected
									? ''
									: 'hover:bg-gray-100 dark:hover:bg-gray-800'}"
								onclick={() => selectUseCase(useCaseId)}
							>
								<div
									class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg {isSelected
										? `${colors.bg} ${colors.text}`
										: 'bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400'}"
								>
									<Icon class="h-5 w-5" />
								</div>
								<div>
									<div class="font-medium text-primary">{useCases.getName(useCaseId)}</div>
									{#if description}
										<div class="text-sm text-secondary">{description}</div>
									{/if}
								</div>
							</button>
						</div>
					{/each}
				</div>
			{/if}
		</div>
	</div>
</GenericModal>

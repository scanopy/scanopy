<script lang="ts" module>
	/** The card form's steps: the billing address and tax ID, then the payment method. */
	export type CardFormStep = 'details' | 'payment';
</script>

<script lang="ts">
	// `/pure`, not the default entry. The default one injects the Stripe.js <script> as a
	// top-level side effect of being imported (`Promise.resolve().then(getStripePromise)`), so
	// merely importing this component loads Stripe — and this component is reachable from the
	// root layout via AppShell -> PaymentMethodModal, meaning every page did. On share and embed
	// routes, whose CSP deliberately allows no third-party scripts, that surfaced as a blocked
	// script. The shared loader (`preloadStripe`) uses `/pure`, which defers injection until it runs.
	import { preloadStripe, preparePaymentForm } from '#lib/features/billing/stripe.svelte.ts';
	// Types only — `/pure` re-exports just the runtime function. `import type` is erased at
	// compile time, so this never pulls the injecting module into the bundle.
	import type { Stripe, StripeElements, StripePaymentElement } from '@stripe/stripe-js';
	import { readBillingDetails, type BillingDetailsElements } from './billing-details';
	import { useSaveBillingDetailsMutation } from './queries';
	import type { components } from '#lib/api/schema';

	type CardBillingDetails = components['schemas']['CardBillingDetails'];
	import { buildStripeAppearance } from '#lib/shared/billing/stripe-appearance.ts';
	import { useConfigQuery } from '#lib/shared/stores/config-query.ts';
	import Loading from '#lib/shared/components/feedback/Loading.svelte';
	import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
	import { untrack } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import { useDelayedFlag } from '#lib/shared/utils/delayed-flag.svelte.ts';
	import type { PaymentFormFailure } from '#lib/shared/billing/setup-payment.ts';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import { useModalActions } from '#lib/shared/components/layout/modalActionsContext.svelte.ts';
	import {
		common_back,
		common_cancel,
		common_continue,
		common_next,
		common_processing,
		common_tryAgain,
		billing_cardError,
		billing_cardLoadError
	} from '#lib/paraglide/messages.js';

	let {
		clientSecret,
		description = undefined,
		notice = undefined,
		active = true,
		email = undefined,
		orgName = undefined,
		submitLabel = common_continue(),
		step = $bindable('details'),
		onDetailsDone = undefined,
		overflowVisible = $bindable(false),
		onSuccess,
		onCancel = undefined,
		onConfirmFailed = undefined,
		altAction = null
	}: {
		/** Client secret from a backend-created SetupIntent. */
		clientSecret: string;
		/** Optional lead-in text rendered above the Payment Element. */
		description?: string;
		/** Optional info note rendered at the top, above the description. */
		notice?: string;
		/**
		 * Whether the form is on screen. A form kept mounted behind a closed
		 * dialog is cleared when hidden and takes the current theme when shown.
		 */
		active?: boolean;
		/** Prefills the Link email so returning users skip re-typing it. */
		email?: string;
		/** Prefills the billing name. */
		orgName?: string;
		submitLabel?: string;
		/**
		 * The step on screen: the billing address and tax ID, then the payment method. Both stay
		 * mounted, so what was typed survives going back.
		 */
		step?: CardFormStep;
		/** Called when the billing details pass, before the form moves to the payment step. */
		onDetailsDone?: () => void;
		/**
		 * True while the address field has focus and the details fit their pane: Stripe draws its
		 * address suggestions in a frame positioned inside the field, so the pane and the modal around
		 * it stop clipping, and the list draws over the footer. A pane that scrolls keeps clipping,
		 * since dropping its scroll would move the field.
		 */
		overflowVisible?: boolean;
		/**
		 * Called with the confirmed SetupIntent id and the payer's billing details
		 * after the card is collected. The caller finalizes the payment method (and
		 * proceeds, e.g. to checkout). May be async; the form stays disabled until it
		 * resolves.
		 */
		onSuccess: (setupIntentId: string, billingDetails: CardBillingDetails) => void | Promise<void>;
		onCancel?: () => void;
		/**
		 * Called when Stripe declines or errors on confirming the SetupIntent,
		 * or confirms it into a status other than `succeeded`.
		 */
		onConfirmFailed?: (failure: PaymentFormFailure) => void;
		/**
		 * A different way to pay, offered as a text link under the element.
		 * Stripe's own tabs cover card and bank; anything Stripe does not
		 * collect (invoice billing) belongs here rather than beside them.
		 */
		altAction?: { label: string; onclick: () => void } | null;
	} = $props();

	const configQuery = useConfigQuery();
	let publishableKey = $derived(configQuery.data?.stripe_publishable_key ?? null);
	// Distinguish "config still loading" from "config loaded but key absent" so
	// we can surface a clear error instead of an indefinitely-blank element.
	let configLoaded = $derived(configQuery.data != null);

	let container = $state<HTMLDivElement | null>(null);
	let addressContainer = $state<HTMLDivElement | null>(null);
	let pane = $state<HTMLDivElement | null>(null);
	const wide = new MediaQuery('min-width: 768px');
	let taxIdContainer = $state<HTMLDivElement | null>(null);
	let billingFields: BillingDetailsElements | null = null;
	const saveBillingDetails = useSaveBillingDetailsMutation();
	let stripe: Stripe | null = null;
	let elements: StripeElements | null = null;
	let ready = $state(false);
	// Whether the customer has picked a payment method in the element. Nothing
	// to save until they have, so the submit button waits on it.
	let methodSelected = $state(false);
	let busy = $state(false);
	let errorMessage = $state('');
	let mountedElement: StripePaymentElement | null = null;
	// The SetupIntent Stripe confirmed. Stripe now holds the card, so if
	// `onSuccess` (finalize) fails, the next submit retries `onSuccess` with this
	// id instead of confirming again, which would attach a second copy.
	let confirmedSetupIntentId = $state<string | null>(null);
	let loadFailed = $state(false);
	let initialized = false;
	// The prepared element draws in a few hundred ms, too short to need a wheel.
	const showSpinner = useDelayedFlag(() => !ready, 400);

	// Mount the Payment Element once we have the publishable key, a client
	// secret, and the container node. loadStripe + element creation happen once.
	$effect(() => {
		if (initialized || !clientSecret || !container || !addressContainer || !taxIdContainer) return;

		// Billing is enabled but no publishable key is configured on this
		// deployment — Elements can't load. Fail loudly rather than rendering a
		// blank box. (Operator fix: set SCANOPY_STRIPE_KEY / --stripe-key.)
		if (configLoaded && !publishableKey) {
			initialized = true;
			loadFailed = true;
			errorMessage = billing_cardLoadError();
			console.error(
				'StripeCardForm: stripe_publishable_key missing from /api/config — set SCANOPY_STRIPE_KEY (or --stripe-key) on the server.'
			);
			return;
		}

		if (!publishableKey) return; // config still loading

		initialized = true;
		const node = container;
		const addressNode = addressContainer;
		const taxIdNode = taxIdContainer;
		const key = publishableKey;
		void (async () => {
			stripe = await (preloadStripe(key) ?? Promise.resolve(null));
			if (!stripe) {
				loadFailed = true;
				errorMessage = billing_cardLoadError();
				return;
			}
			// Usually built already, while the surface that opened this was showing.
			const prepared = await preparePaymentForm(key, clientSecret, email, orgName);
			if (!prepared) {
				loadFailed = true;
				errorMessage = billing_cardLoadError();
				return;
			}
			elements = prepared.elements;
			// Built earlier, the appearance may predate a theme switch.
			elements.update({ appearance: buildStripeAppearance() });
			const paymentElement = prepared.paymentElement;
			paymentElement.on('ready', handleReady);
			// Nothing to save until a method is chosen, so the submit button
			// waits for one. `collapsed` is the only field that says whether
			// one has been: `value.type` is a plain string that is always set,
			// and `empty`/`complete` describe the inputs, which a method
			// collecting none would never fill.
			paymentElement.on('change', handleChange);
			prepared.billingDetails.address.mount(addressNode);
			prepared.billingDetails.address.on('focus', handleAddressFocus);
			prepared.billingDetails.address.on('blur', handleAddressBlur);
			prepared.billingDetails.taxId.mount(taxIdNode);
			billingFields = prepared.billingDetails;
			paymentElement.mount(node);
			mountedElement = paymentElement;
		})();

		function handleReady() {
			ready = true;
		}
	});

	// Shown: the theme may have changed while hidden. Hidden: drop what was
	// typed, so the next open starts blank.
	let wasActive = false;
	$effect(() => {
		const isActive = active;
		untrack(() => {
			if (isActive && !wasActive) {
				elements?.update({ appearance: buildStripeAppearance() });
			} else if (!isActive && wasActive && !confirmedSetupIntentId) {
				mountedElement?.clear();
				billingFields?.address.clear();
				billingFields?.taxId.clear();
				errorMessage = '';
				busy = false;
				step = 'details';
			}
		});
		wasActive = isActive;
	});

	function handleAddressFocus() {
		overflowVisible = wide.current && !!pane && fitsPane(pane);
	}

	// 4px, plus a pixel for subpixel rounding.
	const STRIPE_FRAME_BLEED = 5;

	/**
	 * Whether the pane shows all its fields unscrolled. Measured from its children's boxes, not
	 * `scrollHeight`, which counts Stripe's positioned suggestions frame whether or not it is open.
	 */
	function fitsPane(node: HTMLElement): boolean {
		if (node.scrollTop > 0) return false;
		const bottom = Math.max(
			...[...node.children].map((child) => child.getBoundingClientRect().bottom)
		);
		const padding = parseFloat(getComputedStyle(node).paddingBottom);
		// Stripe sets its frames 4px outside their box (`margin: -4px`), so a pane that fits still
		// overflows by that much.
		return bottom + padding <= node.getBoundingClientRect().bottom + STRIPE_FRAME_BLEED;
	}

	function handleAddressBlur() {
		overflowVisible = false;
	}

	function handleChange(event: { collapsed?: boolean }) {
		methodSelected = !event.collapsed;
	}

	// The element may be the prepared one, shared with the next open, so it
	// leaves this form detached and with none of this form's listeners.
	$effect(() => () => {
		if (!mountedElement) return;
		mountedElement.off('ready');
		mountedElement.off('change', handleChange);
		mountedElement.unmount();
		mountedElement = null;
		billingFields?.address.off('focus', handleAddressFocus);
		billingFields?.address.off('blur', handleAddressBlur);
		billingFields?.address.unmount();
		billingFields?.taxId.unmount();
		billingFields = null;
	});

	/** Hand a confirmed SetupIntent to the caller (finalize/checkout). */
	async function finishSetup(setupIntentId: string, billingDetails: CardBillingDetails) {
		try {
			await onSuccess(setupIntentId, billingDetails);
		} catch {
			// onSuccess surfaces its own toast; re-enable so the user can retry,
			// which reuses the confirmed intent. On success the caller unmounts
			// this form.
			busy = false;
		}
	}

	/** Check the billing details and move on to the payment method. */
	async function handleNext() {
		if (!billingFields || busy) return;
		busy = true;
		errorMessage = '';
		const read = await readBillingDetails(billingFields);
		if ('error' in read) {
			busy = false;
			errorMessage = read.error;
			return;
		}
		// Saved now so Stripe refuses an invalid tax ID on this step; the API client shows why.
		try {
			await saveBillingDetails.mutateAsync(read.details);
		} catch {
			busy = false;
			return;
		}
		busy = false;
		onDetailsDone?.();
		step = 'payment';
	}

	async function handleSubmit() {
		if (!stripe || !elements || !billingFields || busy) return;
		busy = true;
		errorMessage = '';

		// Checked before the card is confirmed, so an incomplete address or a missing tax ID
		// saves nothing with Stripe.
		const read = await readBillingDetails(billingFields);
		if ('error' in read) {
			errorMessage = read.error;
			busy = false;
			// Edited since the first step passed: show the error where the fields are.
			step = 'details';
			return;
		}

		if (confirmedSetupIntentId) {
			await finishSetup(confirmedSetupIntentId, read.details);
			return;
		}

		const { error, setupIntent } = await stripe.confirmSetup({
			elements,
			redirect: 'if_required'
		});

		if (error) {
			onConfirmFailed?.({
				error_type: error.type,
				error_code: error.code ?? null,
				decline_code: error.decline_code ?? null
			});
			errorMessage = error.message ?? billing_cardError();
			busy = false;
			return;
		}

		if (setupIntent?.status === 'succeeded' && setupIntent.id) {
			confirmedSetupIntentId = setupIntent.id;
			// The card is saved with Stripe now; editing it would no longer
			// change what a retry saves.
			mountedElement?.update({ readOnly: true });
			await finishSetup(setupIntent.id, read.details);
			return;
		}

		onConfirmFailed?.({
			error_type: 'unexpected_status',
			error_code: setupIntent?.status ?? null,
			decline_code: null
		});
		errorMessage = billing_cardError();
		busy = false;
	}

	let actions = $derived<ModalAction[]>(
		step === 'details'
			? [
					...(onCancel
						? [
								{
									role: 'cancel' as const,
									label: common_cancel(),
									onClick: onCancel,
									disabled: busy
								}
							]
						: []),
					{
						role: 'primary' as const,
						label: common_next(),
						onClick: handleNext,
						disabled: busy || !ready
					}
				]
			: [
					{
						role: 'secondary' as const,
						label: common_back(),
						shortcut: 'B',
						onClick: () => {
							errorMessage = '';
							step = 'details';
						},
						disabled: busy
					},
					...(methodSelected
						? [
								{
									role: 'primary' as const,
									label: busy
										? common_processing()
										: confirmedSetupIntentId
											? common_tryAgain()
											: submitLabel,
									onClick: handleSubmit,
									disabled: busy || !ready
								}
							]
						: [])
				]
	);
	useModalActions(() => actions);
</script>

<!-- Fills a modal-content flex column. From md up the fields scroll inside their pane; below md the
     whole dialog scrolls as one column. The enclosing modal's footer holds the action buttons, so
     the next step is always reachable. -->
<form
	onsubmit={(e) => {
		e.preventDefault();
		if (step === 'details') void handleNext();
		else void handleSubmit();
	}}
	class="flex flex-col md:min-h-0 md:flex-1"
>
	<div
		bind:this={pane}
		class="space-y-4 p-6 md:min-h-0 md:flex-1 {overflowVisible
			? 'md:overflow-visible'
			: 'md:overflow-auto'}"
	>
		{#if notice}
			<InlineInfo title={notice} />
		{/if}
		{#if description}
			<p class="text-sm text-secondary">{description}</p>
		{/if}

		<!-- Stripe mounts its iframes here. Both steps stay mounted (so the card loads during the
		     first, and Back keeps what was typed), hidden until `ready`, with our native spinner
		     over them once the wait is long enough to need one: no flash of Stripe's placeholders. -->
		<div class="relative min-h-[8rem]">
			<!-- The payer's name, address and tax ID. Stripe shows the tax ID field only where it
			     collects one for the billing country. -->
			<div class="space-y-4" class:invisible={!ready} class:hidden={step !== 'details'}>
				<div bind:this={addressContainer}></div>
				<div bind:this={taxIdContainer}></div>
			</div>
			<div bind:this={container} class:invisible={!ready} class:hidden={step !== 'payment'}></div>
			{#if showSpinner.current && !loadFailed}
				<div class="absolute inset-0 flex items-center justify-center">
					<Loading />
				</div>
			{/if}
		</div>

		{#if errorMessage}
			<p class="text-sm text-red-400">{errorMessage}</p>
		{/if}

		{#if altAction && ready && step === 'payment'}
			<div class="text-center">
				<button
					type="button"
					class="text-sm text-link hover:underline"
					disabled={busy}
					onclick={altAction.onclick}
				>
					{altAction.label}
				</button>
			</div>
		{/if}
	</div>
</form>

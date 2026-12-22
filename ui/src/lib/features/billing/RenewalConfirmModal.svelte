<script lang="ts">
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
	import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';
	import RenewalSummary from '#lib/features/billing/RenewalSummary.svelte';
	import type { RenewalSummary as Summary } from '#lib/features/billing/renewal.ts';
	import {
		billing_renewalSummaryTitle,
		common_cancel,
		common_confirm
	} from '#lib/paraglide/messages.js';

	let {
		summary,
		warning = null,
		busy = false,
		listsFeatures = true,
		onConfirm,
		onClose
	}: {
		/** The purchase to confirm. Null keeps the dialog closed. */
		summary: Summary | null;
		/** What the customer gives up by confirming, when they give something up. */
		warning?: string | null;
		busy?: boolean;
		/** Offers the plan's feature list. Off over the plan picker, whose cards list them. */
		listsFeatures?: boolean;
		onConfirm: () => void;
		onClose: () => void;
	} = $props();

	let actions = $derived<ModalAction[]>([
		{ role: 'cancel', label: common_cancel(), onClick: onClose, disabled: busy },
		{ role: 'primary', label: common_confirm(), onClick: onConfirm, busy, disabled: busy }
	]);
</script>

<!-- A purchase made with the card on file: its renewal terms, confirmed before it is charged. -->
<GenericModal
	isOpen={summary != null}
	title={billing_renewalSummaryTitle()}
	onClose={() => {
		if (!busy) onClose();
	}}
	size="sm"
	{actions}
>
	{#if summary}
		<div class="space-y-4 p-6">
			{#if warning}
				<InlineWarning title={warning} />
			{/if}
			<RenewalSummary {summary} {listsFeatures} />
		</div>
	{/if}
</GenericModal>

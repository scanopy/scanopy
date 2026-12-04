<script lang="ts">
	import ConfirmationDialog from '#lib/shared/components/feedback/ConfirmationDialog.svelte';
	import { useInitiateDiscoveryMutation } from '#lib/features/discovery/queries.ts';
	import { closeModal, modalState } from '#lib/shared/stores/modal-registry.ts';
	import { issueActions } from '#lib/shared/stores/metadata.ts';
	import { issues_retryScansConfirm } from '#lib/paraglide/messages.js';
	import type { IssueLookups } from '../issue-row-view';

	let { lookups }: { lookups: IssueLookups } = $props();

	const startScan = useInitiateDiscoveryMutation();

	// The scans a FailedScans Issue names, from its fix path (`?modal=retry-scans&scans=…`), which
	// the row and the Issue email both follow.
	let scanIds = $derived(
		$modalState.name === 'retry-scans'
			? ($modalState.prefill?.scans ?? '').split(',').filter(Boolean)
			: []
	);
	let names = $derived(
		scanIds.map((id) => (lookups.scan(id) as { name?: string } | undefined)?.name ?? id)
	);

	function retry() {
		scanIds.forEach((id) => startScan.mutate(id));
		closeModal();
	}
</script>

<ConfirmationDialog
	isOpen={scanIds.length > 0}
	title={issueActions.getName('RetryScan')}
	message={issues_retryScansConfirm({ count: scanIds.length })}
	details={names}
	confirmLabel={issueActions.getName('RetryScan')}
	variant="info"
	onConfirm={retry}
	onCancel={closeModal}
	onClose={closeModal}
/>

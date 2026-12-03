<!--
	Why the org's self-hosted server stopped checking in with Scanopy Cloud: the checklist from the
	server setup wizard's last step, with the install method it was set up with picked here, since
	Cloud doesn't know it.
-->
<script lang="ts">
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import ServerTroubleshootingChecklist from './ServerTroubleshootingChecklist.svelte';
	import type { ServerInstallMethod } from '#lib/features/billing/queries.ts';
	import {
		settings_serverSetup_dockerCompose,
		settings_serverSetup_linuxBinary,
		settings_serverSetup_methodLabel,
		settings_serverSetup_troubleshootingTitle
	} from '#lib/paraglide/messages.js';

	let { isOpen = false, onClose }: { isOpen?: boolean; onClose: () => void } = $props();

	const methodOptions: { value: ServerInstallMethod; label: string }[] = [
		{ value: 'compose', label: settings_serverSetup_dockerCompose() },
		{ value: 'binary', label: settings_serverSetup_linuxBinary() }
	];
	let method = $state<ServerInstallMethod>('compose');
</script>

<GenericModal title={settings_serverSetup_troubleshootingTitle()} {isOpen} {onClose} size="xl">
	<div class="min-h-0 flex-1 space-y-4 overflow-auto p-6">
		<div class="space-y-2">
			<p class="text-sm font-medium text-primary">{settings_serverSetup_methodLabel()}</p>
			<SegmentedControl
				options={methodOptions}
				selected={method}
				onchange={(value) => (method = value as ServerInstallMethod)}
				size="md"
			/>
		</div>
		<ServerTroubleshootingChecklist {method} airGapped={false} />
	</div>
</GenericModal>

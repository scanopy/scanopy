<!--
	Why the org's self-hosted server stopped checking in with Scanopy Cloud: the checklist from the
	server setup wizard's last step, with the OS and install method the server was set up with
	picked here, since Cloud doesn't know them.
-->
<script lang="ts">
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import OsSelector from '#lib/features/daemons/components/OsSelector.svelte';
	import ServerTroubleshootingChecklist from './ServerTroubleshootingChecklist.svelte';
	import { SERVER_OSES } from './server-os.ts';
	import type { ServerInstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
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
	let os = $state<ServerOs>('linux');
	let method = $state<ServerInstallMethod>('compose');
</script>

<GenericModal title={settings_serverSetup_troubleshootingTitle()} {isOpen} {onClose} size="xl">
	<div class="min-h-0 flex-1 space-y-4 overflow-auto p-6">
		<OsSelector
			osOptions={SERVER_OSES}
			selectedOS={os}
			onOsSelect={(value) => (os = value as ServerOs)}
			showMethods={false}
		/>
		<!-- Windows offers only the binary install. -->
		{#if os === 'linux'}
			<div class="space-y-2">
				<p class="text-sm font-medium text-primary">{settings_serverSetup_methodLabel()}</p>
				<SegmentedControl
					options={methodOptions}
					selected={method}
					onchange={(value) => (method = value as ServerInstallMethod)}
					size="md"
				/>
			</div>
		{/if}
		<ServerTroubleshootingChecklist
			method={os === 'windows' ? 'binary' : method}
			{os}
			airGapped={false}
		/>
	</div>
</GenericModal>

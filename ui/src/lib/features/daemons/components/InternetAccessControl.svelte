<script lang="ts">
	import SegmentedControl from '#lib/shared/components/forms/SegmentedControl.svelte';
	import OptionDocsPopover from './OptionDocsPopover.svelte';
	import { OFFLINE_DOCS_URL } from './OfflineInstallChoice.svelte';
	import {
		common_airGapped,
		common_online,
		daemons_offline_airGappedTooltip,
		daemons_offline_docsHint,
		daemons_offline_docsLinkText,
		daemons_offline_internetAccessLabel,
		daemons_offline_onlineTooltip
	} from '#lib/paraglide/messages.js';

	interface Props {
		/** The daemon host is air-gapped: it reaches this server and not the internet. */
		offline: boolean;
		onOfflineChange: (offline: boolean) => void;
	}

	let { offline, onOfflineChange }: Props = $props();

	const AIR_GAPPED = 'air_gapped';
	let options = $derived([
		{ value: 'online', label: common_online(), tooltip: daemons_offline_onlineTooltip() },
		{ value: AIR_GAPPED, label: common_airGapped(), popover: airGappedPopover }
	]);
</script>

{#snippet airGappedPopover()}
	<OptionDocsPopover
		description={daemons_offline_airGappedTooltip()}
		text={daemons_offline_docsHint()}
		href={OFFLINE_DOCS_URL}
		linkText={daemons_offline_docsLinkText()}
	/>
{/snippet}

<div class="space-y-2">
	<p class="text-sm font-medium text-primary">{daemons_offline_internetAccessLabel()}</p>
	<SegmentedControl
		{options}
		selected={offline ? AIR_GAPPED : 'online'}
		onchange={(value) => onOfflineChange(value === AIR_GAPPED)}
		size="md"
	/>
</div>

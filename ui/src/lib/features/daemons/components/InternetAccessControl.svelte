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
		daemons_offline_noOutbound,
		daemons_offline_noOutboundTooltip,
		daemons_offline_onlineTooltip
	} from '#lib/paraglide/messages.js';

	interface Props {
		/** The daemon host is air-gapped: it reaches this server and not the internet. */
		offline: boolean;
		onOfflineChange: (offline: boolean) => void;
		/** This server holds a daemon bundle to install air-gapped hosts from. */
		airGappedOffered?: boolean;
		/** The host allows no outbound connections: it installs from a copied folder. */
		copiedFolder?: boolean;
		/** Offers the copied folder. Server Poll only, since its daemon never dials out. */
		onCopiedFolderChange?: (copiedFolder: boolean) => void;
	}

	let {
		offline,
		onOfflineChange,
		airGappedOffered = true,
		copiedFolder = false,
		onCopiedFolderChange
	}: Props = $props();

	const AIR_GAPPED = 'air_gapped';
	const NO_OUTBOUND = 'no_outbound';
	let options = $derived([
		{ value: 'online', label: common_online(), tooltip: daemons_offline_onlineTooltip() },
		...(airGappedOffered
			? [{ value: AIR_GAPPED, label: common_airGapped(), popover: airGappedPopover }]
			: []),
		...(onCopiedFolderChange
			? [
					{
						value: NO_OUTBOUND,
						label: daemons_offline_noOutbound(),
						tooltip: daemons_offline_noOutboundTooltip()
					}
				]
			: [])
	]);

	function select(value: string) {
		onCopiedFolderChange?.(value === NO_OUTBOUND);
		onOfflineChange(value === AIR_GAPPED);
	}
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
		selected={copiedFolder ? NO_OUTBOUND : offline ? AIR_GAPPED : 'online'}
		onchange={select}
		size="md"
	/>
</div>

<!--
	An unconfirmed host's notice in the topology inspector, with a way to resolve it. Resolve hands
	off to the Hosts tab, where the resolve modal lives, with a way back to the map. The host's row
	below carries its edit pencil.
-->
<script lang="ts">
	import UnconfirmedNotice from '#lib/shared/components/confirmation/UnconfirmedNotice.svelte';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import type { Host } from '../types/base';
	import { hosts_resolveUnconfirmed } from '#lib/paraglide/messages.js';

	let {
		host,
		editable = true
	}: {
		host: Pick<Host, 'id' | 'source'> & Record<string, unknown>;
		editable?: boolean;
	} = $props();

	function resolve() {
		window.location.hash = 'hosts';
		openModal('unconfirmed-host', { id: host.id, returnUrl: window.location.href });
	}
</script>

<UnconfirmedNotice
	entity={host}
	resolveLabel={hosts_resolveUnconfirmed()}
	onResolve={editable ? resolve : undefined}
/>

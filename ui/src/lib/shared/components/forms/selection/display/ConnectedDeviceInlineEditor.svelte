<!--
	Picks which of the connected device's interfaces the link ends on, or none ("Any interface"),
	the way `PortBindingInlineEditor` picks a binding's port.
-->
<script lang="ts" module>
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import type { EntityDisplayComponent } from '../types';
	import { InterfaceDisplay } from './InterfaceDisplay.svelte';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import {
		hosts_interfaces_anyInterface,
		hosts_interfaces_discoveryAlreadyConnects,
		hosts_interfaces_interfaceAlreadyConnected
	} from '#lib/paraglide/messages.js';

	/** One of the device's interfaces, or `null` for the device as a whole. */
	type FarEnd = { id: string; iface: Interface | null };

	/** What the port's discovered links rule out, apart from this row's own choice. */
	type FarEndContext = { anyTaken: boolean; taken: Set<string> };

	function refusal(end: FarEnd, context: FarEndContext): string | null {
		if (!end.iface) return context.anyTaken ? hosts_interfaces_discoveryAlreadyConnects() : null;
		return context.taken.has(end.id) ? hosts_interfaces_interfaceAlreadyConnected() : null;
	}

	const FarEndDisplay: EntityDisplayComponent<FarEnd, FarEndContext> = {
		getId: (end) => end.id,
		getLabel: (end) =>
			end.iface ? InterfaceDisplay.getLabel(end.iface) : hosts_interfaces_anyInterface(),
		getDescription: (end) =>
			end.iface ? InterfaceDisplay.getDescription!(end.iface, undefined) : '',
		getIcon: () => entities.getIconComponent('Interface'),
		getIconColor: () => entities.getColorHelper('Interface').icon,
		getDisabled: (end, context) => !!refusal(end, context),
		getDisabledReason: (end, context) => refusal(end, context),
		getDisabledClickable: () => false
	};
</script>

<script lang="ts">
	import type { ConnectedDevice } from '#lib/features/hosts/types/base.ts';
	import { useHostInterfacesQuery } from '#lib/features/interfaces/queries.ts';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import { hosts_interfaces_connectedDeviceInterface } from '#lib/paraglide/messages.js';
	import type { ConnectedDeviceDisplayContext } from './ConnectedDeviceDisplay.svelte';

	interface Props {
		binding: ConnectedDevice;
		onUpdate?: (updates: Partial<ConnectedDevice>) => void;
		/** The row's list context, which names the far interfaces the port already links. */
		context?: ConnectedDeviceDisplayContext;
	}

	let { binding, onUpdate = () => {}, context }: Props = $props();

	// Discovery's links to this device, never this row's own choice: an entry saved before
	// discovery reached it keeps its selection, and the "Discovered too" tag says so.
	let farEndContext: FarEndContext = $derived.by(() => {
		const links = (context?.discoveredLinks ?? []).filter((l) => l.host_id === binding.host_id);
		return {
			anyTaken: links.length > 0 && binding.interface_id !== null,
			taken: new Set(
				links.flatMap((l) =>
					l.interface_id && l.interface_id !== binding.interface_id ? [l.interface_id] : []
				)
			)
		};
	});

	const interfacesQuery = useHostInterfacesQuery(() => binding.host_id);
	let options: FarEnd[] = $derived([
		{ id: '', iface: null },
		...(interfacesQuery.data ?? []).map((iface) => ({ id: iface.id, iface }))
	]);

	// Shown at once, before the parent hands back the updated row.
	let selected = $derived(binding.interface_id ?? '');
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="flex-1" onclick={(e) => e.stopPropagation()}>
	<div class="mb-1 block text-xs font-medium text-secondary">
		{hosts_interfaces_connectedDeviceInterface()}
	</div>
	<RichSelect
		selectedValue={selected}
		{options}
		displayComponent={FarEndDisplay}
		getOptionContext={() => farEndContext}
		onSelect={(value) => {
			selected = value;
			onUpdate({ interface_id: value || null });
		}}
	/>
</div>

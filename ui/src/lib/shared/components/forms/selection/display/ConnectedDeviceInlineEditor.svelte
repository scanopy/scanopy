<!--
	Picks which of the connected device's interfaces the link ends on, or none ("Any interface"),
	the way `PortBindingInlineEditor` picks a binding's port.
-->
<script lang="ts" module>
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import type { EntityDisplayComponent } from '../types';
	import { InterfaceDisplay } from './InterfaceDisplay.svelte';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import { hosts_interfaces_anyInterface } from '#lib/paraglide/messages.js';

	/** One of the device's interfaces, or `null` for the device as a whole. */
	type FarEnd = { id: string; iface: Interface | null };

	const FarEndDisplay: EntityDisplayComponent<FarEnd, undefined> = {
		getId: (end) => end.id,
		getLabel: (end) =>
			end.iface ? InterfaceDisplay.getLabel(end.iface) : hosts_interfaces_anyInterface(),
		getDescription: (end) =>
			end.iface ? InterfaceDisplay.getDescription!(end.iface, undefined) : '',
		getIcon: () => entities.getIconComponent('Interface'),
		getIconColor: () => entities.getColorHelper('Interface').icon
	};
</script>

<script lang="ts">
	import { untrack } from 'svelte';
	import type { ConnectedDevice } from '#lib/features/hosts/types/base.ts';
	import { useHostInterfacesQuery } from '#lib/features/interfaces/queries.ts';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import { hosts_interfaces_connectedDeviceInterface } from '#lib/paraglide/messages.js';

	interface Props {
		binding: ConnectedDevice;
		onUpdate?: (updates: Partial<ConnectedDevice>) => void;
	}

	let { binding, onUpdate = () => {} }: Props = $props();

	const interfacesQuery = useHostInterfacesQuery(() => binding.host_id);
	let options: FarEnd[] = $derived([
		{ id: '', iface: null },
		...(interfacesQuery.data ?? []).map((iface) => ({ id: iface.id, iface }))
	]);

	// Shown at once, before the parent hands back the updated row.
	let selected = $state(untrack(() => binding.interface_id ?? ''));
	$effect(() => {
		selected = binding.interface_id ?? '';
	});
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
		onSelect={(value) => {
			selected = value;
			onUpdate({ interface_id: value || null });
		}}
	/>
</div>

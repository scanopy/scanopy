<script lang="ts">
	import type { ConnectedDevice, Interface } from '#lib/features/hosts/types/base.ts';
	import ListConfigEditor from '#lib/shared/components/forms/selection/ListConfigEditor.svelte';
	import ListManager from '#lib/shared/components/forms/selection/ListManager.svelte';
	import EntityConfigEmpty from '#lib/shared/components/forms/EntityConfigEmpty.svelte';
	import { InterfaceDisplay } from '#lib/shared/components/forms/selection/display/InterfaceDisplay.svelte';
	import { InterfaceTypeDisplay } from '#lib/shared/components/forms/selection/display/InterfaceTypeDisplay.svelte';
	import InterfaceConfigPanel from './InterfaceConfigPanel.svelte';
	import { v4 as uuidv4 } from 'uuid';
	import {
		hosts_interfaces_addPlaceholder,
		hosts_interfaces_discoveredCannotRemove,
		hosts_interfaces_emptySubtitle,
		hosts_noInterfaces,
		hosts_interfaces_selectToView,
		hosts_interfaces_subtitle,
		common_interfaces
	} from '#lib/paraglide/messages.js';
	import EntityMetadataSection from '#lib/shared/components/forms/EntityMetadataSection.svelte';
	import { interfaceIntegrationsList, interfaceTypes } from '#lib/shared/stores/metadata.ts';
	import { disabledWhen } from '#lib/shared/components/data/types.ts';

	interface Props {
		interfaces: Interface[];
		hostId: string;
		siteId: string;
		/** Stages the host's interface list, saved with the host. */
		onChange: (interfaces: Interface[]) => void;
		/** The staged connected devices, by interface id. Null until a person changes one. */
		connectedDevices: Record<string, ConnectedDevice[]> | null;
		/** Stages one interface's connected devices, saved with the host. */
		onConnectedDevicesChange: (interfaceId: string, devices: ConnectedDevice[]) => void;
		targetEntityId?: string | null;
	}

	let {
		interfaces,
		hostId,
		siteId,
		onChange,
		connectedDevices,
		onConnectedDevicesChange,
		targetEntityId = $bindable(null)
	}: Props = $props();

	// Sorted by if_index, with ports that never had one read sorting last.
	let sortedInterfaces = $derived(
		[...interfaces].sort((a, b) => (a.if_index ?? Infinity) - (b.if_index ?? Infinity))
	);

	// A person can add a port no scan reports: the Wi-Fi radio of an access point that answers
	// neither SNMP nor LLDP, or a wired port on a device nothing walks.
	let addableTypes = $derived(interfaceTypes.getItems());

	function handleAdd(typeId: string) {
		const interfaceType = interfaceTypes.getItem(typeId);
		if (!interfaceType) return;
		const now = new Date().toISOString();
		const added: Interface = {
			id: uuidv4(), // Temp ID for form - the server creates it with this id
			host_id: hostId,
			site_id: siteId,
			if_name: interfaceTypes.getName(interfaceType.id),
			if_type: interfaceType.metadata.if_type,
			interface_source: 'Manual',
			created_at: now,
			updated_at: now
		};
		onChange([...interfaces, added]);
	}

	// An edit to an interface a person made, from its panel. The server-computed name no longer
	// matches the edited fields, so it is cleared and the label follows the published order.
	function handleUpdate(updated: Interface) {
		const staged = { ...updated, display_name: null };
		onChange(interfaces.map((i) => (i.id === staged.id ? staged : i)));
	}

	function handleRemove(index: number) {
		const removed = sortedInterfaces[index];
		onChange(interfaces.filter((i) => i.id !== removed.id));
	}
</script>

<div class="flex min-h-0 flex-1 flex-col">
	<ListConfigEditor items={sortedInterfaces} bind:targetEntityId>
		<svelte:fragment slot="list" let:items let:onEdit let:highlightedIndex>
			<ListManager
				label={common_interfaces({ count: items.length })}
				helpText={hosts_interfaces_subtitle()}
				placeholder={hosts_interfaces_addPlaceholder()}
				emptyMessage={hosts_noInterfaces()}
				{items}
				itemClickAction="edit"
				allowReorder={false}
				allowDuplicates={true}
				options={addableTypes}
				itemDisplayComponent={InterfaceDisplay}
				optionDisplayComponent={InterfaceTypeDisplay}
				itemRemoveUnavailable={(item) =>
					disabledWhen(
						item.interface_source !== 'Manual',
						hosts_interfaces_discoveredCannotRemove()
					)}
				onAdd={handleAdd}
				onRemove={handleRemove}
				{onEdit}
				{highlightedIndex}
			/>
		</svelte:fragment>

		<svelte:fragment slot="config" let:selectedItem>
			{#if selectedItem}
				<InterfaceConfigPanel
					iface={selectedItem}
					onUpdate={handleUpdate}
					connectedDevices={connectedDevices?.[selectedItem.id] ?? null}
					onConnectedDevicesChange={(devices) => onConnectedDevicesChange(selectedItem.id, devices)}
				/>
			{:else if interfaces.length === 0}
				<EntityConfigEmpty
					title={hosts_noInterfaces()}
					subtitle={hosts_interfaces_emptySubtitle({ integrations: interfaceIntegrationsList() })}
				/>
			{:else}
				<EntityConfigEmpty
					title={hosts_noInterfaces()}
					subtitle={hosts_interfaces_selectToView()}
				/>
			{/if}
		</svelte:fragment>
	</ListConfigEditor>

	<EntityMetadataSection entities={interfaces} />
</div>

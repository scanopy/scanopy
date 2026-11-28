<script lang="ts">
	import { useQueryClient } from '@tanstack/svelte-query';
	import { queryKeys } from '#lib/api/query-client.ts';
	import type { ConnectedDevice, Interface, IPAddress } from '#lib/features/hosts/types/base.ts';
	import { getSubnetByIdFromCache } from '#lib/features/subnets/queries.ts';
	import { useInterfaceNeighboursQuery } from '#lib/features/interfaces/queries.ts';
	import ConfigHeader from '#lib/shared/components/forms/config/ConfigHeader.svelte';
	import InterfaceDetailsCard from '#lib/features/hosts/components/InterfaceDetailsCard.svelte';
	import InterfaceConnectedDevice from './InterfaceConnectedDevice.svelte';
	import ManualInterfaceFields from './ManualInterfaceFields.svelte';
	import { interfaceDisplayName } from '#lib/features/hosts/interface-display-name.ts';
	import { hosts_interfaces_index } from '#lib/paraglide/messages.js';

	interface Props {
		iface: Interface;
		/** Stages an edit to an interface a person made. */
		onUpdate: (updated: Interface) => void;
		/** This interface's staged connected devices, or null when unchanged. */
		connectedDevices: ConnectedDevice[] | null;
		onConnectedDevicesChange: (devices: ConnectedDevice[]) => void;
	}

	let { iface, onUpdate, connectedDevices, onConnectedDevicesChange }: Props = $props();

	const queryClient = useQueryClient();

	// Linked IPAddress + Subnet resolution
	let linkedIpAddress = $derived.by(() => {
		if (!iface.ip_address_id) return null;
		const allIpAddresses = queryClient.getQueryData<IPAddress[]>(queryKeys.ipAddresses.all) ?? [];
		return allIpAddresses.find((i) => i.id === iface.ip_address_id) ?? null;
	});

	let linkedSubnet = $derived.by(() => {
		if (!linkedIpAddress) return null;
		return getSubnetByIdFromCache(queryClient, linkedIpAddress.subnet_id);
	});

	// The interface's resolved neighbours, which the plain host and interface responses this modal
	// reads from cache don't carry, so the panel reads them for this one interface.
	// An interface a person just added in this form has no row yet, and so no neighbours.
	let isSaved = $derived(
		(queryClient.getQueryData<Interface[]>(queryKeys.interfaces.all) ?? []).some(
			(i) => i.id === iface.id
		)
	);
	const neighboursQuery = useInterfaceNeighboursQuery(
		() => iface.id,
		() => isSaved
	);
</script>

<div class="space-y-6">
	<ConfigHeader
		title={interfaceDisplayName(iface)}
		subtitle={iface.if_index == null ? null : hosts_interfaces_index({ index: iface.if_index })}
	/>

	{#if iface.interface_source === 'Manual'}
		{#key iface.id}
			<ManualInterfaceFields {iface} {onUpdate} />
		{/key}
	{/if}

	<InterfaceDetailsCard
		{iface}
		{linkedIpAddress}
		{linkedSubnet}
		editedFields={iface.interface_source === 'Manual' ? ['if_name', 'if_descr', 'if_type'] : []}
		showNeighbours={false}
	/>

	<InterfaceConnectedDevice
		{iface}
		neighbours={neighboursQuery.data}
		staged={connectedDevices}
		onChange={onConnectedDevicesChange}
	/>
</div>

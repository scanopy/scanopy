<script lang="ts">
	import { useQueryClient } from '@tanstack/svelte-query';
	import { queryKeys } from '#lib/api/query-client.ts';
	import type { ConnectedDevice, Interface, IPAddress } from '#lib/features/hosts/types/base.ts';
	import { getSubnetByIdFromCache } from '#lib/features/subnets/queries.ts';
	import { useInterfaceNeighboursQuery } from '#lib/features/interfaces/queries.ts';
	import ConfigHeader from '#lib/shared/components/forms/config/ConfigHeader.svelte';
	import CollapsibleCard from '#lib/shared/components/data/CollapsibleCard.svelte';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import InterfaceDetailsCard from '#lib/features/hosts/components/InterfaceDetailsCard.svelte';
	import InterfaceConnectedDevice from './InterfaceConnectedDevice.svelte';
	import ManualInterfaceFields from './ManualInterfaceFields.svelte';
	import { interfaceDisplayName } from '#lib/features/hosts/interface-display-name.ts';
	import {
		hosts_interfaces_cdpNeighbor,
		hosts_interfaces_cdpNeighborNumbered,
		hosts_interfaces_index,
		hosts_interfaces_lldpNeighbor,
		hosts_interfaces_lldpNeighborNumbered,
		hosts_interfaces_managementAddress,
		hosts_interfaces_portId,
		hosts_interfaces_remoteAddress,
		hosts_interfaces_remoteDevice,
		hosts_interfaces_remotePlatform,
		hosts_interfaces_remotePort,
		hosts_interfaces_remoteSystemName,
		hosts_snmp_chassisId,
		hosts_snmp_sysDescr
	} from '#lib/paraglide/messages.js';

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

	// GH #701: neighbour resolution and raw LLDP/CDP evidence both moved off `Interface` (see
	// `InterfaceNeighborRow`/`InterfaceNeighborCandidate`). The plain host/interface CRUD responses
	// this modal otherwise reads from cache carry neither, so this admin/debug panel reads them for
	// this one interface.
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

	let candidates = $derived(neighboursQuery.data?.candidates ?? []);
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
	/>

	<InterfaceConnectedDevice
		{iface}
		neighbours={neighboursQuery.data}
		staged={connectedDevices}
		onChange={onConnectedDevicesChange}
	/>

	<!-- Raw LLDP/CDP evidence: one candidate per distinct record heard on this port (GH #701),
	     including still-unresolved ones. Each gets its own CDP + LLDP pair of sections, numbered
	     once there is more than one to tell apart. -->
	{#each candidates as candidate, i (candidate.id)}
		{@const evidence = candidate.base.evidence}
		{@const number = i + 1}
		<CollapsibleCard
			title={candidates.length > 1
				? hosts_interfaces_cdpNeighborNumbered({ number })
				: hosts_interfaces_cdpNeighbor()}
			expanded={false}
		>
			<InfoRow label={hosts_interfaces_remoteDevice()}>{evidence.cdp_device_id || '-'}</InfoRow>
			<InfoRow label={hosts_interfaces_remotePort()}>{evidence.cdp_port_id || '-'}</InfoRow>
			<InfoRow label={hosts_interfaces_remoteAddress()} mono>{evidence.cdp_address || '-'}</InfoRow>
			<InfoRow label={hosts_interfaces_remotePlatform()}>{evidence.cdp_platform || '-'}</InfoRow>
		</CollapsibleCard>

		<CollapsibleCard
			title={candidates.length > 1
				? hosts_interfaces_lldpNeighborNumbered({ number })
				: hosts_interfaces_lldpNeighbor()}
			expanded={false}
		>
			<InfoRow label={hosts_snmp_chassisId()} mono>{evidence.lldp_chassis_id?.value || '-'}</InfoRow
			>
			<InfoRow label={hosts_interfaces_portId()} mono>{evidence.lldp_port_id?.value || '-'}</InfoRow
			>
			<InfoRow label={hosts_interfaces_remoteSystemName()}>{evidence.lldp_sys_name || '-'}</InfoRow>
			<InfoRow label={hosts_interfaces_remotePort()}>{evidence.lldp_port_desc || '-'}</InfoRow>
			<InfoRow label={hosts_interfaces_managementAddress()} mono
				>{evidence.lldp_mgmt_addr || '-'}</InfoRow
			>
			<InfoRow label={hosts_snmp_sysDescr()}>{evidence.lldp_sys_desc || '-'}</InfoRow>
		</CollapsibleCard>
	{:else}
		<CollapsibleCard title={hosts_interfaces_cdpNeighbor()} expanded={false}>
			<InfoRow label={hosts_interfaces_remoteDevice()}>-</InfoRow>
			<InfoRow label={hosts_interfaces_remotePort()}>-</InfoRow>
			<InfoRow label={hosts_interfaces_remoteAddress()} mono>-</InfoRow>
			<InfoRow label={hosts_interfaces_remotePlatform()}>-</InfoRow>
		</CollapsibleCard>

		<CollapsibleCard title={hosts_interfaces_lldpNeighbor()} expanded={false}>
			<InfoRow label={hosts_snmp_chassisId()} mono>-</InfoRow>
			<InfoRow label={hosts_interfaces_portId()} mono>-</InfoRow>
			<InfoRow label={hosts_interfaces_remoteSystemName()}>-</InfoRow>
			<InfoRow label={hosts_interfaces_remotePort()}>-</InfoRow>
			<InfoRow label={hosts_interfaces_managementAddress()} mono>-</InfoRow>
			<InfoRow label={hosts_snmp_sysDescr()}>-</InfoRow>
		</CollapsibleCard>
	{/each}
</div>

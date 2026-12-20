<!--
	Every device at the other end of this interface's link, as a list like a service's bindings.
	Devices discovery found (LLDP, CDP, the forwarding table) are listed with how they are known and
	can't be removed: the next scan would find them again. A person adds a device from the site,
	picks which of its interfaces the link ends on, or removes one they set. Those changes are
	staged and saved with the host.
-->
<script lang="ts">
	import { v4 as uuidv4 } from 'uuid';
	import { useQueryClient } from '@tanstack/svelte-query';
	import { queryKeys } from '#lib/api/query-client.ts';
	import type { components } from '#lib/api/schema';
	import type {
		ConnectedDevice,
		Host,
		Interface,
		IPAddress
	} from '#lib/features/hosts/types/base.ts';
	import { useHostPicker } from '#lib/features/hosts/host-picker.svelte.ts';
	import { useHostsByIds } from '#lib/features/hosts/queries.ts';
	import {
		useInterfacesByIds,
		useInterfacesOfHosts,
		type InterfaceNeighbours
	} from '#lib/features/interfaces/queries.ts';
	import ListManager from '#lib/shared/components/forms/selection/ListManager.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import {
		ConnectedDeviceDisplay,
		discoveryLinks,
		type ConnectedDeviceItem,
		type ConnectedDeviceWarning,
		type DiscoveredLink
	} from '#lib/shared/components/forms/selection/display/ConnectedDeviceDisplay.svelte';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import { disabledWhen, hiddenWhen } from '#lib/shared/components/data/types.ts';
	import { deviceTypes } from '#lib/shared/stores/metadata.ts';
	import {
		hosts_interfaces_connectedDevice,
		hosts_interfaces_connectedDeviceHelp,
		hosts_interfaces_deviceAlreadySet,
		hosts_interfaces_discoveredNeighborCannotRemove,
		hosts_interfaces_discoveryAlreadyConnects,
		hosts_interfaces_farEndNeighborEditThere,
		hosts_interfaces_selectDevice,
		hosts_interfaces_warningAlsoDiscovered,
		hosts_interfaces_warningAlsoDiscoveredTag,
		hosts_interfaces_warningNotInForwardingTable,
		hosts_interfaces_warningNotInForwardingTableTag,
		hosts_interfaces_warningPortDown,
		hosts_interfaces_warningPortDownTag
	} from '#lib/paraglide/messages.js';

	type ManualNeighbourWarningType = components['schemas']['ManualNeighbourWarningType'];

	interface Props {
		iface: Interface;
		/** What is stored for this interface. Undefined for an interface not saved yet. */
		neighbours: InterfaceNeighbours | undefined;
		/** The staged person-set devices, or null when they are unchanged. */
		staged: ConnectedDevice[] | null;
		onChange: (devices: ConnectedDevice[]) => void;
	}

	let { iface, neighbours, staged, onChange }: Props = $props();

	let rows = $derived(neighbours?.neighbours ?? []);
	// Links only the far device reports, listed with the discovered ones and changed on that device.
	let farEndRows = $derived(neighbours?.far_end_neighbours ?? []);
	const rowFarInterfacesQuery = useInterfacesByIds(() =>
		[...rows, ...farEndRows].flatMap((row) =>
			row.neighbor.type === 'Interface' ? [row.neighbor.id] : []
		)
	);
	// Each stored row as the device at its far end. A row naming an interface not loaded yet waits.
	function asDevice(row: (typeof rows)[number]): ConnectedDevice | null {
		if (row.neighbor.type === 'Host') {
			return { id: row.id, host_id: row.neighbor.id, interface_id: null };
		}
		const farId = row.neighbor.id;
		const far = (rowFarInterfacesQuery.data ?? []).find((i) => i.id === farId);
		return far ? { id: row.id, host_id: far.host_id, interface_id: far.id } : null;
	}

	let discovered: ConnectedDeviceItem[] = $derived(
		[
			...rows.filter((row) => row.source !== 'Manual').map((row) => ({ row, far_end: false })),
			...farEndRows.map((row) => ({ row, far_end: true }))
		].flatMap(({ row, far_end }) => {
			const device = asDevice(row);
			const protocol =
				neighbours?.neighbour_protocols?.find((p) => p.neighbour_id === row.id)?.protocol ?? null;
			return device ? [{ ...device, protocol, source: row.source, far_end }] : [];
		})
	);
	let storedManual: ConnectedDevice[] = $derived(
		rows.flatMap((row) => {
			if (row.source !== 'Manual') return [];
			const device = asDevice(row);
			return device ? [device] : [];
		})
	);
	let manual = $derived(staged ?? storedManual);
	let items: ConnectedDeviceItem[] = $derived([
		...discovered,
		...manual.map((device) => ({
			...device,
			protocol: 'Manual' as const,
			source: 'Manual' as const
		}))
	]);
	// What discovery links on this port. A person's entry can't repeat it: the device with "Any
	// interface", or the same interface. The server refuses the same (`discovery_covers`).
	let discoveredLinks: DiscoveredLink[] = $derived(
		discovered.map((d) => ({ host_id: d.host_id, interface_id: d.interface_id ?? null }))
	);
	const discoveredHostInterfaces = useInterfacesOfHosts(() => [
		...new Set(discovered.map((d) => d.host_id))
	]);
	// The first of the device's interfaces discovery doesn't link here. Undefined while its
	// interfaces load, null when discovery links every one.
	function freeInterfaceOf(hostId: string): string | null | undefined {
		if (!discoveryLinks(discoveredLinks, hostId)) return null;
		const loaded = discoveredHostInterfaces.data;
		if (!loaded) return undefined;
		const taken = new Set(
			discoveredLinks.filter((l) => l.host_id === hostId).map((l) => l.interface_id)
		);
		return loaded.find((i) => i.host_id === hostId && !taken.has(i.id))?.id ?? null;
	}

	const queryClient = useQueryClient();

	// Names for each listed device and its interface.
	const hostsQuery = useHostsByIds(() => [...new Set(items.map((d) => d.host_id))]);
	const farInterfacesQuery = useInterfacesByIds(() =>
		items.flatMap((d) => (d.interface_id ? [d.interface_id] : []))
	);

	// The row sits in the port's own list and names its device, so the copy says "the port" and
	// "this device". A port's display name is often its description, such as the device it serves,
	// which would misread here.
	function rowWarning(warning: ManualNeighbourWarningType): ConnectedDeviceWarning {
		switch (warning) {
			case 'PortDown':
				return {
					tag: hosts_interfaces_warningPortDownTag(),
					remedy: hosts_interfaces_warningPortDown()
				};
			case 'NotInForwardingTable':
				return {
					tag: hosts_interfaces_warningNotInForwardingTableTag(),
					remedy: hosts_interfaces_warningNotInForwardingTable()
				};
			case 'AlsoDiscovered':
				return {
					tag: hosts_interfaces_warningAlsoDiscoveredTag(),
					remedy: hosts_interfaces_warningAlsoDiscovered()
				};
		}
	}

	// The device picker pages through the port's site. The port's own host is left out: a device
	// is never at the other end of its own cable.
	const hostPicker = useHostPicker(() => ({ siteId: iface.site_id }));
	let hostOptions = $derived(hostPicker.options.filter((host) => host.id !== iface.host_id));

	let knownHosts: Host[] = $derived([...(hostsQuery.data ?? []), ...hostOptions]);
	let warnings = $derived(
		new Map(
			items.map((device) => [
				device.id,
				(neighbours?.manual_neighbour_warnings ?? [])
					.filter((w) => w.neighbour_id === device.id)
					.map((w) => rowWarning(w.warning_type))
			])
		)
	);

	// Devices grouped by what they are, the groups in alphabetical order.
	// A device is set once per port, and not where discovery already links every interface it has.
	function addRefusal(host: Host): string | null {
		if (manual.some((d) => d.host_id === host.id)) return hosts_interfaces_deviceAlreadySet();
		if (discoveryLinks(discoveredLinks, host.id) && freeInterfaceOf(host.id) === null) {
			return hosts_interfaces_discoveryAlreadyConnects();
		}
		return null;
	}
	const DeviceByTypeDisplay: EntityDisplayComponent<Host, ReturnType<typeof hostPicker.context>> = {
		...HostDisplay,
		getCategory: (host) => deviceTypes.getName(host.device_type ?? 'Unidentified'),
		getDisabled: (host, context) =>
			!!addRefusal(host) || (HostDisplay.getDisabled?.(host, context) ?? false),
		getDisabledReason: (host, context) =>
			addRefusal(host) ?? HostDisplay.getDisabledReason?.(host, context) ?? null,
		getDisabledClickable: () => false
	};

	// A device discovery already links here starts on an interface discovery doesn't link.
	function add(hostId: string) {
		const start = freeInterfaceOf(hostId);
		if (start === undefined) return;
		if (start === null && discoveryLinks(discoveredLinks, hostId)) return;
		onChange([...manual, { id: uuidv4(), host_id: hostId, interface_id: start }]);
	}

	function update(item: ConnectedDeviceItem, updates: Partial<ConnectedDevice>) {
		onChange(manual.map((d) => (d.id === item.id ? { ...d, ...updates } : d)));
	}

	// A person changes only the devices set on this port. One set on the far device is changed there.
	function isEditable(item: ConnectedDeviceItem): boolean {
		return item.source === 'Manual' && !item.far_end;
	}
	function lockedReason(item: ConnectedDeviceItem): string {
		return item.far_end && item.source === 'Manual'
			? hosts_interfaces_farEndNeighborEditThere()
			: hosts_interfaces_discoveredNeighborCannotRemove();
	}

	function remove(index: number) {
		const removed = items[index];
		onChange(manual.filter((d) => d.id !== removed.id));
	}
</script>

<ListManager
	label={hosts_interfaces_connectedDevice()}
	helpText={hosts_interfaces_connectedDeviceHelp()}
	placeholder={hosts_interfaces_selectDevice()}
	{items}
	options={hostOptions}
	optionDisplayComponent={DeviceByTypeDisplay}
	itemDisplayComponent={ConnectedDeviceDisplay}
	getOptionContext={() => hostPicker.context()}
	getItemContext={() => ({
		hosts: knownHosts,
		interfaces: farInterfacesQuery.data ?? [],
		ipAddresses: queryClient.getQueryData<IPAddress[]>(queryKeys.ipAddresses.all) ?? [],
		warnings,
		discoveredLinks
	})}
	showSearch={true}
	onSearchChange={hostPicker.onSearchChange}
	onLoadMore={hostPicker.onLoadMore}
	hasMore={hostPicker.hasMore}
	loading={hostPicker.loading}
	allowDuplicates={true}
	allowReorder={false}
	allowItemEdit={true}
	allowItemRemove={true}
	itemClickAction={null}
	itemEditUnavailable={(item) => hiddenWhen(!isEditable(item), lockedReason(item))}
	itemRemoveUnavailable={(item) => disabledWhen(!isEditable(item), lockedReason(item))}
	onAdd={add}
	onRemove={remove}
	onItemUpdate={(item, _index, updates) => update(item, updates)}
/>

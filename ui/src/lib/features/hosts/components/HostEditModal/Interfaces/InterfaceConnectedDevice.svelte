<script lang="ts">
	import { createForm } from '@tanstack/svelte-form';
	import { AlertTriangle, Trash2 } from '@lucide/svelte';
	import type { components } from '#lib/api/schema';
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import { hostDisplayName } from '#lib/features/hosts/host-display-name.ts';
	import { interfaceDisplayName } from '#lib/features/hosts/interface-display-name.ts';
	import { useHostPicker } from '#lib/features/hosts/host-picker.svelte.ts';
	import { useHostsByIds } from '#lib/features/hosts/queries.ts';
	import {
		useHostInterfacesQuery,
		useInterfacesByIds,
		useRemoveInterfaceNeighbourMutation,
		useSetInterfaceNeighbourMutation,
		type InterfaceNeighbours
	} from '#lib/features/interfaces/queries.ts';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import RichSelect from '#lib/shared/components/forms/selection/RichSelect.svelte';
	import SelectInput from '#lib/shared/components/forms/input/SelectInput.svelte';
	import CollapsibleCard from '#lib/shared/components/data/CollapsibleCard.svelte';
	import {
		common_remove,
		hosts_interfaces_anyInterface,
		hosts_interfaces_connectedDevice,
		hosts_interfaces_connectedDeviceHelp,
		hosts_interfaces_connectedDeviceInterface,
		hosts_interfaces_connectedDeviceSetManually,
		hosts_interfaces_selectDevice,
		hosts_interfaces_setConnectedDevice,
		hosts_interfaces_warningConflictingAdjacency,
		hosts_interfaces_warningNotInForwardingTable,
		hosts_interfaces_warningPortDown
	} from '#lib/paraglide/messages.js';

	type ManualNeighbourWarningType = components['schemas']['ManualNeighbourWarningType'];

	interface Props {
		iface: Interface;
		neighbours: InterfaceNeighbours | undefined;
	}

	let { iface, neighbours }: Props = $props();

	const setNeighbour = useSetInterfaceNeighbourMutation();
	const removeNeighbour = useRemoveInterfaceNeighbourMutation();

	// The rows a person set. Discovered rows are shown by the details card above and can't be
	// removed: the next scan would resolve them again.
	let manualRows = $derived(
		(neighbours?.neighbours ?? []).filter((row) => row.source === 'Manual')
	);
	let warnings = $derived(neighbours?.manual_neighbour_warnings ?? []);

	const farInterfacesQuery = useInterfacesByIds(() =>
		manualRows.flatMap((row) => (row.neighbor.type === 'Interface' ? [row.neighbor.id] : []))
	);
	let farInterfaces = $derived(farInterfacesQuery.data ?? []);
	const farHostsQuery = useHostsByIds(() => [
		...new Set(
			manualRows.flatMap((row) => {
				if (row.neighbor.type === 'Host') return [row.neighbor.id];
				const neighborId = row.neighbor.id;
				const far = farInterfaces.find((i) => i.id === neighborId);
				return far ? [far.host_id] : [];
			})
		)
	]);

	let rows = $derived(
		manualRows.map((row) => {
			const neighborId = row.neighbor.id;
			const farInterface =
				row.neighbor.type === 'Interface'
					? (farInterfaces.find((i) => i.id === neighborId) ?? null)
					: null;
			const hostId = row.neighbor.type === 'Host' ? neighborId : farInterface?.host_id;
			const host = (farHostsQuery.data ?? []).find((h) => h.id === hostId) ?? null;
			return {
				id: row.id,
				deviceName: host ? hostDisplayName(host) : '',
				interfaceName: farInterface ? interfaceDisplayName(farInterface) : null,
				warnings: warnings.filter((w) => w.neighbour_id === row.id).map((w) => w.warning_type)
			};
		})
	);

	function warningText(warning: ManualNeighbourWarningType, deviceName: string): string {
		switch (warning) {
			case 'PortDown':
				return hosts_interfaces_warningPortDown();
			case 'NotInForwardingTable':
				return hosts_interfaces_warningNotInForwardingTable({ device: deviceName });
			case 'ConflictingAdjacency':
				return hosts_interfaces_warningConflictingAdjacency();
		}
	}

	// The device picker pages through the port's site. The port's own host is left out: a device
	// is never at the other end of its own cable.
	const hostPicker = useHostPicker(() => ({ siteId: iface.site_id }));
	let hostOptions = $derived(hostPicker.options.filter((host) => host.id !== iface.host_id));

	// Source of truth for the selected device, since a programmatic form update doesn't re-render
	// (TanStack Form + Svelte 5).
	let selectedHostId = $state<string | null>(null);
	const hostInterfacesQuery = useHostInterfacesQuery(() => selectedHostId);
	let interfaceOptions = $derived([
		{ value: '', label: hosts_interfaces_anyInterface() },
		...(hostInterfacesQuery.data ?? []).map((i) => ({
			value: i.id,
			label: interfaceDisplayName(i)
		}))
	]);

	const form = createForm(() => ({
		defaultValues: { host_id: '', interface_id: '' },
		onSubmit: async ({ value }) => {
			await setNeighbour.mutateAsync({
				interfaceId: iface.id,
				body: { host_id: value.host_id, interface_id: value.interface_id || null }
			});
			form.reset();
			selectedHostId = null;
		}
	}));
</script>

<CollapsibleCard title={hosts_interfaces_connectedDevice()} expanded={manualRows.length > 0}>
	<div class="space-y-4">
		<p class="text-sm text-secondary">{hosts_interfaces_connectedDeviceHelp()}</p>

		{#each rows as row (row.id)}
			<div class="card flex items-start justify-between gap-3 p-3">
				<div class="min-w-0 space-y-1">
					<div class="text-sm font-medium text-primary">
						{row.deviceName}{#if row.interfaceName}<span class="text-secondary">
								· {row.interfaceName}</span
							>{/if}
					</div>
					<div class="text-xs text-tertiary">{hosts_interfaces_connectedDeviceSetManually()}</div>
					{#each row.warnings as warning (warning)}
						<div class="flex items-center gap-1 text-xs text-warning">
							<AlertTriangle class="h-3 w-3 shrink-0" />
							<span>{warningText(warning, row.deviceName)}</span>
						</div>
					{/each}
				</div>
				<button
					type="button"
					class="btn-icon-danger shrink-0"
					aria-label={common_remove()}
					disabled={removeNeighbour.isPending}
					onclick={() => removeNeighbour.mutate({ interfaceId: iface.id, neighbourId: row.id })}
				>
					<Trash2 class="h-4 w-4" />
				</button>
			</div>
		{/each}

		<form.Field name="host_id">
			{#snippet children(field)}
				<RichSelect
					label={hosts_interfaces_connectedDevice()}
					placeholder={hosts_interfaces_selectDevice()}
					selectedValue={selectedHostId}
					options={hostOptions}
					showSearch={true}
					displayComponent={HostDisplay}
					onSearchChange={hostPicker.onSearchChange}
					onLoadMore={hostPicker.onLoadMore}
					hasMore={hostPicker.hasMore}
					loading={hostPicker.loading}
					getOptionContext={() => hostPicker.context()}
					onSelect={(value) => {
						selectedHostId = value;
						field.handleChange(value);
						form.setFieldValue('interface_id', '');
					}}
				/>
			{/snippet}
		</form.Field>

		{#if selectedHostId}
			{#key selectedHostId}
				<form.Field name="interface_id">
					{#snippet children(field)}
						<SelectInput
							label={hosts_interfaces_connectedDeviceInterface()}
							id="connected-device-interface"
							{field}
							options={interfaceOptions}
						/>
					{/snippet}
				</form.Field>
			{/key}
		{/if}

		<button
			type="button"
			class="btn-primary"
			disabled={!selectedHostId || setNeighbour.isPending}
			onclick={() => form.handleSubmit()}
		>
			{hosts_interfaces_setConnectedDevice()}
		</button>
	</div>
</CollapsibleCard>

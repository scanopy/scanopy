<script lang="ts">
	import { untrack } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import EditableFactRow from './HostEditModal/Details/EditableFactRow.svelte';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import { attributeSourceTag } from '#lib/shared/utils/attribute-source.ts';
	import { createIconComponent } from '#lib/shared/utils/styling.ts';
	import {
		getAdminStatusLabels,
		getOperStatusLabels
	} from '#lib/features/credentials/types/base.ts';
	import CollapsibleCard from '#lib/shared/components/data/CollapsibleCard.svelte';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import { entities, ifOperStatuses, interfaceTypes } from '#lib/shared/stores/metadata.ts';
	import {
		collectionLookup,
		entityFieldLabel,
		entityFields,
		formatFieldValue,
		resolveField,
		type EntityField
	} from '#lib/shared/entity-fields/index.ts';
	import InterfaceRelationRows, {
		type InterfaceRelations,
		type VlanInfo
	} from './InterfaceRelationRows.svelte';

	// The card's registry rows are read off the interface itself, so no related entity is needed.
	const NO_RELATIONS = collectionLookup({});
	import type { Color } from '#lib/shared/utils/styling.ts';
	import {
		common_details,
		common_status,
		common_unknown,
		hosts_interfaces_adminStatus,
		hosts_interfaces_nativeVlan,
		hosts_interfaces_operStatus
	} from '#lib/paraglide/messages.js';

	interface Props extends InterfaceRelations {
		iface: Interface;
		nativeVlan?: VlanInfo | null;
		showStatus?: boolean;
		/** Whether to draw the neighbours row. */
		showNeighbours?: boolean;
		/**
		 * Makes the interface's name, description and type editable, each with a pencil like the
		 * host's device facts, and stages each edit through this. Given only for an interface a
		 * person made: a scan owns the rest, and the host save writes only those.
		 */
		onEdit?: (updated: Interface) => void;
	}

	let {
		iface,
		linkedIpAddress = null,
		linkedSubnet = null,
		neighbours = [],
		nativeVlan = null,
		taggedVlans = [],
		showStatus = true,
		showNeighbours = true,
		onEdit = undefined
	}: Props = $props();

	// A status nothing read is unknown, the same as one this build has no label for.
	let adminStatusLabel = $derived(
		(iface.admin_status && getAdminStatusLabels()[iface.admin_status]) || common_unknown()
	);
	let operStatusLabel = $derived(
		(iface.oper_status && getOperStatusLabels()[iface.oper_status]) || common_unknown()
	);

	// The status's own colour, the one the L2 "By status" chip and the port's dot use.
	let operStatusColor: Color = $derived(ifOperStatuses.getColorString(iface.oper_status ?? null));

	// The plain facts come from the entity field registry: every single-valued Interface field read
	// off the interface itself, except what this card draws in its own way (the name heads it, the
	// status card shows both statuses, and the linked IP, VLANs and neighbours get rows below).
	const DRAWN_ELSEWHERE = new Set(['display_name', 'oper_status', 'admin_status']);
	let detailFields = $derived(
		entityFields('Interface').filter(
			(field) => field.path.length === 0 && !field.many && !DRAWN_ELSEWHERE.has(field.id)
		)
	);
	// The interface type an IANAifType number is, from the interface-types fixture.
	function typeIdOf(ifType: number | null | undefined): string {
		return interfaceTypes.getItems().find((t) => t.metadata.if_type === ifType)?.id ?? '';
	}

	function detailText(field: EntityField): string {
		// A type the fixture names reads by its name, not its IANA number.
		if (field.id === 'if_type' && typeIdOf(iface.if_type)) {
			return interfaceTypes.getName(typeIdOf(iface.if_type));
		}
		return resolveField(field, iface, NO_RELATIONS)
			.map((value) => formatFieldValue(field, value))
			.filter(Boolean)
			.join(', ');
	}

	// The rows a person can edit on an interface they made, and the value each opens with. The
	// parent remounts the card per interface, so these are read once.
	const EDITABLE = ['if_name', 'if_descr', 'if_type'] as const;
	type EditableField = (typeof EDITABLE)[number];
	const isEditable = (id: string): id is EditableField =>
		!!onEdit && (EDITABLE as readonly string[]).includes(id);
	const initial = untrack(() => ({
		if_name: iface.if_name ?? '',
		if_descr: iface.if_descr ?? '',
		if_type: typeIdOf(iface.if_type)
	}));
	const typeSelect = {
		options: interfaceTypes.getItems().map((t) => t.id),
		displayComponent: {
			getId: (id) => id,
			getLabel: (id) => interfaceTypes.getName(id),
			getDescription: (id) => interfaceTypes.getDescription(id),
			getIcon: (id) => createIconComponent(interfaceTypes.getItem(id)?.icon ?? null),
			getIconColor: () => entities.getColorHelper('Interface').icon
		} satisfies EntityDisplayComponent<string, object>,
		nameOf: (id: string) => (id ? interfaceTypes.getName(id) : '')
	};
	const form = createForm(() => ({
		defaultValues: initial,
		listeners: {
			onChange: ({ formApi }) => {
				const values = formApi.state.values;
				onEdit?.({
					...iface,
					if_name: values.if_name.trim() || null,
					if_descr: values.if_descr.trim() || null,
					if_type: values.if_type
						? (interfaceTypes.getItem(values.if_type)?.metadata.if_type ?? null)
						: null
				});
			}
		}
	}));

	// The MACs the port's forwarding table learned: the devices behind it, including ones no scan
	// reached (each of which is an unconfirmed host until someone confirms it).
	const learnedField = entityFields('Interface').find((field) => field.id === 'fdb_macs');
	let learnedMacs = $derived(
		learnedField
			? [...new Set(resolveField(learnedField, iface, NO_RELATIONS).map((value) => String(value)))]
			: []
	);

	let statusExpanded = $state(true);
	let detailsExpanded = $state(true);
</script>

{#if showStatus}
	<CollapsibleCard title={common_status()} bind:expanded={statusExpanded}>
		<InfoRow label={hosts_interfaces_adminStatus()}>{adminStatusLabel}</InfoRow>
		<InfoRow label={hosts_interfaces_operStatus()}>
			<Tag label={operStatusLabel} color={operStatusColor} />
		</InfoRow>
	</CollapsibleCard>
{/if}

<CollapsibleCard title={common_details()} bind:expanded={detailsExpanded}>
	{#each detailFields as field (field.id)}
		{#if isEditable(field.id)}
			<EditableFactRow
				{form}
				name={field.id}
				label={entityFieldLabel('Interface', field)}
				type={field.id === 'if_type' ? 'select' : 'text'}
				select={field.id === 'if_type' ? typeSelect : undefined}
				initial={initial[field.id]}
				resetKey={iface.id}
			>
				{#snippet display()}{detailText(field) || '—'}{/snippet}
				{#snippet source()}<Tag {...attributeSourceTag('Manual')} />{/snippet}
			</EditableFactRow>
		{:else}
			<InfoRow
				label={entityFieldLabel('Interface', field)}
				mono={field.format.type === 'Identifier'}
			>
				{detailText(field) || '-'}
			</InfoRow>
		{/if}
	{/each}

	{#if nativeVlan}
		<InfoRow label={hosts_interfaces_nativeVlan()}>
			<Tag
				label="VLAN {nativeVlan.vlan_number} ({nativeVlan.name})"
				color={entities.getColorHelper('Vlan').color}
			/>
		</InfoRow>
	{/if}

	{#if learnedField && learnedMacs.length > 0}
		<InfoRow label={entityFieldLabel('Interface', learnedField)}>
			<div class="flex flex-wrap gap-1">
				{#each learnedMacs as mac (mac)}
					<Tag label={mac} color={null} />
				{/each}
			</div>
		</InfoRow>
	{/if}

	<InterfaceRelationRows
		{linkedIpAddress}
		{linkedSubnet}
		{neighbours}
		{showNeighbours}
		{taggedVlans}
	/>
</CollapsibleCard>

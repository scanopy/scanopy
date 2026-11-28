<!--
	The fields of an interface a person added, each a row with a pencil like the host's device facts.
	Edits are staged on the interface and saved with the host. A discovered interface has no such
	rows: a scan reports its fields, and the host save writes only interfaces a person made.
-->
<script lang="ts">
	import { untrack } from 'svelte';
	import { createForm } from '@tanstack/svelte-form';
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import EditableFactRow from '../Details/EditableFactRow.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import type { EntityDisplayComponent } from '#lib/shared/components/forms/selection/types.ts';
	import { entities, interfaceTypes } from '#lib/shared/stores/metadata.ts';
	import { createIconComponent } from '#lib/shared/utils/styling.ts';
	import { attributeSourceTag } from '#lib/shared/utils/attribute-source.ts';
	import { common_description, common_name, common_type } from '#lib/paraglide/messages.js';

	interface Props {
		iface: Interface;
		onUpdate: (updated: Interface) => void;
	}

	let { iface, onUpdate }: Props = $props();

	// The interface type an IANAifType number stands for, and back.
	function typeIdOf(ifType: number | null | undefined): string {
		return interfaceTypes.getItems().find((t) => t.metadata.if_type === ifType)?.id ?? '';
	}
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

	// The values the panel opened with. The parent remounts this per interface.
	const initial = untrack(() => ({
		if_name: iface.if_name ?? '',
		if_alias: iface.if_alias ?? '',
		if_type: typeIdOf(iface.if_type)
	}));

	const form = createForm(() => ({
		defaultValues: initial,
		listeners: {
			onChange: ({ formApi }) => {
				const values = formApi.state.values;
				const typeId = values.if_type;
				onUpdate({
					...iface,
					if_name: values.if_name.trim() || null,
					if_alias: values.if_alias.trim() || null,
					if_type: typeId ? (interfaceTypes.getItem(typeId)?.metadata.if_type ?? null) : null
				});
			}
		}
	}));
</script>

{#snippet manualSource()}<Tag
		{...attributeSourceTag(iface.interface_source ?? 'Manual')}
	/>{/snippet}

<div class="space-y-3">
	<EditableFactRow
		{form}
		name="if_name"
		label={common_name()}
		type="text"
		initial={initial.if_name}
		resetKey={iface.id}
	>
		{#snippet display()}{iface.if_name || '—'}{/snippet}
		{#snippet source()}{@render manualSource()}{/snippet}
	</EditableFactRow>
	<EditableFactRow
		{form}
		name="if_type"
		label={common_type()}
		type="select"
		select={typeSelect}
		initial={initial.if_type}
		resetKey={iface.id}
	>
		{#snippet display()}{typeSelect.nameOf(initial.if_type) || '—'}{/snippet}
		{#snippet source()}{@render manualSource()}{/snippet}
	</EditableFactRow>
	<EditableFactRow
		{form}
		name="if_alias"
		label={common_description()}
		type="text"
		initial={initial.if_alias}
		resetKey={iface.id}
	>
		{#snippet display()}{iface.if_alias || '—'}{/snippet}
		{#snippet source()}{@render manualSource()}{/snippet}
	</EditableFactRow>
</div>

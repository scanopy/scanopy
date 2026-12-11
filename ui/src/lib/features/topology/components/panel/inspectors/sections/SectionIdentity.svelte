<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Node } from '@xyflow/svelte';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import {
		nodeEntity,
		interfaceRelations,
		type ElementRenderContext,
		type ContainerRenderContext,
		type NodeEntity
	} from '#lib/features/topology/resolvers.ts';
	import type { EntityType } from '#lib/shared/entity-fields/index.ts';
	import type { Interface } from '#lib/features/hosts/types/base.ts';
	import {
		common_networkTier,
		common_upstream,
		common_utilization,
		topology_tier_rootBridge
	} from '#lib/paraglide/messages.js';
	import { views } from '#lib/shared/stores/metadata.ts';
	import { activeView } from '#lib/features/topology/queries.ts';
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import { nestingItems, subnetNesting } from '#lib/features/subnets/nesting.ts';
	import InterfaceRelationRows from '#lib/features/hosts/components/InterfaceRelationRows.svelte';
	import SubnetUtilization from '#lib/features/subnets/components/SubnetUtilization.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import EntityDetailRows from '../shared/EntityDetailRows.svelte';
	import SelectionBlock from '../shared/SelectionBlock.svelte';
	import { ALL_FIELDS_TYPES } from '../shared/selection-layout';
	import { getInspectorConfig } from '../view-config';
	import InfoRow from '#lib/shared/components/data/InfoRow.svelte';
	import FocusHostButton from '../shared/FocusHostButton.svelte';
	import { tierField } from './tier-field';

	/**
	 * The selection, drawn the same way in every view and for every entity type: the entity it
	 * belongs to as a chip above it, its row, then its registry fields (`SelectionBlock`). What the
	 * registry can't express for a type (an interface's neighbours, a subnet's nesting and
	 * utilization) is added from `EXTRAS`.
	 */
	let {
		node,
		topology,
		editState,
		elementContext,
		containerContext
	}: {
		node: Node;
		topology: RenderableTopology;
		editState: TopologyEditState;
		elementContext?: ElementRenderContext;
		containerContext?: ContainerRenderContext;
	} = $props();

	let isReadonly = $derived(editState.isReadonly);

	let sections = $derived.by(() => {
		const config = getInspectorConfig($activeView);
		return elementContext ? config.element_sections : config.container_sections;
	});

	// `node` turns null when the selection clears, before the panel unmounts this section.
	let subject = $derived(node ? nodeEntity(node.data as TopologyNode, topology) : null);
	let containerTitle = $derived(containerContext?.title ?? null);

	// A view that groups services by what they do leaves out where they listen.
	let showNetworkDetail = $derived(
		views.getMetadata($activeView).inspector_config?.show_service_network_detail ?? true
	);
	let context = $derived({
		ipAddressId: showNetworkDetail ? (elementContext?.ipAddressId ?? null) : null,
		ports: showNetworkDetail ? topology.ports : []
	});

	// Nesting and utilization are derived server-side across the whole site, so they come from the
	// live subnet list rather than the topology payload. Not in a read-only view: a shared link has
	// no session to fetch with, and a snapshot's past state would be paired with today's counts.
	let isSubnet = $derived(subject?.entityType === 'Subnet');
	// The query asks again after this section is torn down, so it reads the props, not a derived.
	const subnetsQuery = useSubnetsQuery(
		undefined,
		() =>
			!!node &&
			!editState.isReadonly &&
			nodeEntity(node.data as TopologyNode, topology)?.entityType === 'Subnet'
	);
	let subnetsData = $derived(subnetsQuery.data ?? []);
	let listedSubnet = $derived(
		isSubnet && !isReadonly ? (subnetsData.find((s) => s.id === subject!.entity.id) ?? null) : null
	);
	let nestedLabels = $derived(
		listedSubnet ? nestingItems(listedSubnet, subnetNesting(subnetsData)) : []
	);

	/** Per type: what the registry can't express. */
	const EXTRAS: Partial<
		Record<EntityType, { before?: Snippet<[NodeEntity]>; after?: Snippet<[NodeEntity]> }>
	> = {
		Interface: { after: interfaceRelationRows },
		Subnet: { before: nestedSubnets, after: subnetUtilization }
	};
	let extras = $derived(subject ? EXTRAS[subject.entityType] : undefined);

	// A host's row in a view laid out by tier, first among its fields.
	let tier = $derived(
		subject?.entityType === 'Host' ? tierField(subject.entity.id, topology) : null
	);
</script>

{#snippet interfaceRelationRows(entity: NodeEntity)}
	<InterfaceRelationRows {...interfaceRelations(entity as unknown as Interface, topology)} />
{/snippet}

<!-- stripe-exempt: EntityDetailRows renders these as `leading`, inside its FieldRows -->
{#snippet tierRows()}
	{#if tier}
		<InfoRow label={common_networkTier()}>
			<Tag {...tier.chip} />
		</InfoRow>
		{#if tier.upstream}
			<InfoRow label={common_upstream()}>
				<FocusHostButton hostId={tier.upstream.id} name={tier.upstream.name} {topology} />
			</InfoRow>
		{/if}
		{#if tier.rootBridge}
			<InfoRow label={topology_tier_rootBridge()}>
				<FocusHostButton hostId={tier.rootBridge.id} name={tier.rootBridge.name} {topology} />
			</InfoRow>
		{/if}
	{/if}
{/snippet}

{#snippet nestedSubnets()}
	{#if nestedLabels.length > 0}
		<div class="flex flex-wrap gap-1">
			<!-- stripe-exempt: inline tags -->
			{#each nestedLabels as label (label.id)}
				<Tag label={label.label} color={label.color} title={label.title} />
			{/each}
		</div>
	{/if}
{/snippet}

{#snippet subnetUtilization()}
	{#if listedSubnet}
		<div class="space-y-1">
			<span class="text-sm text-secondary">{common_utilization()}</span>
			<SubnetUtilization subnet={listedSubnet} />
		</div>
	{/if}
{/snippet}

{#if subject}
	<SelectionBlock
		{topology}
		{editState}
		entityType={subject.entityType}
		entity={subject.entity}
		{context}
	>
		{@render extras?.before?.(subject.entity)}
		<EntityDetailRows
			{node}
			{topology}
			{sections}
			allFields={ALL_FIELDS_TYPES.has(subject.entityType)}
			leading={tier ? tierRows : undefined}
			leadingLabels={tier?.tagged ? [tier.chip.label] : []}
		>
			{@render extras?.after?.(subject.entity)}
		</EntityDetailRows>
	</SelectionBlock>
{:else if containerTitle}
	<div class="space-y-2">
		<p class="text-sm font-medium text-primary">{containerTitle}</p>
		<EntityDetailRows {node} {topology} {sections} />
	</div>
{/if}

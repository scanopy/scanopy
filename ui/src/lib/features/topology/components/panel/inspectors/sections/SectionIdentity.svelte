<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import { IPAddressDisplay } from '#lib/shared/components/forms/selection/display/IPAddressDisplay.svelte';
	import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
	import { InterfaceDisplay } from '#lib/shared/components/forms/selection/display/InterfaceDisplay.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import { SubnetDisplay } from '#lib/shared/components/forms/selection/display/SubnetDisplay.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import {
		interfaceRelations,
		type ElementRenderContext,
		type ContainerRenderContext
	} from '#lib/features/topology/resolvers.ts';
	import { common_utilization, subnets_resolveRange } from '#lib/paraglide/messages.js';
	import { views } from '#lib/shared/stores/metadata.ts';
	import { activeView } from '#lib/features/topology/queries.ts';
	import { useSitesQuery } from '#lib/features/sites/queries.ts';
	import { useSubnetsQuery } from '#lib/features/subnets/queries.ts';
	import { nestingItems, subnetNesting } from '#lib/features/subnets/nesting.ts';
	import InterfaceRelationRows from '#lib/features/hosts/components/InterfaceRelationRows.svelte';
	import SubnetUtilization from '#lib/features/subnets/components/SubnetUtilization.svelte';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import UnconfirmedNotice from '#lib/shared/components/confirmation/UnconfirmedNotice.svelte';
	import { openModal } from '#lib/shared/stores/modal-registry.ts';
	import EntityDetailRows from '../shared/EntityDetailRows.svelte';
	import SelectionBlock from '../shared/SelectionBlock.svelte';
	import { getInspectorConfig } from '../view-config';

	/**
	 * The selection, drawn the same way in every view: the host it sits on as a line above it, its
	 * row, then its registry fields, plus the interface relations and subnet utilization the
	 * registry cannot express.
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

	const sitesQuery = useSitesQuery();

	let isReadonly = $derived(editState.isReadonly);

	let sections = $derived.by(() => {
		const config = getInspectorConfig($activeView);
		return elementContext ? config.element_sections : config.container_sections;
	});

	// Elements
	let thisInterface = $derived(elementContext?.snmpInterface ?? null);
	let thisIPAddress = $derived(elementContext?.ipAddress ?? null);
	let thisService = $derived(
		elementContext?.elementType === 'Service' && elementContext.services.length > 0
			? elementContext.services[0]
			: null
	);
	let thisHostElement = $derived(
		elementContext?.elementType === 'Host' ? (elementContext.host ?? null) : null
	);
	// The host an interface, address or service sits on, drawn as the line above it.
	let host = $derived(
		elementContext && elementContext.elementType !== 'Host' ? (elementContext.host ?? null) : null
	);
	// The chip above shows the host, so a field pointing at it would repeat it.
	let parentEntity = $derived(host ? ('Host' as const) : null);

	// Containers
	let thisSubnet = $derived(
		containerContext?.containerType === 'Subnet'
			? (topology.subnets.find((s) => s.id === node.id) ?? null)
			: null
	);
	let thisHostContainer = $derived.by(() => {
		if (containerContext?.containerType !== 'Host') return null;
		const entityId = (node.data as Record<string, unknown>)?.entity_id as string | undefined;
		return entityId ? (topology.hosts.find((h) => h.id === entityId) ?? null) : null;
	});
	let containerTitle = $derived(containerContext?.title ?? null);

	let showNetworkDetail = $derived(
		views.getMetadata($activeView).inspector_config?.show_service_network_detail ?? true
	);

	// Nesting and utilization are derived server-side across the whole site, so they come from the
	// live subnet list rather than the topology payload. Not in a read-only view: a shared link has
	// no session to fetch with, and a snapshot's past state would be paired with today's counts.
	const subnetsQuery = useSubnetsQuery(undefined, () => !!thisSubnet && !isReadonly);
	let subnetsData = $derived(subnetsQuery.data ?? []);
	let listedSubnet = $derived(
		thisSubnet && !isReadonly ? (subnetsData.find((s) => s.id === thisSubnet!.id) ?? null) : null
	);
	let nestedLabels = $derived(
		listedSubnet ? nestingItems(listedSubnet, subnetNesting(subnetsData)) : []
	);

	let relations = $derived(thisInterface ? interfaceRelations(thisInterface, topology) : null);
</script>

{#if thisInterface}
	<SelectionBlock
		{topology}
		{editState}
		parent={host}
		entityType="Interface"
		entity={thisInterface}
		displayComponent={InterfaceDisplay}
	>
		<EntityDetailRows {node} {topology} {sections} {parentEntity} allFields>
			{#if relations}
				<InterfaceRelationRows {...relations} />
			{/if}
		</EntityDetailRows>
	</SelectionBlock>
{:else if thisIPAddress}
	<SelectionBlock
		{topology}
		{editState}
		parent={host}
		entityType="IPAddress"
		entity={thisIPAddress}
		displayComponent={IPAddressDisplay}
		context={{ subnets: topology.subnets, sites: sitesQuery.data ?? [] }}
	>
		<EntityDetailRows {node} {topology} {sections} {parentEntity} />
	</SelectionBlock>
{:else if thisService}
	<SelectionBlock
		{topology}
		{editState}
		parent={host}
		entityType="Service"
		entity={thisService}
		displayComponent={ServiceDisplay}
		context={{
			ipAddressId: showNetworkDetail ? (elementContext?.ipAddressId ?? null) : null,
			ports: showNetworkDetail ? topology.ports : []
		}}
	>
		<EntityDetailRows {node} {topology} {sections} {parentEntity} />
	</SelectionBlock>
{:else if thisHostElement}
	<SelectionBlock
		{topology}
		{editState}
		entityType="Host"
		entity={thisHostElement}
		displayComponent={HostDisplay}
		context={{ services: topology.services.filter((s) => s.host_id === thisHostElement.id) }}
	>
		<EntityDetailRows {node} {topology} {sections} />
	</SelectionBlock>
{:else if thisSubnet}
	<SelectionBlock
		{topology}
		{editState}
		entityType="Subnet"
		entity={thisSubnet}
		displayComponent={SubnetDisplay}
	>
		<UnconfirmedNotice
			entity={thisSubnet}
			resolveLabel={subnets_resolveRange()}
			onResolve={editState.isEditable
				? () => {
						if (!thisSubnet) return;
						window.location.hash = 'subnets';
						openModal('provisional-range', {
							id: thisSubnet.id,
							returnUrl: window.location.href
						});
					}
				: undefined}
		/>
		{#if nestedLabels.length > 0}
			<div class="flex flex-wrap gap-1">
				<!-- stripe-exempt: inline tags -->
				{#each nestedLabels as label (label.id)}
					<Tag label={label.label} color={label.color} title={label.title} />
				{/each}
			</div>
		{/if}
		<EntityDetailRows {node} {topology} {sections}>
			{#if listedSubnet}
				<div class="space-y-1">
					<span class="text-sm text-secondary">{common_utilization()}</span>
					<SubnetUtilization subnet={listedSubnet} />
				</div>
			{/if}
		</EntityDetailRows>
	</SelectionBlock>
{:else if thisHostContainer}
	<SelectionBlock
		{topology}
		{editState}
		entityType="Host"
		entity={thisHostContainer}
		displayComponent={HostDisplay}
		context={{ services: topology.services }}
	>
		<EntityDetailRows {node} {topology} {sections} />
	</SelectionBlock>
{:else if containerTitle}
	<div class="space-y-2">
		<p class="text-sm font-medium text-primary">{containerTitle}</p>
		<EntityDetailRows {node} {topology} {sections} />
	</div>
{/if}

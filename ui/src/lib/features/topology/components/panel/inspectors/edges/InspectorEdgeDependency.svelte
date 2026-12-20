<script lang="ts">
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import {
		useUpdateDependencyMutation,
		useDeleteDependencyMutation
	} from '#lib/features/dependencies/queries.ts';
	import {
		BindingWithServiceDisplay,
		type BindingWithServiceContext
	} from '#lib/shared/components/forms/selection/display/BindingWithServiceDisplay.svelte';
	import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
	import { DependencyDisplay } from '#lib/shared/components/forms/selection/display/DependencyDisplay.svelte';
	import { ArrowDown } from '@lucide/svelte';
	import {
		common_confirmDeleteName,
		common_dependency,
		common_services,
		dependencies_missingMember
	} from '#lib/paraglide/messages.js';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { dependencyRowEntity, rowEntity, entityRowContext } from '../shared/entity-row';
	import type { Service } from '#lib/features/services/types/base.ts';
	import { createColorHelper } from '#lib/shared/utils/styling.ts';
	import type { Dependency } from '#lib/features/dependencies/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { inspectorEditState } from '../shared/inspector-scope';
	import { clearSelection } from '#lib/features/topology/selection.ts';
	import { useSubnetsQuery, isContainerSubnet } from '#lib/features/subnets/queries.ts';

	import type { components } from '#lib/api/schema';
	type TopologyView = components['schemas']['TopologyView'];

	/* eslint-disable @typescript-eslint/no-unused-vars -- component contract props */
	let {
		dependencyId,
		sourceId,
		targetId,
		view = 'L3Logical'
	}: {
		dependencyId: string;
		sourceId: string;
		targetId: string;
		view?: TopologyView;
	} = $props();
	/* eslint-enable @typescript-eslint/no-unused-vars */

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let isReadonly = $derived(topo.isReadonly || $topologyReadOnly);
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	const editStateOf = inspectorEditState();
	let editState = $derived(editStateOf());

	// TanStack Query mutations for updating/deleting dependencies
	const updateDependencyMutation = useUpdateDependencyMutation();
	const deleteDependencyMutation = useDeleteDependencyMutation();
	let isMutationPending = $derived(updateDependencyMutation.isPending);

	function handleDelete() {
		if (group && confirm(common_confirmDeleteName({ name: group.name }))) {
			deleteDependencyMutation.mutate(group.id, {
				onSuccess: () => clearSelection()
			});
		}
	}

	let group = $derived(topology ? topology.dependencies.find((g) => g.id == dependencyId) : null);

	// Local copy of dependency for editing
	let localGroup = $state<Dependency | null>(null);

	// Initialize from dependency when it loads
	$effect(() => {
		if (group) {
			localGroup = { ...group };
		}
	});

	// Auto-save when styling changes (only in non-readonly mode)
	// Guard against calling mutate while a mutation is already pending to prevent infinite loops
	$effect(() => {
		if (
			!isReadonly &&
			localGroup &&
			group &&
			!isMutationPending &&
			(localGroup.color !== group.color || localGroup.edge_style !== group.edge_style)
		) {
			updateDependencyMutation.mutate(localGroup);
		}
	});

	let groupColor = $derived(createColorHelper(group?.color || 'Gray'));

	let isRequestPath = $derived(group?.dependency_type == 'RequestPath');

	// TanStack Query for subnets (for isContainerSubnet check)
	const subnetsQuery = useSubnetsQuery();
	let subnetsData = $derived(subnetsQuery.data ?? []);

	// Create isContainerSubnet function from subnets data
	let isContainerSubnetFn = $derived((subnetId: string) => {
		const subnet = subnetsData.find((s) => s.id === subnetId);
		return subnet ? isContainerSubnet(subnet) : false;
	});

	// Helper functions to get data from topology
	function getServiceForBindingFromTopology(bindingId: string) {
		if (!topology) return null;
		return topology.services.find((s) => s.bindings.some((b) => b.id === bindingId)) || null;
	}

	function getBindingFromTopology(bindingId: string) {
		if (!topology) return null;
		for (const service of topology.services) {
			const binding = service.bindings.find((b) => b.id === bindingId);
			if (binding) return binding;
		}
		return null;
	}

	function getHostForService(serviceHostId: string) {
		if (!topology) return null;
		return topology.hosts.find((h) => h.id === serviceHostId) || null;
	}

	// Build context for BindingWithServiceDisplay
	let bindingContext: BindingWithServiceContext = $derived({
		services: topology?.services ?? [],
		hosts: topology?.hosts ?? [],
		ip_addresses: topology?.ip_addresses ?? [],
		ports: topology?.ports ?? [],
		isContainerSubnet: isContainerSubnetFn,
		compact: true
	});

	// A member row edits its service: a binding belongs to the service it is listed under.
	function serviceRowContext(service: Service) {
		return entityRowContext(editState, topology, rowEntity('Service', service, topology));
	}
	function bindingRowContext(service: Service) {
		return { ...bindingContext, ...serviceRowContext(service) };
	}

	let groupContext = $derived(
		group
			? entityRowContext(editState, topology, dependencyRowEntity(group, topology, handleDelete), {
					subject: true
				})
			: {}
	);

	// The edge's own endpoints among the members, marked by a bar on the row's left edge rather than
	// a box, so the marked rows keep the list's striping. A request path marks both ends in gray (the
	// arrow between them gives the direction); otherwise the source takes the dependency's color.
	const ENDPOINT_GRAY = 'rgb(107, 114, 128)';
	function memberMark(bindingId: string): string {
		const color =
			bindingId == sourceId && !isRequestPath
				? groupColor.rgb
				: bindingId == sourceId || bindingId == targetId
					? ENDPOINT_GRAY
					: null;
		return color
			? `box-shadow: inset 3px 0 0 ${color}; border-top-left-radius: 0; border-bottom-left-radius: 0;`
			: '';
	}
</script>

<div class="space-y-4">
	{#if group && localGroup}
		<InspectorSection
			id="edge:Dependency:dependency"
			title={common_dependency()}
			icon={entities.getIconComponent('Dependency')}
			iconClass={entities.getColorHelper('Dependency').icon}
			description={null}
		>
			<EntityDisplayWrapper
				context={groupContext}
				item={group}
				displayComponent={DependencyDisplay}
			/>
		</InspectorSection>

		<InspectorSection
			id="edge:Dependency:services"
			title={common_services()}
			icon={entities.getIconComponent('Service')}
			iconClass={entities.getColorHelper('Service').icon}
			description={null}
			count={group.members.type === 'Bindings'
				? group.members.binding_ids.length
				: group.members.service_ids.length}
		>
			<div class="striped-rows">
				{#if group.members.type === 'Bindings'}
					{#each group.members.binding_ids as bindingId (bindingId)}
						{@const bindingService = getServiceForBindingFromTopology(bindingId)}
						{@const bindingHost = bindingService ? getHostForService(bindingService.host_id) : null}
						{@const bindingData = getBindingFromTopology(bindingId)}
						{#if bindingService && bindingHost && bindingData}
							<div class="py-1.5" style={memberMark(bindingId)}>
								<EntityDisplayWrapper
									context={bindingRowContext(bindingService)}
									item={bindingData}
									displayComponent={BindingWithServiceDisplay}
								/>
							</div>
							{#if bindingId == sourceId && isRequestPath}
								<!-- The request's direction, between two members: not a row of its own. -->
								<div class="flex flex-col items-center" data-stripe-skip>
									<ArrowDown class="h-5 w-5 text-secondary" />
								</div>
							{/if}
						{:else if !bindingData}
							<div class="py-1.5 text-sm text-secondary">
								{dependencies_missingMember()}
							</div>
						{/if}
					{/each}
				{:else if group.members.type === 'Services'}
					{#each group.members.service_ids as serviceId (serviceId)}
						{@const service = topology?.services.find((s) => s.id === serviceId)}
						{#if service}
							<div class="py-1.5">
								<EntityDisplayWrapper
									context={serviceRowContext(service)}
									item={service}
									displayComponent={ServiceDisplay}
								/>
							</div>
						{:else}
							<div class="py-1.5 text-sm text-secondary">
								{dependencies_missingMember()}
							</div>
						{/if}
					{/each}
				{/if}
			</div>
		</InspectorSection>
	{/if}
</div>

<script lang="ts">
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import {
		useUpdateDependencyMutation,
		useUpdateDependencyDescriptionMutation,
		useDeleteDependencyMutation
	} from '#lib/features/dependencies/queries.ts';
	import {
		BindingWithServiceDisplay,
		type BindingWithServiceContext
	} from '#lib/shared/components/forms/selection/display/BindingWithServiceDisplay.svelte';
	import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
	import { DependencyDisplay } from '#lib/shared/components/forms/selection/display/DependencyDisplay.svelte';
	import { ArrowDown, Trash2 } from '@lucide/svelte';
	import {
		common_delete,
		common_deleting,
		common_confirmDeleteName,
		common_dependency,
		common_services,
		dependencies_missingMember
	} from '#lib/paraglide/messages.js';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { dependencyEditor, entityEditor, entityRowContext } from '../shared/entity-row';
	import type { Service } from '#lib/features/services/types/base.ts';
	import { createColorHelper } from '#lib/shared/utils/styling.ts';
	import type { Dependency } from '#lib/features/dependencies/types/base.ts';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { topologyReadOnly } from '#lib/features/topology/queries.ts';
	import { useTopology, selectedTopologyId } from '#lib/features/topology/context.ts';
	import { getTopologyEditState } from '#lib/features/topology/state.ts';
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

	let editState = $derived(getTopologyEditState(topology, false, isReadonly));

	// TanStack Query mutations for updating/deleting dependencies
	const updateDependencyMutation = useUpdateDependencyMutation();
	const descriptionMutation = useUpdateDependencyDescriptionMutation();
	const deleteDependencyMutation = useDeleteDependencyMutation();
	let isMutationPending = $derived(updateDependencyMutation.isPending);
	let isDeleting = $derived(deleteDependencyMutation.isPending);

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
		return entityRowContext(editState, topology, entityEditor('Service', service));
	}
	function bindingRowContext(service: Service) {
		return { ...bindingContext, ...serviceRowContext(service) };
	}

	// Context for group display with description
	let groupContext = $derived({
		...(group ? entityRowContext(editState, topology, dependencyEditor(group, topology)) : {}),
		showEditableEntityDescription: true,
		entityDescription: group?.description ?? null,
		entityDescriptionDisabled: !editState.isEditable,
		onEntityDescriptionSave: (desc: string | null) => {
			if (group) {
				descriptionMutation.mutate({ dependencyId: group.id, description: desc });
			}
		}
	});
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
			<div class="space-y-3">
				<EntityDisplayWrapper
					context={groupContext}
					item={group}
					displayComponent={DependencyDisplay}
				/>

				{#if editState.isEditable}
					<button
						type="button"
						disabled={isDeleting}
						onclick={handleDelete}
						class="btn-danger flex w-full items-center justify-center gap-2 text-xs"
					>
						<Trash2 class="h-4 w-4" />
						{isDeleting ? common_deleting() : common_delete()}
					</button>
				{/if}
			</div>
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
			<div class="space-y-1">
				{#if group.members.type === 'Bindings'}
					{#each group.members.binding_ids as bindingId (bindingId)}
						{@const bindingService = getServiceForBindingFromTopology(bindingId)}
						{@const bindingHost = bindingService ? getHostForService(bindingService.host_id) : null}
						{@const bindingData = getBindingFromTopology(bindingId)}
						{#if bindingService && bindingHost && bindingData}
							<div
								class={isRequestPath
									? `card-static card ${bindingId == sourceId || bindingId == targetId ? 'ring-1 ring-gray-500' : ''}`
									: `card-static card ${bindingId == sourceId ? `ring-1 ${groupColor.ring}` : bindingId == targetId ? 'ring-1 ring-gray-500' : ''}`}
							>
								<EntityDisplayWrapper
									context={bindingRowContext(bindingService)}
									item={bindingData}
									displayComponent={BindingWithServiceDisplay}
								/>
							</div>
							{#if bindingId == sourceId && isRequestPath}
								<div class="flex flex-col items-center">
									<ArrowDown class="h-5 w-5 text-secondary" />
								</div>
							{/if}
						{:else if !bindingData}
							<div class="card-static card text-sm text-secondary">
								{dependencies_missingMember()}
							</div>
						{/if}
					{/each}
				{:else if group.members.type === 'Services'}
					{#each group.members.service_ids as serviceId (serviceId)}
						{@const service = topology?.services.find((s) => s.id === serviceId)}
						{#if service}
							<div class="card-static card">
								<EntityDisplayWrapper
									context={serviceRowContext(service)}
									item={service}
									displayComponent={ServiceDisplay}
								/>
							</div>
						{:else}
							<div class="card-static card text-sm text-secondary">
								{dependencies_missingMember()}
							</div>
						{/if}
					{/each}
				{/if}
			</div>
		</InspectorSection>
	{/if}
</div>

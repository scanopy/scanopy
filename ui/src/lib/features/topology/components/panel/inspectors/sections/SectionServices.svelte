<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { ServiceDisplay } from '#lib/shared/components/forms/selection/display/ServiceDisplay.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { ElementRenderContext } from '#lib/features/topology/resolvers.ts';
	import type { Service } from '#lib/features/services/types/base.ts';
	import type { Host } from '#lib/features/hosts/types/base.ts';
	import { inspector_servicesBoundTo, common_containers } from '#lib/paraglide/messages.js';
	import { serviceDefinitions } from '#lib/shared/stores/metadata.ts';
	import { inspectorServiceSections } from '#lib/features/topology/element-render-data.ts';
	import { hiddenEntityIds } from '#lib/features/topology/interactions.ts';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import InspectorSubsection from '../shared/InspectorSubsection.svelte';
	import { rowEntity, entityRowContext } from '../shared/entity-row';

	let {
		node,
		topology,
		editState,
		elementContext
	}: {
		node: Node;
		topology: RenderableTopology;
		editState: TopologyEditState;
		elementContext?: ElementRenderContext;
	} = $props();

	// An IP-address element lists the services bound to that address; a Host element lists every
	// service on the host, then one subsection per manager box its card draws.
	let isIPAddressElement = $derived(elementContext?.elementType === 'IPAddress');
	// A Service element's own service is the selection, which Identity already shows.
	// `node` turns null when the selection clears, before the panel unmounts this section.
	let sections = $derived(
		!node
			? { own: [], groups: [] }
			: inspectorServiceSections(
					node.data as TopologyNode,
					elementContext?.elementType === 'Service' ? [] : (elementContext?.services ?? []),
					topology,
					$hiddenEntityIds,
					isIPAddressElement ? (elementContext?.ipAddressId ?? null) : null
				)
	);
	let total = $derived(
		sections.own.length +
			sections.groups.reduce(
				(n, g) => n + g.services.length + g.hosts.reduce((m, h) => m + h.services.length, 0),
				0
			)
	);

	function serviceContext(service: Service) {
		return {
			...entityRowContext(editState, topology, rowEntity('Service', service, topology)),
			ipAddressId: elementContext?.ipAddressId ?? null,
			ports: topology.ports
		};
	}

	function hostContext(host: Host, services: Service[]) {
		return {
			...entityRowContext(editState, topology, rowEntity('Host', host, topology)),
			// The first service supplies the icon, as on every other topology host card.
			services
		};
	}
</script>

{#if sections.own.length > 0 || sections.groups.length > 0}
	<InspectorSection
		id="Services"
		section="Services"
		title={isIPAddressElement
			? inspector_servicesBoundTo({ address: elementContext?.ipAddress?.ip_address ?? '' })
			: undefined}
		count={total}
	>
		<div class="space-y-3">
			{#if sections.own.length > 0}
				<div class="striped-rows">
					{#each sections.own as service (service.id)}
						<div class="py-1.5">
							<EntityDisplayWrapper
								context={serviceContext(service)}
								item={service}
								displayComponent={ServiceDisplay}
							/>
						</div>
					{/each}
				</div>
			{/if}
			<!-- stripe-exempt: one subsection per group, each striped inside -->
			{#each sections.groups as group (group.groupId)}
				{@const definition = group.header?.service_definition ?? null}
				<InspectorSubsection
					id={`inline:${definition ?? group.groupId}`}
					title={group.header?.name ?? common_containers()}
					icon={definition ? serviceDefinitions.getIconComponent(definition) : null}
					description={definition ? serviceDefinitions.getDescription(definition) : null}
					count={group.services.length + group.hosts.length}
				>
					<div class="striped-rows">
						{#each group.services as service (service.id)}
							<div class="py-1.5">
								<EntityDisplayWrapper
									context={serviceContext(service)}
									item={service}
									displayComponent={ServiceDisplay}
								/>
							</div>
						{/each}
					</div>
					<!-- One row per host, its own services listed under it, inside the row. -->
					<div class="striped-rows">
						{#each group.hosts as member (member.host.id)}
							<div class="py-1.5">
								<EntityDisplayWrapper
									context={hostContext(member.host, member.services)}
									item={member.host}
									displayComponent={HostDisplay}
								/>
								{#if member.services.length > 0}
									<div class="striped-rows mt-1 pl-4">
										{#each member.services as service (service.id)}
											<div class="py-1.5">
												<EntityDisplayWrapper
													context={serviceContext(service)}
													item={service}
													displayComponent={ServiceDisplay}
												/>
											</div>
										{/each}
									</div>
								{/if}
							</div>
						{/each}
					</div>
				</InspectorSubsection>
			{/each}
		</div>
	</InspectorSection>
{/if}

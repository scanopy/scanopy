<script lang="ts">
	import type { Node } from '@xyflow/svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { resolveInlineServiceIds } from '#lib/features/topology/resolvers.ts';
	import { getTopologyIndex } from '#lib/features/topology/entity-index.ts';
	import { containerTypes } from '#lib/shared/stores/metadata.ts';
	import {
		inspector_crossContainerDeps,
		inspector_noDependencies
	} from '#lib/paraglide/messages.js';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import InspectorSubsection from '../shared/InspectorSubsection.svelte';
	import { dependencyEditor, entityRowContext } from '../shared/entity-row';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { Dependency } from '#lib/features/dependencies/types/base.ts';
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { DependencyDisplay } from '#lib/shared/components/forms/selection/display/DependencyDisplay.svelte';

	let {
		node,
		topology,
		editState
	}: {
		node: Node;
		topology: RenderableTopology;
		editState: TopologyEditState;
	} = $props();

	function dependencyContext(dependency: Dependency) {
		return entityRowContext(editState, topology, dependencyEditor(dependency, topology));
	}

	// Container-type-aware label: "Cross-Application Dependencies" / "Cross-Host Dependencies" / etc.
	let containerTypeName = $derived.by((): string => {
		const ct = (node.data as { container_type?: string } | undefined)?.container_type;
		if (!ct) return '';
		return containerTypes.getName(ct) || ct;
	});

	// Find all element and inline entities in this container (including subcontainers).
	// Inline services (rendered inside host elements in Workloads, or IP-address
	// elements in L3) must count as "inside" for the cross-boundary check — without
	// this union, dependencies involving inlined services look mis-classified.
	let descendantEntityIds = $derived.by(() => {
		const c = getTopologyIndex(topology).containerContents(node.id);
		const inlineServices = resolveInlineServiceIds(c.elementNodeIds, topology);
		return new Set<string>([...c.elementNodeIds, ...inlineServices]);
	});

	// Find dependencies that cross this container boundary
	// (have members both inside and outside)
	let crossBoundaryDeps = $derived.by(() => {
		const childSet = descendantEntityIds;
		return topology.dependencies.filter((d) => {
			const members = d.members;
			let memberServiceIds: string[] = [];
			if (members.type === 'Services') {
				memberServiceIds = members.service_ids;
			} else if (members.type === 'Bindings') {
				memberServiceIds = members.binding_ids
					.map((bid) => {
						const svc = topology.services.find((s) => s.bindings.some((b) => b.id === bid));
						return svc?.id ?? '';
					})
					.filter(Boolean);
			}
			const hasInside = memberServiceIds.some((id) => childSet.has(id));
			const hasOutside = memberServiceIds.some((id) => !childSet.has(id));
			return hasInside && hasOutside;
		});
	});
</script>

<InspectorSection
	id="DependencySummary"
	section="DependencySummary"
	count={crossBoundaryDeps.length > 0 ? crossBoundaryDeps.length : undefined}
>
	{#if crossBoundaryDeps.length === 0}
		<p class="text-sm text-tertiary">{inspector_noDependencies()}</p>
	{:else}
		<InspectorSubsection
			id="DependencySummary:crossing"
			title={inspector_crossContainerDeps({ containerType: containerTypeName })}
			count={crossBoundaryDeps.length}
		>
			<div class="divide-y divide-(--color-border)">
				{#each crossBoundaryDeps as dep (dep.id)}
					<div class="py-1.5">
						<EntityDisplayWrapper
							item={dep}
							context={dependencyContext(dep)}
							displayComponent={DependencyDisplay}
						/>
					</div>
				{/each}
			</div>
		</InspectorSubsection>
	{/if}
</InspectorSection>

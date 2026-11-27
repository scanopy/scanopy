<script lang="ts">
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { ElementRenderContext } from '#lib/features/topology/resolvers.ts';
	import { useUpdateHostDescriptionMutation } from '#lib/features/hosts/queries.ts';
	import HostUnconfirmedNotice from '#lib/features/hosts/components/HostUnconfirmedNotice.svelte';
	import InspectorSection from '../shared/InspectorSection.svelte';
	import { entityEditor, entityRowContext } from '../shared/entity-row';

	let {
		topology,
		editState,
		elementContext
	}: {
		topology: RenderableTopology;
		editState: TopologyEditState;
		elementContext?: ElementRenderContext;
	} = $props();

	// On a Host element (Workloads) the host is the selection itself, which Identity draws.
	let host = $derived(
		elementContext?.elementType === 'Host' ? null : (elementContext?.host ?? null)
	);

	const updateHostDescriptionMutation = useUpdateHostDescriptionMutation();

	let hostContext = $derived(
		host
			? {
					...entityRowContext(editState, topology, entityEditor('Host', host)),
					services: topology.services.filter((s) => s.host_id === host.id),
					showEditableEntityDescription: true,
					entityDescription: host.description ?? null,
					entityDescriptionDisabled: !editState.isEditable,
					onEntityDescriptionSave: (desc: string | null) => {
						updateHostDescriptionMutation.mutate({ host, description: desc });
					}
				}
			: null
	);
</script>

{#if host && hostContext}
	<InspectorSection id="HostDetail" section="HostDetail">
		<div class="space-y-2">
			<HostUnconfirmedNotice {host} editable={editState.isEditable} />
			<EntityDisplayWrapper context={hostContext} item={host} displayComponent={HostDisplay} />
		</div>
	</InspectorSection>
{/if}

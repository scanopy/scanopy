<script lang="ts">
	import EntityDisplayWrapper from '#lib/shared/components/forms/selection/display/EntityDisplayWrapper.svelte';
	import { HostDisplay } from '#lib/shared/components/forms/selection/display/HostDisplay.svelte';
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import type { TopologyEditState } from '#lib/features/topology/state.ts';
	import type { ElementRenderContext } from '#lib/features/topology/resolvers.ts';
	import { entityGlyph } from '#lib/features/topology/entity-glyph.ts';
	import DeviceGlyph from '#lib/features/hosts/components/DeviceGlyph.svelte';
	import SoftwareGlyph from '#lib/features/topology/components/visualization/SoftwareGlyph.svelte';
	import HostUnconfirmedNotice from '#lib/features/hosts/components/HostUnconfirmedNotice.svelte';
	import { entities } from '#lib/shared/stores/metadata.ts';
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

	// The host's own glyph heads the section, so its row doesn't repeat it.
	let hostGlyph = $derived(host ? entityGlyph('Host', host, topology) : null);

	let hostContext = $derived(
		host
			? {
					...entityRowContext(editState, topology, entityEditor('Host', host, topology), {
						subject: true
					}),
					services: topology.services.filter((s) => s.host_id === host.id)
				}
			: null
	);
</script>

{#if host && hostContext}
	<InspectorSection id="HostDetail" section="HostDetail">
		{#snippet glyph()}
			{#if hostGlyph?.type === 'device'}
				<DeviceGlyph deviceType={hostGlyph.deviceType} />
			{:else if hostGlyph?.type === 'software'}
				<SoftwareGlyph definition={hostGlyph.definition} />
			{:else}
				{@const HostIcon = entities.getIconComponent('Host')}
				<HostIcon class="h-4 w-4 shrink-0 {entities.getColorHelper('Host').icon}" />
			{/if}
		{/snippet}
		<div class="space-y-2">
			<HostUnconfirmedNotice {host} editable={editState.isEditable} />
			<EntityDisplayWrapper context={hostContext} item={host} displayComponent={HostDisplay} />
		</div>
	</InspectorSection>
{/if}

<!--
	The topology search's matches as a list, one row per match the arrows step through: the options
	pane's search and the share viewer's floating search both draw it. A row shows the entity's name
	and type; a collapsed container standing in for matches inside it says how many.
-->
<script lang="ts">
	import type { components } from '#lib/api/schema';
	import { containerTypes, entities } from '#lib/shared/stores/metadata.ts';
	import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';
	import type { RenderableTopology, TopologyNode } from '../../types/base';
	import { nodeEntity } from '../../resolvers';
	import { getTopologyIndex } from '../../entity-index';
	import { formatEntityLabelTitle } from '../../labels';
	import { topology_searchContainerMatches } from '#lib/paraglide/messages.js';

	type EntityType = components['schemas']['EntityDiscriminants'];

	let {
		ids,
		activeIndex,
		topology,
		containerMatches,
		onPick
	}: {
		/** The navigable match ids, in the order the arrows step through them. */
		ids: string[];
		activeIndex: number;
		topology: RenderableTopology | null | undefined;
		/** Collapsed container id → the matched ids inside it. */
		containerMatches: Map<string, string[]>;
		onPick: (index: number) => void;
	} = $props();

	/**
	 * Rows drawn at once, around the current match. A search over a large site can match thousands
	 * of nodes; the arrows still step through all of them, and the window follows.
	 */
	const ROW_WINDOW = 100;

	interface Row {
		id: string;
		name: string;
		typeLabel: string;
		entityType: EntityType | null;
		inside: number;
	}

	function rowFor(id: string): Row {
		const node = topology ? getTopologyIndex(topology).nodesById.get(id) : undefined;
		const resolved = node && topology ? nodeEntity(node, topology) : null;
		const name =
			(resolved && entityDisplayText(resolved.entityType, resolved.entity)) ||
			(node as (TopologyNode & { header?: string | null }) | undefined)?.header ||
			id;
		const typeLabel = resolved
			? formatEntityLabelTitle([resolved.entityType], 1)
			: node?.node_type === 'Container'
				? (containerTypes.getName(node.container_type ?? null) ?? '')
				: '';
		return {
			id,
			name,
			typeLabel,
			entityType: resolved?.entityType ?? null,
			inside: containerMatches.get(id)?.length ?? 0
		};
	}

	let start = $derived(
		Math.max(0, Math.min(activeIndex - ROW_WINDOW / 2, ids.length - ROW_WINDOW))
	);
	let rows = $derived(ids.slice(start, start + ROW_WINDOW).map(rowFor));

	let listEl: HTMLUListElement | undefined = $state();

	// Keep the current row in view as the arrows step.
	$effect(() => {
		const row = listEl?.children[activeIndex - start] as HTMLElement | undefined;
		row?.scrollIntoView({ block: 'nearest' });
	});
</script>

<ul bind:this={listEl} class="max-h-56 overflow-y-auto py-1" role="listbox">
	{#each rows as row, i (row.id)}
		{@const Icon = row.entityType ? entities.getIconComponent(row.entityType) : null}
		<li role="option" aria-selected={start + i === activeIndex}>
			<button
				type="button"
				class="flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-sm text-secondary transition-colors {start +
					i ===
				activeIndex
					? 'bg-gray-100 dark:bg-gray-800'
					: 'hover:bg-gray-50 dark:hover:bg-gray-800/50'}"
				onclick={() => onPick(start + i)}
			>
				{#if Icon && row.entityType}
					<Icon class="h-4 w-4 shrink-0 {entities.getColorHelper(row.entityType).icon}" />
				{/if}
				<span class="min-w-0 flex-1 truncate">{row.name}</span>
				<span class="shrink-0 text-xs text-tertiary">
					{row.inside
						? topology_searchContainerMatches({ count: String(row.inside) })
						: row.typeLabel}
				</span>
			</button>
		</li>
	{/each}
</ul>

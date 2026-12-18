<!--
	The topology search's matches as a list: the options pane's search and the share viewer's floating
	search both draw it. Matches sit under a heading for the outermost container they are drawn in,
	whatever the collapse state, in the order the arrows step through them. A row shows the entity's
	name and type; the current row can carry actions (the pane's Focus buttons).
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { components } from '#lib/api/schema';
	import { containerTypes, entities } from '#lib/shared/stores/metadata.ts';
	import { entityDisplayText } from '#lib/shared/entity-fields/index.ts';
	import type { RenderableTopology, TopologyNode } from '../../types/base';
	import type { SearchMatchGroup } from '../../interactions';
	import { nodeEntity } from '../../resolvers';
	import { getTopologyIndex } from '../../entity-index';
	import { formatEntityLabelTitle } from '../../labels';

	type EntityType = components['schemas']['EntityDiscriminants'];

	let {
		groups,
		activeIndex,
		topology,
		onPick,
		activeActions
	}: {
		groups: SearchMatchGroup[];
		/** Index of the current match in the step order (`searchStepOrder`). */
		activeIndex: number;
		topology: RenderableTopology | null | undefined;
		onPick: (index: number) => void;
		/** Drawn at the end of the current row. */
		activeActions?: Snippet;
	} = $props();

	/**
	 * Rows drawn at once, around the current match. A search over a large site can match thousands
	 * of nodes; the arrows still step through all of them, and the window follows.
	 */
	const ROW_WINDOW = 100;

	interface Label {
		name: string;
		typeLabel: string;
		entityType: EntityType | null;
	}

	function labelFor(id: string): Label {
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
		return { name, typeLabel, entityType: resolved?.entityType ?? null };
	}

	type Item =
		| { type: 'heading'; id: string; index: number | null }
		| { type: 'row'; id: string; index: number };

	/** Headings and rows in list order; a container that matched is its heading's own step. */
	let items = $derived.by(() => {
		const out: Item[] = [];
		let index = 0;
		for (const group of groups) {
			if (group.containerId) {
				out.push({
					type: 'heading',
					id: group.containerId,
					index: group.containerMatched ? index++ : null
				});
			}
			for (const id of group.ids) out.push({ type: 'row', id, index: index++ });
		}
		return out;
	});

	let activeItem = $derived(items.findIndex((item) => item.index === activeIndex));
	let start = $derived(
		Math.max(0, Math.min(activeItem - ROW_WINDOW / 2, items.length - ROW_WINDOW))
	);
	let shown = $derived(
		items.slice(start, start + ROW_WINDOW).map((item) => ({ ...item, label: labelFor(item.id) }))
	);

	let listEl: HTMLUListElement | undefined = $state();

	// Keep the current row in view as the arrows step.
	$effect(() => {
		const row = listEl?.children[activeItem - start] as HTMLElement | undefined;
		row?.scrollIntoView({ block: 'nearest' });
	});
</script>

{#snippet labelLine(label: Label, heading: boolean)}
	{@const Icon = label.entityType ? entities.getIconComponent(label.entityType) : null}
	{#if Icon && label.entityType}
		<Icon class="h-4 w-4 shrink-0 {entities.getColorHelper(label.entityType).icon}" />
	{/if}
	<span class="min-w-0 flex-1 truncate {heading ? 'font-medium text-primary' : ''}">
		{label.name}
	</span>
	<span class="shrink-0 text-xs text-tertiary">{label.typeLabel}</span>
{/snippet}

<ul bind:this={listEl} class="max-h-72 overflow-y-auto py-1" role="listbox">
	{#each shown as item (item.type + item.id)}
		{@const active = item.index !== null && item.index === activeIndex}
		<li
			role="option"
			aria-selected={active}
			class="flex items-center gap-1 rounded-lg pr-1 transition-colors {active
				? 'bg-gray-100 dark:bg-gray-800'
				: item.index !== null
					? 'hover:bg-gray-50 dark:hover:bg-gray-800/50'
					: ''} {item.type === 'heading' ? 'mt-1 first:mt-0' : ''}"
		>
			{#if item.index !== null}
				{@const index = item.index}
				<button
					type="button"
					class="flex min-w-0 flex-1 items-center gap-2 py-1.5 text-left text-sm text-secondary {item.type ===
					'row'
						? 'pl-6'
						: 'pl-2'}"
					onclick={() => onPick(index)}
				>
					{@render labelLine(item.label, item.type === 'heading')}
				</button>
				{#if active && activeActions}
					{@render activeActions()}
				{/if}
			{:else}
				<div class="flex min-w-0 flex-1 items-center gap-2 py-1.5 pl-2 text-sm text-secondary">
					{@render labelLine(item.label, true)}
				</div>
			{/if}
		</li>
	{/each}
</ul>

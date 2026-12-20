<!--
	The topology search's matches as a list: the app's Search tab and the share viewer's panel both draw it. Matches sit under a heading for the outermost container they are drawn in,
	whatever the collapse state, in the order the arrows step through them. A row shows the entity's
	icon and name; the current row shows the Enter key that opens it.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import KbdKey from '#lib/shared/components/feedback/KbdKey.svelte';
	import { scrollFade } from '#lib/shared/utils/scrollFade.ts';
	import { SEARCH_PANE_FADE } from '../../interactions';
	import type { components } from '#lib/api/schema';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import {
		entityDisplayText,
		entityFieldLabel,
		matchedFields
	} from '#lib/shared/entity-fields/index.ts';
	import { common_moreItems, common_tags, common_via } from '#lib/paraglide/messages.js';
	import type { RenderableTopology, TopologyNode } from '../../types/base';
	import type { SearchMatchGroup, SearchMatchReason } from '../../interactions';
	import { nodeEntity, topologyLookup } from '../../resolvers';
	import { getTopologyIndex } from '../../entity-index';

	type EntityType = components['schemas']['EntityDiscriminants'];

	let {
		groups,
		reasons,
		query,
		activeIndex,
		topology,
		onPick,
		activeActions
	}: {
		groups: SearchMatchGroup[];
		/** For each matched node, the matched entities that brought it in. */
		reasons: Map<string, SearchMatchReason[]>;
		query: string;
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

	/** What the search matched on a row: a field's label and value, of `entityType` when that is
	 * another entity than the row's own. */
	interface Match {
		entityType: EntityType | null;
		/** The related entity's name, when the match is not the row's own entity. */
		entityName: string | null;
		label: string;
		text: string;
		more: number;
	}

	interface Label {
		name: string;
		entityType: EntityType | null;
		match: Match | null;
	}

	let lookup = $derived(topology ? topologyLookup(topology) : null);

	type Hit = Omit<Match, 'more'>;

	/**
	 * Every field the payload explains `id`'s match reasons by, without the row's own name (the row
	 * already shows it): the row's own fields, a tag it holds under the field holding it, and a
	 * related entity's field, via that entity. A text already listed is listed once: a host's
	 * addresses field and its address's own field show the same value.
	 */
	function hitsFor(id: string, own: { entityType: EntityType; entityId: string } | null): Hit[] {
		const list = reasons.get(id) ?? [];
		if (!lookup || list.length === 0) return [];
		const hits: Hit[] = [];
		for (const reason of list) {
			const type = reason.entityType as EntityType;
			const entity = lookup.byColumn(type, 'id', reason.entityId)[0];
			if (!entity) continue;
			if (type === 'Tag' && reason.field && own) {
				const field = (entities.getMetadata(own.entityType).fields ?? []).find(
					(f) => f.id === reason.field
				);
				hits.push({
					entityType: null,
					entityName: null,
					label: field ? entityFieldLabel(own.entityType, field) : common_tags(),
					text: entityDisplayText(type, entity)
				});
				continue;
			}
			const isOwn = own?.entityId === reason.entityId;
			const displayFields = entities.getMetadata(type).display_fields ?? [];
			const found = matchedFields(type, entity, query, lookup).filter(
				(f) => !(isOwn && f.field.path.length === 0 && displayFields.includes(f.field.field ?? ''))
			);
			for (const f of isOwn ? found : found.slice(0, 1)) {
				hits.push({
					entityType: isOwn ? null : type,
					entityName: isOwn ? null : entityDisplayText(type, entity) || null,
					label: entityFieldLabel(type, f.field),
					text: f.text
				});
			}
		}
		// eslint-disable-next-line svelte/prefer-svelte-reactivity -- local to one call, never read reactively
		const seen = new Set<string>();
		return hits.filter((h) => !seen.has(h.text) && seen.add(h.text));
	}

	/** The first of `id`'s hits, and how many more there are. */
	function matchFor(
		id: string,
		own: { entityType: EntityType; entityId: string } | null
	): Match | null {
		const [first, ...rest] = hitsFor(id, own);
		return first ? { ...first, more: rest.length } : null;
	}

	/** `text` cut around the first case-insensitive occurrence of the query. */
	function marked(text: string): [string, string, string] {
		const at = text.toLowerCase().indexOf(query.trim().toLowerCase());
		if (at < 0) return [text, '', ''];
		const end = at + query.trim().length;
		return [text.slice(0, at), text.slice(at, end), text.slice(end)];
	}

	function labelFor(id: string): Label {
		const node = topology ? getTopologyIndex(topology).nodesById.get(id) : undefined;
		const resolved = node && topology ? nodeEntity(node, topology) : null;
		const name =
			(resolved && entityDisplayText(resolved.entityType, resolved.entity)) ||
			(node as (TopologyNode & { header?: string | null }) | undefined)?.header ||
			id;
		const own = resolved ? { entityType: resolved.entityType, entityId: resolved.entity.id } : null;
		return { name, entityType: resolved?.entityType ?? null, match: matchFor(id, own) };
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
	<span class="flex min-w-0 flex-1 flex-col">
		<span class="truncate {heading ? 'font-medium text-primary' : ''}">{label.name}</span>
		{#if label.match}
			{@const match = label.match}
			{@const MatchIcon = match.entityType ? entities.getIconComponent(match.entityType) : null}
			{@const [before, hit, after] = marked(match.text)}
			<span class="flex min-w-0 items-center gap-1 text-xs text-tertiary">
				<!-- The matched value never truncates: the name or label before it gives way first. A
				     match through another entity reads "via <that entity>" in place of the field's
				     label, so the row says it is listed for what it reaches. -->
				{#if match.entityName && match.entityType}
					<span class="shrink-0">{common_via()}</span>
					{#if MatchIcon}
						<MatchIcon class="h-3 w-3 shrink-0 {entities.getColorHelper(match.entityType).icon}" />
					{/if}
					<span class="min-w-0 truncate text-secondary">{match.entityName}</span>
				{:else}
					<span class="min-w-0 truncate">{match.label}</span>
				{/if}
				<span class="shrink-0 text-secondary"
					>{before}<span class="font-medium text-primary">{hit}</span>{after}</span
				>
				{#if match.more > 0}
					<span class="shrink-0">{common_moreItems({ count: match.more })}</span>
				{/if}
			</span>
		{/if}
	</span>
{/snippet}

<ul
	bind:this={listEl}
	class="min-h-0 flex-1 overflow-y-auto py-1"
	role="listbox"
	use:scrollFade={SEARCH_PANE_FADE}
>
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
					{#if active}
						<!-- Enter in the search opens the current match. -->
						<KbdKey key="↵" size="xs" class="shrink-0" />
					{/if}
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

<script lang="ts">
	import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
	import { fieldEntityType } from '#lib/shared/entity-fields/index.ts';
	import { entityRef } from '#lib/shared/components/data/types.ts';
	import { entities } from '#lib/shared/stores/metadata.ts';
	import type { Site } from '#lib/features/sites/types.ts';
	import Tag from '#lib/shared/components/data/Tag.svelte';
	import EntityTag from '#lib/shared/components/data/EntityTag.svelte';
	import CopyableValue from '#lib/shared/components/data/CopyableValue.svelte';
	import OsTag from '#lib/features/hosts/components/OsTag.svelte';
	import { topology_speedMismatchNote } from '#lib/paraglide/messages.js';
	import { neighborEvidenceTag } from '#lib/shared/utils/freshness.ts';
	import { formatBitsPerSecond, formatRelativeTime } from '#lib/shared/utils/formatting.ts';
	import type { TierField } from '../sections/tier-field';
	import FocusEntityButton from './FocusEntityButton.svelte';
	import type { DetailRow } from './detail-rows';

	/**
	 * One registry field's value in an inspector row, drawn by its format. A few fields the map
	 * gives more to draw by their id: a host's tier as its chip, a link's speeds as one note, and
	 * its neighbor report's age. Every related entity carries a button that goes to it on the map.
	 */
	let {
		row,
		subject,
		topology,
		tier = null,
		site
	}: {
		row: DetailRow;
		/** The entity or edge the row is about. */
		subject: object;
		topology: RenderableTopology;
		/** The host's tier, drawn as a chip in its `network_tier_tag_id` row. */
		tier?: TierField | null;
		/** The site of an edge's ends, for how fresh its neighbor report is. */
		site?: Site;
	} = $props();

	let id = $derived(row.field.id);
	// A speed per end (a link's), read as one value or a mismatch note. A single port's speed is
	// one number and takes the plain path.
	let speeds = $derived.by(() => {
		if (!row.field.many || row.field.format.type !== 'BitsPerSecond') return [];
		const value = (subject as Record<string, unknown>)[id];
		return Array.isArray(value) ? value.map((v) => formatBitsPerSecond(Number(v))) : [];
	});
	let seenAt = $derived(
		id === 'neighbor_seen_at'
			? ((subject as { neighbor_seen_at?: string | null }).neighbor_seen_at ?? null)
			: null
	);
	let evidenceTag = $derived(
		seenAt ? neighborEvidenceTag({ neighbor_seen_at: seenAt }, site) : null
	);
</script>

{#if tier && id === 'network_tier_tag_id'}
	<Tag {...tier.chip} />
{:else if speeds.length > 0}
	<span class="text-sm text-primary">
		{speeds.length === 2 && speeds[0] !== speeds[1]
			? topology_speedMismatchNote({ source: speeds[0], target: speeds[1] })
			: speeds[0]}
	</span>
{:else if seenAt}
	<span class="inline-flex items-center gap-1.5 text-sm text-primary">
		{formatRelativeTime(seenAt)}
		{#if evidenceTag}
			<Tag {...evidenceTag} pill />
		{/if}
	</span>
{:else}
	<!-- Entities stack one a line at the row's right edge, so each crosshair sits under the one above,
	     also when the list wraps below its name and fills the line there. -->
	<span
		class="justify-end gap-1 {row.type === 'entities'
			? 'flex flex-col items-end'
			: 'inline-flex flex-wrap items-center'}"
	>
		{#if row.type === 'entities'}
			{@const target = fieldEntityType(row.field)!}
			<!-- stripe-exempt: values inside one row -->
			{#each row.items as item (item.id)}
				<!-- The tag opens the entity; the crosshair, where the view draws it, goes to it. -->
				<span class="inline-flex items-center">
					<EntityTag
						entityRef={entityRef(target, item.id, item.data)}
						label={item.label}
						color={entities.getColorHelper(target).color}
					/>
					<FocusEntityButton entityId={item.id} name={item.label} {topology} />
				</span>
			{/each}
		{:else if row.type === 'tags'}
			<!-- stripe-exempt: values inside one row -->
			{#each row.tags as tag (tag.label)}
				<Tag {...tag} />
			{/each}
		{:else if row.type === 'os'}
			<OsTag os={row.os} source={row.source} />
		{:else if row.type === 'identifiers'}
			<!-- stripe-exempt: values inside one row -->
			{#each row.values as value (value)}
				<CopyableValue {value} variant="inline" />
			{/each}
		{:else if row.mailto}
			<a href="mailto:{row.mailto}" class="text-sm break-all text-blue-400 hover:text-blue-300">
				{row.text}
			</a>
		{:else}
			<span class="text-sm wrap-anywhere text-primary">{row.text}</span>
		{/if}
	</span>
{/if}

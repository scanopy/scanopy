<script lang="ts">
	import type { Snippet } from 'svelte';
	import { ChevronDown, ChevronRight } from '@lucide/svelte';
	import type { IconComponent } from '#lib/shared/utils/types.ts';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { inspectorSections } from '#lib/shared/stores/metadata.ts';
	import { common_collapse, common_expand } from '#lib/paraglide/messages.js';
	import { collapsedInspectorSections, toggleInspectorSection } from './section-collapse';

	/**
	 * One section of the inspector: a collapsible heading that names what the section holds, then the
	 * body inside the heading's guide line. The description is the heading's tooltip.
	 *
	 * `section` reads the heading from the backend's `InspectorSection` metadata. Pass `title`,
	 * `icon`, `iconClass` or `description` to override it (a dynamic title such as "Services Bound
	 * to IP Address"), or to head a section with no `InspectorSection` (edge inspectors).
	 */
	let {
		id,
		section,
		title,
		icon,
		iconClass,
		description,
		count,
		glyph,
		actions,
		inline,
		collapsed: controlledCollapsed,
		onToggle,
		guide = true,
		children
	}: {
		/** Collapse key; persisted, shared by every node that shows this section. */
		id: string;
		section?: string;
		title?: string;
		icon?: IconComponent;
		iconClass?: string;
		description?: string | null;
		count?: number;
		/** Drawn in place of the icon: the selection's own glyph, for a section about one entity. */
		glyph?: Snippet;
		/** Controls on the heading's right, outside the collapse button (e.g. focus). */
		actions?: Snippet;
		/** Drawn on the heading line right after the title, such as the host a link end sits on. */
		inline?: Snippet;
		/**
		 * Collapse state the caller owns, such as a section that shows or hides by a saved option. Pass
		 * it with `onToggle`; the section then leaves its persisted collapse key alone.
		 */
		collapsed?: boolean;
		onToggle?: () => void;
		/** False: the body spans the section's width, with no guide line or indent. */
		guide?: boolean;
		children: Snippet;
	} = $props();

	let resolvedTitle = $derived(title ?? (section ? inspectorSections.getName(section) : ''));
	let resolvedDescription = $derived(
		description !== undefined
			? description
			: section
				? inspectorSections.getDescription(section)
				: null
	);
	let Icon = $derived(icon ?? (section ? inspectorSections.getIconComponent(section) : null));
	let resolvedIconClass = $derived(
		iconClass ?? (section ? inspectorSections.getColorHelper(section).icon : 'text-tertiary')
	);
	let collapsed = $derived(controlledCollapsed ?? $collapsedInspectorSections.has(id));
</script>

<section>
	<div class="flex items-center gap-2">
		<button
			type="button"
			class="flex min-w-0 cursor-pointer items-center gap-1.5 text-left"
			class:flex-1={!inline}
			use:tooltip
			data-tooltip={resolvedDescription}
			aria-expanded={!collapsed}
			aria-label={collapsed ? common_expand() : common_collapse()}
			onclick={() => (onToggle ? onToggle() : toggleInspectorSection(id))}
		>
			{#if collapsed}
				<ChevronRight class="h-4 w-4 shrink-0 text-tertiary" />
			{:else}
				<ChevronDown class="h-4 w-4 shrink-0 text-tertiary" />
			{/if}
			{#if glyph}
				{@render glyph()}
			{:else if Icon}
				<Icon class="h-4 w-4 shrink-0 {resolvedIconClass}" />
			{/if}
			{#if resolvedTitle}
				<span class="truncate text-sm font-semibold text-primary">{resolvedTitle}</span>
			{/if}
			{#if count !== undefined}
				<span
					class="bg-surface-secondary shrink-0 rounded-full px-1.5 text-xs text-tertiary tabular-nums"
				>
					{count}
				</span>
			{/if}
		</button>
		{#if inline}
			<div class="flex min-w-0 flex-1 items-center">{@render inline()}</div>
		{/if}
		{#if actions}
			{@render actions()}
		{/if}
	</div>
	{#if !collapsed}
		<!-- A guide line from under the chevron holds the body, so the heading owns all of it. The
		     body starts in line with the title. -->
		<div class={guide ? 'mt-1 ml-[7px] border-l border-(--color-border) pt-0.5 pl-[14px]' : 'mt-2'}>
			{@render children()}
		</div>
	{/if}
</section>

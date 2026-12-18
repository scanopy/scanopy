<!-- T: Item type, C: type of context passed to item -->
<!-- eslint-disable-next-line @typescript-eslint/no-explicit-any -->
<script lang="ts" generics="T, C">
	import { onMount, getContext } from 'svelte';
	import { CircleDashedCheck, Crosshair, Pencil, TagPlus, Trash2 } from '@lucide/svelte';
	import { tooltip } from '#lib/shared/actions/tooltip.ts';
	import { common_delete, common_edit, tags_addTag } from '#lib/paraglide/messages.js';
	import Tag from '../../data/Tag.svelte';
	import type { TagProps } from '../../data/types';
	import TagPickerInline from '#lib/features/tags/components/TagPickerInline.svelte';
	import type { TagTarget } from '#lib/features/tags/tag-target.ts';
	import Popover from '../../data/Popover.svelte';
	import type { EntityDisplayComponent } from './types';
	import { displayTags, fitTags, HIDDEN_TAGS_CHIP_WIDTH } from './display-tags';
	import DisplayTag from './DisplayTag.svelte';
	import HiddenTagsChip from './HiddenTagsChip.svelte';

	interface Props {
		item: T;
		displayComponent: EntityDisplayComponent<T, C>;
		context: C;
		staticTags?: boolean;
		/** One line, cut short with an ellipsis, and the full label as a tooltip when it is cut. For a
		 *  select's trigger held to a maximum width. */
		truncateLabel?: boolean;
	}

	let {
		item,
		displayComponent,
		context,
		staticTags = false,
		truncateLabel = false
	}: Props = $props();

	const staticTagsContext = getContext<boolean>('staticTags') ?? false;

	// Runes rather than `$:`: a legacy `$:` deep-reads every object it names, and a binding row's
	// context carries the whole host form, so each row walked it on every edit to any service.
	let icon = $derived(displayComponent.getIcon?.(item, context));
	let tags = $derived(displayTags(displayComponent, item, context));
	let label = $derived(displayComponent.getLabel(item, context));
	let description = $derived(displayComponent.getDescription?.(item, context) || '');
	let contextFields = $derived(
		context && typeof context === 'object' ? (context as Record<string, unknown>) : null
	);
	// The entity's fields are rows below it (the inspector's selection), so its name stands alone.
	let showSubtitle = $derived(!contextFields?.hideSubtitle);
	// The entity's tags, set only for a type the entity metadata marks taggable (see `tagTarget`).
	let tagPickerProps = $derived((contextFields?.tagTarget as TagTarget | null | undefined) ?? null);
	let showTagPicker = $derived(!!tagPickerProps);
	let tagPickerDisabled = $derived(!!tagPickerProps?.disabled);

	// The tag button beside the pencil opens the picker in a popover that opens leftward from it,
	// over the panel; the assigned tags show under the label.
	let tagPopoverOpen = $state(false);
	let tagPickerInputOpen = $state(false);
	let tagButtonEl = $state<HTMLButtonElement>();
	let showTagChips = $derived(
		showTagPicker && !!tagPickerProps && tagPickerProps.selectedTagIds.length > 0
	);

	// The entity's own description, written by a user: shown as text, and edited in its editor.
	let entityDescription = $derived((contextFields?.entityDescription as string | null) ?? null);
	// The section heading already carries the entity's glyph.
	let showIcon = $derived(!!icon && !contextFields?.hideIcon);
	// The inspector's selection: its name reads first.
	let labelClass = $derived(
		contextFields?.rowRole === 'selection' ? 'font-medium text-primary' : 'text-secondary'
	);

	// Opens the entity's editor. Set only where the entity may be edited, so a read-only view has none.
	let onEntityEdit = $derived(contextFields?.onEntityEdit as (() => void) | undefined);
	let entityEditDisabledReason = $derived(
		(contextFields?.entityEditDisabledReason as string | null | undefined) ?? null
	);
	let onEntityDelete = $derived(contextFields?.onEntityDelete as (() => void) | undefined);
	let onEntityConfirm = $derived(contextFields?.onEntityConfirm as (() => void) | undefined);
	// Moves the camera onto the entity, labeled by the caller (the topology search's picked result).
	let onEntityFocus = $derived(contextFields?.onEntityFocus as (() => void) | undefined);
	let entityFocusLabel = $derived((contextFields?.entityFocusLabel as string | undefined) ?? '');
	let entityConfirmLabel = $derived(
		(contextFields?.entityConfirmLabel as string | undefined) ?? ''
	);
	// The entity's status badges (Unconfirmed, Stale), icon only as on its list row (`rowStatusBadges`).
	let statusBadges = $derived((contextFields?.statusBadges as TagProps[] | undefined) ?? []);

	let containerEl = $state<HTMLDivElement>();
	let labelMeasureEl = $state<HTMLSpanElement>();
	let measureEl = $state<HTMLDivElement>();
	let visibleTagCount = $state(0);
	let labelEl = $state<HTMLSpanElement>();
	let labelCut = $state(false);

	function updateLabelCut() {
		labelCut = truncateLabel && !!labelEl && labelEl.scrollWidth > labelEl.clientWidth;
	}

	const SPACING = {
		gap: 8, // gap-2 = 0.5rem = 8px
		tagGap: 4, // gap-1 = 0.25rem = 4px
		moreWidth: HIDDEN_TAGS_CHIP_WIDTH
	};

	// The label keeps its full width and tags take what's left (see `fitTags`). The tag group never
	// shrinks, so when the label alone is wider than the row, it is the label that gives way to the
	// hidden-tags (i) icon, wrapping onto a second line rather than hiding part of the value. Its one-line
	// width comes from the hidden copy: the wrapped label's own width is the row's, not its text's.
	function calculateVisibleTags() {
		if (!containerEl || !measureEl || !labelMeasureEl || tags.length === 0) return;

		const tagWidths: number[] = [];
		measureEl
			.querySelectorAll('[data-tag]')
			.forEach((el) => tagWidths.push((el as HTMLElement).offsetWidth));
		if (tagWidths.length === 0) return;

		visibleTagCount = fitTags(
			containerEl.offsetWidth,
			labelMeasureEl.offsetWidth,
			tagWidths,
			SPACING
		);
	}

	onMount(() => {
		calculateVisibleTags();
		updateLabelCut();
		// Recount on the next frame, not inside the delivery: hiding a tag can unwrap the label and
		// change the row's height, which inside the callback raises the ResizeObserver loop error.
		let frame = 0;
		const observer = new ResizeObserver(() => {
			cancelAnimationFrame(frame);
			frame = requestAnimationFrame(() => {
				calculateVisibleTags();
				updateLabelCut();
			});
		});
		if (containerEl) observer.observe(containerEl);
		return () => {
			observer.disconnect();
			cancelAnimationFrame(frame);
		};
	});

	// Recalculate when the tags or the label change
	$effect(() => {
		void tags;
		void label;
		if (containerEl)
			requestAnimationFrame(() => {
				calculateVisibleTags();
				updateLabelCut();
			});
	});

	let visibleTags = $derived(tags.slice(0, visibleTagCount));
	let hiddenTags = $derived(tags.slice(visibleTagCount));
</script>

<div class="min-w-0">
	<!-- The name and its subtitle, with the row's buttons centred against both. -->
	<div class="flex min-w-0 items-center gap-3">
		<!-- Icon -->
		{#if showIcon && icon}
			{@const Icon = icon}
			<div data-branch-target class="flex h-7 w-7 shrink-0 items-center justify-center">
				<!-- `size` sizes a logo's round frame to the slot, as a host's tile fills it; a lucide glyph
			     keeps the 20px its classes give it. -->
				<Icon
					size={28}
					class="h-5 w-5 {displayComponent.getIconColor?.(item, context) || 'text-secondary'}"
				/>
			</div>
		{/if}

		<!-- Label and description -->
		<div class="min-w-0 flex-1 overflow-hidden text-left">
			<div class="flex min-w-0 items-center gap-2">
				{#each statusBadges as badge, index (index)}
					<span class="shrink-0"><Tag {...badge} label={undefined} /></span>
				{/each}
				<div bind:this={containerEl} class="flex min-w-0 flex-1 items-center gap-2">
					{#if truncateLabel}
						<!-- Registered only here: the innermost tooltip wins, so one on every row's label would
				     cover an option's own, such as its disabled reason. -->
						<span
							bind:this={labelEl}
							use:tooltip
							data-tooltip={labelCut ? label : null}
							class="min-w-0 truncate {labelClass}">{label}</span
						>
					{:else}
						<span class="min-w-0 wrap-anywhere {labelClass}">{label}</span>
					{/if}
					{#if tags.length > 0}
						<div class="flex shrink-0 items-center gap-1">
							{#each visibleTags as tag, i (`${tag.label}-${i}`)}
								<DisplayTag {tag} interactive={!staticTags && !staticTagsContext} />
							{/each}
							{#if hiddenTags.length > 0}
								<HiddenTagsChip tags={hiddenTags} interactive={!staticTags && !staticTagsContext} />
							{/if}
						</div>
					{/if}
				</div>
			</div>
			{#if showSubtitle && description.length > 0}
				<span class="mt-1 block text-xs text-tertiary">{description}</span>
			{/if}
		</div>

		{#if (showTagPicker && !tagPickerDisabled) || onEntityEdit || onEntityDelete || onEntityConfirm || onEntityFocus}
			<div class="flex shrink-0 items-center gap-0.5">
				{#if onEntityFocus}
					<button
						type="button"
						class="btn-icon p-1"
						use:tooltip
						data-tooltip={entityFocusLabel}
						aria-label={entityFocusLabel}
						onclick={(e) => {
							e.stopPropagation();
							onEntityFocus?.();
						}}
					>
						<Crosshair class="h-3.5 w-3.5" />
					</button>
				{/if}
				{#if onEntityConfirm}
					<button
						type="button"
						class="btn-icon p-1"
						use:tooltip
						data-tooltip={entityConfirmLabel}
						aria-label={entityConfirmLabel}
						onclick={(e) => {
							e.stopPropagation();
							onEntityConfirm?.();
						}}
					>
						<CircleDashedCheck class="h-3.5 w-3.5" />
					</button>
				{/if}
				{#if showTagPicker && !tagPickerDisabled}
					<button
						bind:this={tagButtonEl}
						type="button"
						class="btn-icon p-1"
						title={tags_addTag()}
						aria-label={tags_addTag()}
						aria-expanded={tagPopoverOpen}
						onclick={(e) => {
							e.stopPropagation();
							tagPopoverOpen = !tagPopoverOpen;
							tagPickerInputOpen = tagPopoverOpen;
						}}
					>
						<TagPlus class="h-3.5 w-3.5" />
					</button>
				{/if}
				{#if onEntityEdit}
					<!-- A disabled button gets no hover, so the reason sits on a wrapper. -->
					<span use:tooltip data-tooltip={entityEditDisabledReason}>
						<button
							type="button"
							class="btn-icon p-1"
							disabled={!!entityEditDisabledReason}
							title={entityEditDisabledReason ? undefined : common_edit()}
							aria-label={common_edit()}
							onclick={(e) => {
								e.stopPropagation();
								onEntityEdit?.();
							}}
						>
							<Pencil class="h-3.5 w-3.5" />
						</button>
					</span>
				{/if}
				{#if onEntityDelete}
					<button
						type="button"
						class="btn-icon p-1 hover:text-red-500"
						title={common_delete()}
						aria-label={common_delete()}
						onclick={(e) => {
							e.stopPropagation();
							onEntityDelete?.();
						}}
					>
						<Trash2 class="h-3.5 w-3.5" />
					</button>
				{/if}
			</div>
		{/if}
	</div>

	<!-- The entity's own description and its tags, under the name: in line with it past the icon. -->
	{#if entityDescription || (showTagChips && tagPickerProps)}
		<div class="mt-1.5 space-y-1.5" class:pl-10={showIcon && !!icon}>
			{#if entityDescription}
				<p class="text-xs whitespace-pre-line text-secondary">{entityDescription}</p>
			{/if}
			{#if showTagChips && tagPickerProps}
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
				<div onclick={(e) => e.stopPropagation()}>
					<TagPickerInline
						hideAddButton
						selectedTagIds={tagPickerProps.selectedTagIds}
						entityId={tagPickerProps.entityId}
						entityType={tagPickerProps.entityType}
						disabled={tagPickerDisabled}
						availableTags={tagPickerProps.availableTags}
						allowCreate={tagPickerProps.allowCreate ?? true}
					/>
				</div>
			{/if}
		</div>
	{/if}
</div>

{#if tagPickerProps && showTagPicker && !tagPickerDisabled}
	<Popover
		triggerElement={tagButtonEl ?? null}
		isOpen={tagPopoverOpen}
		onClose={() => (tagPopoverOpen = false)}
		role="dialog"
		ariaLabel={tags_addTag()}
		align="end"
		minWidth="14rem"
		maxWidth="20rem"
	>
		<TagPickerInline
			bind:open={tagPickerInputOpen}
			selectedTagIds={tagPickerProps.selectedTagIds}
			entityId={tagPickerProps.entityId}
			entityType={tagPickerProps.entityType}
			availableTags={tagPickerProps.availableTags}
			allowCreate={tagPickerProps.allowCreate ?? true}
		/>
	</Popover>
{/if}

<!-- Hidden measurement container -->
{#if tags.length > 0}
	<div bind:this={measureEl} class="invisible absolute left-[-9999px]" aria-hidden="true">
		<span bind:this={labelMeasureEl} class="whitespace-nowrap">{label}</span>
		<div class="flex gap-1">
			{#each tags as tag, i (`measure-${tag.label}-${i}`)}
				<span data-tag
					><Tag
						label={tag.label}
						color={tag.color}
						icon={tag.icon ?? null}
						href={tag.href ?? ''}
					/></span
				>
			{/each}
		</div>
	</div>
{/if}

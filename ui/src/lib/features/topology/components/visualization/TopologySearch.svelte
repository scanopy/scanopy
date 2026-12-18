<!--
	The topology search: the input, the match count with previous and next, clear, and the list of
	matches. The options pane draws it at its top (`panel`); the share viewer, which has no options
	pane, draws it in a floating bar (`floating`, inside `SearchOverlay`).
-->
<script lang="ts">
	import { X, ChevronUp, ChevronDown } from '@lucide/svelte';
	import { createForm } from '@tanstack/svelte-form';
	import SearchInput from '#lib/shared/components/forms/input/SearchInput.svelte';
	import { views } from '#lib/shared/stores/metadata.ts';
	import { onDestroy, untrack } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import { useSvelteFlow } from '@xyflow/svelte';
	import {
		searchMatchNodeIds,
		searchActiveIndex,
		searchOpen,
		searchNavigableNodeIds,
		searchMatchContainerMap,
		searchMatchGroups,
		updateSearchFilter,
		recomputeSearchNavigation,
		clearSearch,
		TOPOLOGY_SEARCH_INPUT_ID
	} from '../../interactions';
	import { collapsedContainers } from '../../collapse';
	import { useTopology, selectedTopologyId } from '../../context';
	import type { RenderableTopology } from '../../types/base';
	import { createQuery, keepPreviousData } from '@tanstack/svelte-query';
	import throttle from 'just-throttle';
	import { queryKeys } from '#lib/api/query-client.ts';
	import { providedTopologySearcher, siteTopologySearcher } from '../../search';
	import { activeView, selectedSnapshotId } from '../../queries';
	import { selectNode, useSelectionStores } from '../../selection';
	import { formatEntityLabel, viewEntityTypes } from '../../labels';
	import { focusNodes } from '../../viewport-fit';
	import { shortcutLabel } from '#lib/shared/utils/shortcuts.ts';
	import TopologySearchResults from './TopologySearchResults.svelte';
	import {
		topology_searchPlaceholder,
		topology_searchNoMatches,
		topology_searchMatchCount,
		common_close,
		common_next,
		common_previous
	} from '#lib/paraglide/messages.js';

	let { placement }: { placement: 'panel' | 'floating' } = $props();

	const { fitBounds, getNode, getInternalNode } = useSvelteFlow();
	const selectionStores = useSelectionStores();

	const findShortcut = shortcutLabel('F');

	/** Move the camera onto a node. See `boundsOfAdoptedNodes` for why this is not `fitView`. */
	function focusNode(id: string) {
		focusNodes({ fitBounds, getInternalNode }, [id]);
	}

	const topo = useTopology();
	const topoStore = topo.fromContext ? topo.store : null;
	let topology = $derived(
		topoStore
			? $topoStore
			: (topo.query?.data?.find((t) => t.id === $selectedTopologyId) as
					RenderableTopology | undefined)
	);

	const form = createForm(() => ({ defaultValues: { query: '' } }));

	/** Reactive copy of the query field, which `$derived` cannot read off the form. */
	let query = $state('');
	let inputEl: HTMLInputElement | undefined = $state();

	/** Debounce window for the server search, in ms. Matches RichSelect and DataControls. */
	const SEARCH_THROTTLE_MS = 300;

	/** The text the server is asked about: `query` once typing pauses. */
	let searchedText = $state('');
	// Trailing throttle, so a burst of keystrokes costs one request and the last is never dropped.
	const searchAfterPause = throttle((text: string) => (searchedText = text), SEARCH_THROTTLE_MS, {
		leading: false,
		trailing: true
	});

	// The app searches its site, live or as of the open snapshot; a share viewer provides its own.
	const searcher =
		providedTopologySearcher() ??
		siteTopologySearcher(
			() => topology?.site_id,
			() => $selectedSnapshotId
		);

	const searchQuery = createQuery(() => ({
		queryKey: queryKeys.topologySearch.results(searcher.scope(), searchedText),
		queryFn: () => searcher.search(searchedText),
		enabled: !!searchedText,
		// Matches change with every scan, and no entity invalidation reaches this key.
		staleTime: 0,
		// Keep the last matches drawn while the next request is in flight.
		placeholderData: keepPreviousData
	}));

	$effect(() => {
		// Closed from elsewhere: Escape on the canvas, a selection on the canvas.
		if (!$searchOpen) untrack(resetQuery);
	});

	// Reactively update search filter when query or view changes
	$effect(() => {
		updateSearchFilter(
			topology ?? undefined,
			query,
			$activeView,
			searchedText ? searchQuery.data : undefined
		);
	});

	// Recompute navigable IDs when matches or collapse state change
	$effect(() => {
		recomputeSearchNavigation($searchMatchNodeIds, $collapsedContainers, topology?.nodes ?? []);
	});

	// Once the search is gone (the pane collapsed), its matches stop fading the canvas.
	onDestroy(clearSearch);

	/** A match drawn inside a collapsed container is reached through that container. */
	let hiddenIn = $derived.by(() => {
		const out = new SvelteMap<string, string>();
		for (const [container, ids] of $searchMatchContainerMap) {
			for (const id of ids) out.set(id, container);
		}
		return out;
	});

	/** Make `index` (wrapped) the current match and move the camera onto it. */
	function focusMatch(index: number): string | undefined {
		const ids = $searchNavigableNodeIds;
		if (ids.length === 0) return undefined;
		const wrapped = ((index % ids.length) + ids.length) % ids.length;
		searchActiveIndex.set(wrapped);
		const target = hiddenIn.get(ids[wrapped]) ?? ids[wrapped];
		focusNode(target);
		return target;
	}

	/**
	 * A result picked from the list, or the current one with Enter: it becomes the current match,
	 * the camera moves onto it and it is selected, which shows it in the inspector. The search stays
	 * open with it.
	 */
	function pickMatch(index: number) {
		const node = getNode(focusMatch(index) ?? '');
		if (node) selectNode(node, selectionStores, { keepSearch: true });
	}

	/**
	 * Keys anywhere in the search: the input, or a row the pointer picked, which takes the focus.
	 * Enter picks the current match from the input only; on a button it presses that button.
	 */
	function handleKeydown(event: KeyboardEvent) {
		if (event.key === 'Escape') {
			event.preventDefault();
			event.stopPropagation();
			handleClear();
			inputEl?.focus();
		} else if (event.key === 'Enter' && event.target === inputEl) {
			event.preventDefault();
			pickMatch($searchActiveIndex);
		} else if (event.key === 'ArrowDown') {
			event.preventDefault();
			focusMatch($searchActiveIndex + 1);
		} else if (event.key === 'ArrowUp') {
			event.preventDefault();
			focusMatch($searchActiveIndex - 1);
		}
	}

	function resetQuery() {
		form.reset();
		query = '';
		searchAfterPause.cancel();
		searchedText = '';
	}

	function handleClear() {
		resetQuery();
		clearSearch();
	}

	function handleInput(value: string) {
		query = value;
		searchAfterPause(value.trim());
		// Typing in the pane opens the search, so Escape on the canvas ends it.
		if (value && !$searchOpen) searchOpen.set(true);
	}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div onkeydown={handleKeydown}>
	<form.Field name="query">
		{#snippet children(field)}
			<SearchInput
				{field}
				value={query}
				id={TOPOLOGY_SEARCH_INPUT_ID}
				bind:inputEl
				inset={placement === 'floating'}
				placeholder={topology_searchPlaceholder({
					entities: formatEntityLabel(viewEntityTypes($activeView)),
					view: views.getName($activeView) ?? $activeView
				})}
				shortcut={findShortcut}
				onInput={handleInput}
				onClear={placement === 'panel' ? handleClear : undefined}
				clearShortcut={placement === 'panel' ? 'Esc' : undefined}
			>
				{#snippet trailing()}
					{#if placement === 'floating'}
						<button class="btn-icon p-0.5" onclick={handleClear} aria-label={common_close()}>
							<X class="h-4 w-4" />
						</button>
					{/if}
				{/snippet}
			</SearchInput>
		{/snippet}
	</form.Field>

	{#if query}
		<div
			class="flex items-center justify-between gap-2 pt-1.5 {placement === 'floating'
				? 'px-4'
				: ''}"
		>
			<span class="text-xs whitespace-nowrap text-tertiary">
				{#if $searchNavigableNodeIds.length === 0}
					{topology_searchNoMatches()}
				{:else}
					{topology_searchMatchCount({
						current: String($searchActiveIndex + 1),
						total: String($searchNavigableNodeIds.length)
					})}
				{/if}
			</span>
			<div class="flex items-center gap-0.5">
				<button
					class="btn-icon p-0.5"
					onclick={() => focusMatch($searchActiveIndex - 1)}
					disabled={$searchNavigableNodeIds.length === 0}
					aria-label={common_previous()}
				>
					<ChevronUp class="h-4 w-4" />
				</button>
				<button
					class="btn-icon p-0.5"
					onclick={() => focusMatch($searchActiveIndex + 1)}
					disabled={$searchNavigableNodeIds.length === 0}
					aria-label={common_next()}
				>
					<ChevronDown class="h-4 w-4" />
				</button>
			</div>
		</div>
		{#if $searchNavigableNodeIds.length > 0}
			<div class={placement === 'floating' ? 'px-1 pb-1' : ''}>
				<TopologySearchResults
					groups={$searchMatchGroups}
					activeIndex={$searchActiveIndex}
					{topology}
					onPick={pickMatch}
				/>
			</div>
		{/if}
	{/if}
</div>

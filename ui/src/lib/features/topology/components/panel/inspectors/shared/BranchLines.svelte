<script lang="ts">
	import type { Snippet } from 'svelte';

	/**
	 * The entities that belong to a host, each joined to it by a line ending at its glyph: an
	 * entity's row icon, or a subsection's chevron (each marks its glyph `data-branch-target`).
	 * Measured from the rendered glyphs, so a line meets the glyph's centre however tall its row
	 * grows (a name that wraps, tags under the host).
	 *
	 * With an `anchor` (the host chip's glyph), a line drops from under it and the children are
	 * indented beside it. Without one, the children sit under a section heading that names the host,
	 * and each gets a tick off that section's guide line.
	 */
	let {
		anchor = null,
		children
	}: {
		/** The host's glyph the lines drop from. */
		anchor?: Element | null;
		children: Snippet;
	} = $props();

	/** Where a section body's guide line sits, left of the body's content (`InspectorSection`). */
	const SECTION_LINE_X = -15;
	/** Space between a line's end and the glyph it points at. */
	const GAP = 3;

	let container = $state<HTMLDivElement>();
	let body = $state<HTMLDivElement>();
	let geometry = $state<{ x: number; top: number; targets: { y: number; end: number }[] } | null>(
		null
	);

	function measure() {
		if (!container || !body) return;
		const box = container.getBoundingClientRect();
		const targets = [...body.children].flatMap((child) => {
			const glyph = child.querySelector('[data-branch-target]');
			if (!glyph) return [];
			const rect = glyph.getBoundingClientRect();
			return [{ y: rect.top + rect.height / 2 - box.top, end: rect.left - box.left - GAP }];
		});
		if (anchor) {
			const rect = anchor.getBoundingClientRect();
			geometry = {
				x: rect.left + rect.width / 2 - box.left,
				top: rect.bottom - box.top + GAP,
				targets
			};
		} else {
			geometry = { x: SECTION_LINE_X, top: 0, targets };
		}
	}

	$effect(() => {
		if (!container) return;
		void anchor;
		// Remeasure on the next frame, not inside the delivery: drawing the lines changes nothing's
		// size, but a row resizing as it renders would otherwise raise the ResizeObserver loop error.
		let frame = requestAnimationFrame(measure);
		const observer = new ResizeObserver(() => {
			cancelAnimationFrame(frame);
			frame = requestAnimationFrame(measure);
		});
		observer.observe(container);
		if (anchor) observer.observe(anchor);
		return () => {
			observer.disconnect();
			cancelAnimationFrame(frame);
		};
	});

	let last = $derived(geometry?.targets.at(-1) ?? null);
</script>

<div bind:this={container} class="relative">
	{#if geometry && last}
		{#if anchor}
			<!-- Down from the host, turning into the last child; the others branch off it. -->
			<span
				aria-hidden="true"
				class="pointer-events-none absolute rounded-bl border-b border-l border-(--color-border)"
				style:left="{geometry.x - 0.5}px"
				style:top="{geometry.top}px"
				style:height="{last.y - geometry.top + 0.5}px"
				style:width="{last.end - geometry.x}px"
			></span>
			<!-- stripe-exempt: decorative branch lines -->
			{#each geometry.targets.slice(0, -1) as target, i (i)}
				<span
					aria-hidden="true"
					class="pointer-events-none absolute border-t border-(--color-border)"
					style:left="{geometry.x}px"
					style:top="{target.y - 0.5}px"
					style:width="{target.end - geometry.x}px"
				></span>
			{/each}
		{:else}
			<!-- stripe-exempt: decorative ticks off the section's guide line -->
			{#each geometry.targets as target, i (i)}
				<span
					aria-hidden="true"
					class="pointer-events-none absolute border-t border-(--color-border)"
					style:left="{geometry.x}px"
					style:top="{target.y - 0.5}px"
					style:width="{target.end - geometry.x}px"
				></span>
			{/each}
		{/if}
	{/if}
	<div bind:this={body} class="space-y-2" class:pl-6={!!anchor}>
		{@render children()}
	</div>
</div>

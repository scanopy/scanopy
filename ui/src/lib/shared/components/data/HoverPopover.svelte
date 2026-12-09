<script lang="ts">
	import type { Snippet } from 'svelte';
	import Popover from '#lib/shared/components/data/Popover.svelte';

	/**
	 * A tooltip that can hold a link: why a control is unavailable and what to do about it. Opens
	 * on hover or tap and stays open while the pointer is inside it, so its link can be reached.
	 * The listeners sit on this wrapper, not the control: a disabled control fires no pointer
	 * events of its own.
	 */
	let {
		content,
		children,
		class: className = ''
	}: {
		/** What the popover shows. Null leaves the wrapper inert. */
		content: Snippet | null;
		children: Snippet;
		class?: string;
	} = $props();

	let anchor = $state<HTMLElement | null>(null);
	let isOpen = $state(false);
	let entered = false;
	let openTimeout: ReturnType<typeof setTimeout> | undefined;
	let closeTimeout: ReturnType<typeof setTimeout> | undefined;

	function close() {
		clearTimeout(openTimeout);
		clearTimeout(closeTimeout);
		entered = false;
		isOpen = false;
	}

	function handlePointerEnter(e: PointerEvent) {
		if (!content || e.pointerType === 'touch') return;
		clearTimeout(closeTimeout);
		openTimeout = setTimeout(() => (isOpen = true), 300);
	}

	// A touch pointer leaves as soon as the finger lifts, so a tap-opened popover would close the
	// moment it appeared. It closes on a tap outside instead.
	function handlePointerLeave(e?: PointerEvent) {
		if (e?.pointerType === 'touch') return;
		clearTimeout(openTimeout);
		closeTimeout = setTimeout(() => {
			if (!entered) close();
		}, 150);
	}

	// A touch has no hover, so a tap opens it.
	function handlePointerDown(e: PointerEvent) {
		if (!content || e.pointerType !== 'touch') return;
		clearTimeout(closeTimeout);
		isOpen = true;
	}

	$effect(() => {
		if (!content) close();
	});
</script>

<span
	bind:this={anchor}
	role="presentation"
	class={className}
	onpointerenter={handlePointerEnter}
	onpointerleave={handlePointerLeave}
	onpointerdown={handlePointerDown}
>
	{@render children()}
</span>

{#if content}
	<Popover
		triggerElement={anchor}
		{isOpen}
		onClose={close}
		onMouseEnter={() => {
			clearTimeout(closeTimeout);
			entered = true;
		}}
		onMouseLeave={() => {
			entered = false;
			handlePointerLeave();
		}}
	>
		{@render content()}
	</Popover>
{/if}

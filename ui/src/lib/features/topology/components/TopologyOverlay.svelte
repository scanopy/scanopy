<script lang="ts">
	/**
	 * A modal that takes over the topology view rather than the whole window.
	 *
	 * Four things use one: the L2 setup prompt, the filters-emptied-this-view state, the dependency
	 * tutorial and the application wizard. Each is a shroud over the viewer plus a non-dismissable
	 * modal anchored inside `#topology-view-area`, which is the same three parts every time — the
	 * shroud, `GenericModal`'s `anchor="container"`, and the prop quartet that stops the user
	 * closing a state they have to act on.
	 *
	 * The options pane sits beside the view area, not over it, so the filters that emptied a view
	 * stay reachable while the shroud is up.
	 */
	import type { Snippet } from 'svelte';
	import GenericModal from '#lib/shared/components/layout/GenericModal.svelte';
	import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';

	let {
		title,
		size = 'sm',
		fixedHeight = false,
		children,
		actions = [],
		footerLayout = 'row'
	}: {
		title: string;
		size?: 'sm' | 'md' | 'lg' | 'xl' | 'full' | 'max';
		fixedHeight?: boolean;
		children: Snippet;
		/** The modal's footer actions. */
		actions?: ModalAction[];
		/** `stack` widens the primary action across the footer, under the body. */
		footerLayout?: 'row' | 'stack';
	} = $props();
</script>

<!-- Shroud over the topology viewer -->
<div class="absolute inset-0 z-20 bg-black/60 backdrop-blur-xs"></div>

<GenericModal
	{title}
	{size}
	{fixedHeight}
	isOpen={true}
	anchor="container"
	{actions}
	{footerLayout}
	showCloseButton={false}
	preventCloseOnClickOutside={true}
	showBackdrop={false}
>
	{@render children()}
</GenericModal>

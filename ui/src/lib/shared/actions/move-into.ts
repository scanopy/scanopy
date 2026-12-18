/**
 * Svelte action that moves its element into `target`, elsewhere in the document, and removes it
 * when the component goes. For markup that belongs to one component but must sit outside it: a
 * hint in a body-level layer, the topology viewer's controls in the app's top bar.
 */
export function moveInto(node: HTMLElement, target: HTMLElement) {
	target.appendChild(node);
	return {
		update(next: HTMLElement) {
			if (next !== node.parentElement) next.appendChild(node);
		},
		destroy() {
			node.remove();
		}
	};
}

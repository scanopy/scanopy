const FADE = '1.5rem';

/**
 * Fades `node`'s top or bottom edge, via mask-image, wherever content continues past it, and
 * clears the fade when it doesn't overflow. Returns whether content continues below.
 */
export function applyScrollFade(node: HTMLElement): boolean {
	const { scrollTop, scrollHeight, clientHeight } = node;
	if (scrollHeight - clientHeight <= 1) {
		clearScrollFade(node);
		return false;
	}

	const atTop = scrollTop <= 1;
	const atBottom = scrollTop + clientHeight >= scrollHeight - 1;

	let mask: string;
	if (atTop) {
		mask = `linear-gradient(to bottom, black calc(100% - ${FADE}), transparent)`;
	} else if (atBottom) {
		mask = `linear-gradient(to bottom, transparent, black ${FADE})`;
	} else {
		mask = `linear-gradient(to bottom, transparent, black ${FADE}, black calc(100% - ${FADE}), transparent)`;
	}

	node.style.maskImage = mask;
	node.style.webkitMaskImage = mask;
	return !atBottom;
}

export function clearScrollFade(node: HTMLElement) {
	node.style.maskImage = '';
	node.style.webkitMaskImage = '';
}

/**
 * Svelte action: adds top/bottom fade via mask-image when content overflows.
 * Usage: <div use:scrollFade class="max-h-32 overflow-y-auto">
 */
export function scrollFade(node: HTMLElement) {
	const update = () => applyScrollFade(node);

	requestAnimationFrame(update);
	node.addEventListener('scroll', update, { passive: true });
	const ro = new ResizeObserver(update);
	ro.observe(node);

	return {
		destroy() {
			node.removeEventListener('scroll', update);
			ro.disconnect();
			clearScrollFade(node);
		}
	};
}

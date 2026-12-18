<!--
	The badge on a sidebar item, and on a heading that repeats one: a dot, or a pill with `count`.
	Both are one height, so a badge with a count and one without match. The count is white, except on
	a light badge color (amber, yellow), where it is near-black. `class` places it, such as on the
	corner of an icon. `pulse` adds a halo in the badge's color that pings, for users who allow motion.
-->
<script lang="ts">
	let {
		color,
		count,
		pulse = false,
		class: className = ''
	}: {
		/** A CSS `rgb(r, g, b)` color, such as a color helper's `rgb`. */
		color: string;
		count?: number;
		/** Ping a halo behind the badge, to draw the eye to its entry. */
		pulse?: boolean;
		class?: string;
	} = $props();

	// WCAG relative luminance of `color`. Above 0.4 (amber-500 and yellow-500 sit at 0.44 and 0.50;
	// red, orange, purple and blue at 0.33 or below), white text loses to dark.
	let isLight = $derived.by(() => {
		const channels = color
			.match(/\d+(\.\d+)?/g)
			?.slice(0, 3)
			.map(Number);
		if (!channels || channels.length < 3) return false;
		const [r, g, b] = channels.map((c) => {
			const s = c / 255;
			return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
		});
		return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.4;
	});
</script>

<span class="inline-flex {className}">
	{#if pulse}
		<span
			class="absolute inset-0 rounded-full opacity-75 motion-safe:animate-ping"
			style="background-color: {color}"
		></span>
	{/if}
	{#if count === undefined}
		<span class="relative inline-block h-3.5 w-3.5 rounded-full" style="background-color: {color}"
		></span>
	{:else}
		<span
			class="relative inline-block h-3.5 min-w-3.5 rounded-full px-1 text-center text-[9px] leading-3.5 font-bold {isLight
				? 'text-gray-950'
				: 'text-white'}"
			style="background-color: {color}"
		>
			{count}
		</span>
	{/if}
</span>

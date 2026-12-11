<script lang="ts">
	import Prism from '#lib/shared/utils/prism/index.ts';

	let {
		source,
		language,
		showLineNumbers = false
	}: {
		source: string;
		/** A Prism language that `utils/prism/index.ts` loads. */
		language?: string;
		showLineNumbers?: boolean;
	} = $props();

	// Prism rewrites the element's children, so the source goes in as text and the language as a
	// class before every highlight, rather than through the template. The attachment reruns when
	// either changes.
	function highlight(code: HTMLElement) {
		code.textContent = source;
		code.className = language ? `language-${language} prism--code` : '';
		Prism.highlightElement(code);
	}
</script>

<pre class="prism--code-container" class:line-numbers={showLineNumbers}><code {@attach highlight}
	></code></pre>

<style>
	:global(.prism--code-container) {
		white-space: normal !important;
	}

	:global(.prism--code) {
		white-space: pre !important;
	}
</style>

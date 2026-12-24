import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import InlineDanger from '#lib/shared/components/feedback/InlineDanger.svelte';
import InlineInfo from '#lib/shared/components/feedback/InlineInfo.svelte';
import InlineSuccess from '#lib/shared/components/feedback/InlineSuccess.svelte';
import InlineWarning from '#lib/shared/components/feedback/InlineWarning.svelte';

const MARKUP = '<img src=x onerror="alert(1)">';

describe('inline feedback shows its text as plain text', () => {
	it.each([
		['InlineDanger', InlineDanger],
		['InlineInfo', InlineInfo],
		['InlineSuccess', InlineSuccess],
		['InlineWarning', InlineWarning]
	])('%s', (_name, component) => {
		const { body } = render(component, { props: { title: MARKUP, body: MARKUP } });

		expect(body).not.toContain('<img');
		expect(body.match(/&lt;img/g)).toHaveLength(2);
	});
});

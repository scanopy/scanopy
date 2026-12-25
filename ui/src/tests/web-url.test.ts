import { describe, expect, it } from 'vitest';
import { webUrl } from '#lib/shared/utils/web-url.ts';

describe('webUrl', () => {
	it.each(['https://10.0.0.2', 'http://switch.lan:8080/login', ' https://10.0.0.2 '])(
		'links %s',
		(value) => expect(webUrl(value)).toBe(value.trim())
	);

	it.each([
		'javascript:alert(1)',
		' JavaScript:alert(1)',
		'java\nscript:alert(1)',
		'data:text/html,<script>alert(1)</script>',
		'file:///etc/passwd',
		'10.0.0.2',
		'switch.lan',
		'',
		null
	])('does not link %s', (value) => expect(webUrl(value)).toBeNull());
});

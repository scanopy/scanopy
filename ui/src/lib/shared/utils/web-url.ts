/**
 * `value` when it is an http or https address, else null. A device or a person can supply an
 * address, and a link to any other scheme (`javascript:`, `data:`, `file:`) can run code or open a
 * local file.
 */
export function webUrl(value: string | null | undefined): string | null {
	const text = value?.trim();
	if (!text) return null;
	try {
		const { protocol } = new URL(text);
		return protocol === 'http:' || protocol === 'https:' ? text : null;
	} catch {
		return null;
	}
}

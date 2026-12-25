import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Text rendered as HTML runs any script inside it. ESLint reports `{@html}`, but a comment can
 * silence it, and a comment saying that every caller is safe stops being true with the next caller.
 * This list is the only way to allow one. Add to it only when the expression itself makes the value
 * safe, whoever passes it.
 */
const ALLOWED: Record<string, string> = {
	// Goes through DOMPurify on the same line.
	'lib/features/release-notes/ReleaseNotesModal.svelte': '{@html sanitize(release.html)}',
	// An SVG that generate-fixtures checks before it writes logos.json.
	'lib/shared/components/data/LogoIcon.svelte': '{@html markup}'
};

const RAW_HTML =
	/\{@html[^}]*\}|\.(?:inner|outer)HTML\s*=(?!=)[^;\n]*|\.insertAdjacentHTML\([^;\n]*|document\.write(?:ln)?\([^;\n]*|\.createContextualFragment\([^;\n]*|\bsrcdoc=[^\s>]*/g;

function rawHtml(source: string): string[] {
	return source.match(RAW_HTML) ?? [];
}

const SRC = join(import.meta.dirname, '..');

function sources(dir: string): string[] {
	return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
		const path = join(dir, entry.name);
		if (entry.isDirectory()) {
			return ['paraglide', 'tests'].includes(entry.name) ? [] : sources(path);
		}
		return /\.(svelte|ts|js|html)$/.test(entry.name) ? [path] : [];
	});
}

describe('raw HTML', () => {
	it.each([
		'<p>{@html body}</p>',
		'el.innerHTML = name;',
		"el.insertAdjacentHTML('beforeend', name)",
		'<iframe srcdoc={page}></iframe>'
	])('is found in %s', (source) => {
		expect(rawHtml(source)).toHaveLength(1);
	});

	it('is used only where the expression makes it safe', () => {
		const found = sources(SRC).flatMap((path) =>
			rawHtml(readFileSync(path, 'utf8')).map((use) => [relative(SRC, path), use])
		);

		expect(Object.fromEntries(found)).toEqual(ALLOWED);
		expect(found).toHaveLength(Object.keys(ALLOWED).length);
	});
});

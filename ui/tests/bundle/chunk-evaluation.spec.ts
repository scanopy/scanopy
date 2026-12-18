import { test, expect } from '@playwright/test';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative, resolve, sep } from 'node:path';

/**
 * Every chunk of the production build evaluates without throwing.
 *
 * `vite dev` runs modules unbundled, in import order. The production build bundles them, and
 * Rolldown runs a CommonJS module (wrapped in a lazy `require_x()`) in the body of its importer,
 * after that importer's ESM imports. A library that relies on import order then breaks only in
 * production. v0.20.5 shipped that way: Prism's line-numbers plugin ran before Prism core and
 * threw `Cannot set properties of undefined (setting 'lineNumbers')` wherever CodeContainer
 * loaded.
 *
 * Each chunk is imported on a fresh page, as a user's first lazy load of that chunk would be, so
 * no other chunk can set up shared globals first and hide an order bug. It catches throws while
 * a chunk evaluates, not bugs that surface only when a component later calls into the code.
 *
 * Reads build/ by default; BUNDLE_DIR points it at another build.
 */

const BUILD_DIR = resolve(process.env.BUNDLE_DIR ?? 'build');
const ORIGIN = 'http://localhost:4799';
const BLANK_PAGE = '/__chunk-evaluation';

const CONTENT_TYPES: Record<string, string> = {
	'.js': 'text/javascript',
	'.css': 'text/css',
	'.json': 'application/json',
	'.svg': 'image/svg+xml',
	'.wasm': 'application/wasm'
};

function listChunks(dir: string): string[] {
	return readdirSync(dir).flatMap((name) => {
		const path = join(dir, name);
		if (statSync(path).isDirectory()) return listChunks(path);
		return extname(name) === '.js' ? [path] : [];
	});
}

const chunks = listChunks(join(BUILD_DIR, '_app', 'immutable')).map(
	(path) => '/' + relative(BUILD_DIR, path).split(sep).join('/')
);

// index.html boots SvelteKit with `kit.init(payload)`, which hands modules the public env they
// read while they evaluate, then `kit.start(...)`. Each page runs the init and stops there:
// starting the app would need a backend.
const START_ENTRY = chunks.find((chunk) => chunk.startsWith('/_app/immutable/entry/start.'));

test('every production chunk evaluates without an error', async ({ browser }) => {
	expect(chunks.length, `no chunks under ${BUILD_DIR}; run npm run build first`).toBeGreaterThan(0);

	expect(START_ENTRY, 'no SvelteKit start entry in the build').toBeTruthy();

	const failures: string[] = [];

	for (const chunk of chunks) {
		const context = await browser.newContext();
		const page = await context.newPage();
		const errors: string[] = [];

		await page.route(`${ORIGIN}/**`, (route) => {
			const path = decodeURIComponent(new URL(route.request().url()).pathname);
			if (path === BLANK_PAGE) {
				return route.fulfill({ contentType: 'text/html', body: '<!doctype html><html></html>' });
			}
			const file = resolve(BUILD_DIR, '.' + path);
			try {
				if (!file.startsWith(BUILD_DIR + sep) || !statSync(file).isFile()) throw new Error();
				return route.fulfill({
					contentType: CONTENT_TYPES[extname(file)] ?? 'application/octet-stream',
					body: readFileSync(file)
				});
			} catch {
				return route.fulfill({ status: 404, body: '' });
			}
		});
		page.on('pageerror', (error) => errors.push(`uncaught: ${error.message}`));
		page.on('console', (message) => {
			// There is no API behind this page, so requests a chunk makes at load fail. Those are
			// not evaluation errors.
			if (message.type() === 'error' && !message.text().startsWith('Failed to load resource')) {
				errors.push(`console.error: ${message.text()}`);
			}
		});

		await page.goto(ORIGIN + BLANK_PAGE);
		const importError = await page.evaluate(
			async ({ url, envModule, startEntry }) => {
				try {
					const { env } = await import(envModule);
					const kit = await import(startEntry);
					kit.init({ base: '', env });
					await import(url);
					return null;
				} catch (error) {
					return error instanceof Error ? `${error.name}: ${error.message}` : String(error);
				}
			},
			{ url: chunk, envModule: '/_app/env.js', startEntry: START_ENTRY! }
		);
		if (importError) errors.push(`import: ${importError}`);

		if (errors.length > 0) failures.push(`${chunk}\n  ${errors.join('\n  ')}`);
		await context.close();
	}

	expect(failures, `chunks that failed to evaluate:\n${failures.join('\n')}`).toEqual([]);
});

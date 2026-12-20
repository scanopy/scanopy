#!/usr/bin/env node

/**
 * Merges generated error messages into the main en.json translation file.
 *
 * This script:
 * 1. Reads the generated error-messages.json (from Rust ErrorCode enum)
 * 2. Reads the existing messages/en.json
 * 3. Replaces its errors_* keys with the generated ones
 * 4. Preserves manual translations and other keys
 * 5. Writes the merged result back to en.json when it changed
 *
 * Skipped when error-messages.json, this script and en.json are unchanged since the last run
 * (build-cache.js).
 *
 * Run via: make generate-error-codes
 */

import { readFileSync, existsSync } from 'fs';
import { join, dirname } from 'path';
import { fileURLToPath } from 'url';
import { cachedOutput, fingerprint } from './build-cache.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const UI_DIR = join(__dirname, '..');
const PROJECT_ROOT = join(UI_DIR, '..');

const GENERATED_FILE = join(UI_DIR, 'src/lib/generated/error-messages.json');
const MESSAGES_FILE = join(PROJECT_ROOT, 'messages/en.json');

function main() {
	if (!existsSync(GENERATED_FILE)) {
		console.error(`Error: Generated file not found: ${GENERATED_FILE}`);
		console.error('Run `cargo run --bin generate-error-codes` first');
		process.exit(1);
	}

	const generated = readFileSync(GENERATED_FILE);
	cachedOutput({
		step: 'error-messages',
		output: MESSAGES_FILE,
		inputHash: fingerprint(readFileSync(fileURLToPath(import.meta.url)), generated),
		label: 'errors_* keys in en.json',
		build: () => {
			/** @type {Record<string, string>} */
			const errorMessages = JSON.parse(generated.toString('utf-8'));
			/** @type {Record<string, string>} */
			const existing = existsSync(MESSAGES_FILE)
				? JSON.parse(readFileSync(MESSAGES_FILE, 'utf-8'))
				: {};

			/** @type {Record<string, string>} */
			const merged = {};
			for (const [key, value] of Object.entries(existing)) {
				if (!key.startsWith('errors_')) merged[key] = value;
			}
			Object.assign(merged, errorMessages);

			/** @type {Record<string, string>} */
			const sorted = {};
			for (const key of Object.keys(merged).sort()) sorted[key] = merged[key];
			console.log(`Merged ${Object.keys(errorMessages).length} errors_* keys into en.json`);
			return JSON.stringify(sorted, null, '\t') + '\n';
		}
	});
}

main();

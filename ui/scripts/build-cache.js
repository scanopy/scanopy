#!/usr/bin/env node
/**
 * Build records: what each generated output was built from, so a step skips the outputs whose
 * inputs haven't changed. One format for every generator, Rust (`server::shared::build_cache`)
 * and Node (this file):
 *
 * - A record is a flat JSON object mapping an output's name to the fingerprint it was built from,
 *   written with sorted keys and two-space indent. The logo catalog's `.logo-cache.json` is one,
 *   with the logo's URL as the fingerprint.
 * - Every other record maps a repo-relative output path to `"<input sha256> <output sha256>"`.
 *   The entry is fresh when the step computes the same input hash and the file on disk still
 *   hashes to the recorded output hash, so a hand-edited or deleted output rebuilds.
 * - A missing or unreadable record, or one with a non-string value, reads as empty: every entry
 *   rebuilds.
 * - `--force` (`make … FORCE=1`, and every `make` run under CI) ignores records and rebuilds
 *   everything, then records the result.
 *
 * Records other than the logo catalog's live in the gitignored `.generate-cache/<step>.json`.
 *
 * As a CLI it gates a cargo generator, which has to be decided before cargo builds:
 *
 *   node build-cache.js cargo <step> [--force] -- <command…>
 *
 * The key is the content of every file under backend/ except target/, `rustc -V` and the
 * command. When `.generate-cache/<step>.json` records that key and every output it lists is
 * unchanged, it prints one line and exits. Otherwise it runs the command with
 * `--cache-record <path> --cache-key <key>` appended, and the generator records its outputs
 * after a complete run.
 */

import { createHash } from 'node:crypto';
import { execFileSync, spawnSync } from 'node:child_process';
import {
	existsSync,
	mkdirSync,
	readdirSync,
	readFileSync,
	renameSync,
	rmSync,
	statSync,
	writeFileSync
} from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
export const CACHE_DIR = join(ROOT, '.generate-cache');
export const FORCE = process.argv.includes('--force');

/** @param {string | Buffer} data */
export function sha256(data) {
	return createHash('sha256').update(data).digest('hex');
}

/**
 * One hash over several inputs. Each part is length-prefixed, so `('ab', 'c')` and `('a', 'bc')`
 * differ.
 * @param {...(string | Buffer)} parts
 */
export function fingerprint(...parts) {
	const hash = createHash('sha256');
	for (const part of parts) {
		const bytes = typeof part === 'string' ? Buffer.from(part, 'utf8') : part;
		const length = Buffer.alloc(8);
		length.writeBigUInt64BE(BigInt(bytes.length));
		hash.update(length).update(bytes);
	}
	return hash.digest('hex');
}

/**
 * A hash over every file's path and content under `dir`, skipping directories named in `skip`.
 * @param {string} dir
 * @param {string[]} [skip]
 */
export function treeFingerprint(dir, skip = []) {
	/** @type {string[]} */
	const parts = [];
	/** @param {string} current */
	const walk = (current) => {
		for (const name of readdirSync(current).sort()) {
			const path = join(current, name);
			const stat = statSync(path);
			if (stat.isDirectory()) {
				if (!skip.includes(relative(dir, path))) walk(path);
			} else if (stat.isFile()) {
				parts.push(relative(dir, path).split(sep).join('/'), sha256(readFileSync(path)));
			}
		}
	};
	walk(dir);
	return fingerprint(...parts);
}

/**
 * The installed version of a UI package, for steps whose output depends on it.
 * @param {string} name
 */
export function packageVersion(name) {
	return JSON.parse(readFileSync(join(ROOT, 'ui/node_modules', name, 'package.json'), 'utf8'))
		.version;
}

/** A path relative to the repo root, as records name outputs. @param {string} path */
export function recordName(path) {
	return relative(ROOT, resolve(path)).split(sep).join('/');
}

/**
 * @param {string} path
 * @returns {Record<string, string>}
 */
export function readRecord(path) {
	try {
		const record = JSON.parse(readFileSync(path, 'utf8'));
		if (record === null || typeof record !== 'object' || Array.isArray(record)) return {};
		if (!Object.values(record).every((value) => typeof value === 'string')) return {};
		return record;
	} catch {
		return {};
	}
}

/**
 * Writes the record with sorted keys, only when it changed, through a temporary file so an
 * interrupted write leaves the old record or none.
 * @param {string} path
 * @param {Record<string, string>} record
 */
export function writeRecord(path, record) {
	/** @type {Record<string, string>} */
	const sorted = {};
	for (const key of Object.keys(record).sort()) sorted[key] = record[key];
	const json = JSON.stringify(sorted, null, 2);
	if (existsSync(path) && readFileSync(path, 'utf8') === json) return;
	mkdirSync(dirname(path), { recursive: true });
	writeFileSync(`${path}.tmp`, json);
	renameSync(`${path}.tmp`, path);
}

/**
 * @param {string} inputHash
 * @param {string | Buffer} output
 */
export function entryValue(inputHash, output) {
	return `${inputHash} ${sha256(output)}`;
}

/**
 * Whether the output at `path` was built from `inputHash` and is unchanged since.
 * @param {Record<string, string>} record
 * @param {string} path
 * @param {string} inputHash
 * @param {{ force?: boolean }} [options]
 */
export function isFresh(record, path, inputHash, { force = FORCE } = {}) {
	if (force) return false;
	const [recordedInput, recordedOutput] = (record[recordName(path)] ?? '').split(' ');
	if (recordedInput !== inputHash || !existsSync(path)) return false;
	return sha256(readFileSync(path)) === recordedOutput;
}

/**
 * Whether every output a record lists was built from `inputHash` and is unchanged. An empty
 * record is never fresh.
 * @param {Record<string, string>} record
 * @param {string} inputHash
 * @param {{ force?: boolean }} [options]
 */
export function isStepFresh(record, inputHash, options) {
	const names = Object.keys(record);
	return (
		names.length > 0 && names.every((name) => isFresh(record, join(ROOT, name), inputHash, options))
	);
}

/**
 * A step's record, `.generate-cache/<step>.json` unless `path` is given.
 * @param {string} step
 * @param {{ path?: string, force?: boolean }} [options]
 */
export function stepRecord(step, { path = join(CACHE_DIR, `${step}.json`), force = FORCE } = {}) {
	const record = readRecord(path);
	return {
		/** @param {string} output @param {string} inputHash */
		isFresh: (output, inputHash) => isFresh(record, output, inputHash, { force }),
		/**
		 * Writes `content` to `output` when it differs from the file, and records it.
		 * @param {string} output
		 * @param {string} inputHash
		 * @param {string | Buffer} content
		 * @returns {boolean} whether the file was written
		 */
		put(output, inputHash, content) {
			const bytes = typeof content === 'string' ? Buffer.from(content) : content;
			const written = !(existsSync(output) && readFileSync(output).equals(bytes));
			if (written) {
				mkdirSync(dirname(output), { recursive: true });
				writeFileSync(output, bytes);
			}
			record[recordName(output)] = entryValue(inputHash, bytes);
			return written;
		},
		/** Keeps only the entries for `outputs`. @param {string[]} outputs */
		retain(outputs) {
			const keep = new Set(outputs.map(recordName));
			for (const name of Object.keys(record)) if (!keep.has(name)) delete record[name];
		},
		save: () => writeRecord(path, record)
	};
}

/**
 * A one-output step: skips with one line when `output` is fresh for `inputHash`, otherwise calls
 * `build`, writes what it returns when that differs from the file, and records it.
 * @param {{ step: string, output: string, inputHash: string, label: string, build: () => string | Buffer }} options
 * @returns {boolean} whether the file was written
 */
export function cachedOutput({ step, output, inputHash, label, build }) {
	const record = stepRecord(step);
	if (record.isFresh(output, inputHash)) {
		console.log(`${label} unchanged`);
		return false;
	}
	const written = record.put(output, inputHash, build());
	record.save();
	return written;
}

/**
 * @param {string} step
 * @param {string[]} command
 */
function cargoStep(step, command) {
	const recordPath = join(CACHE_DIR, `${step}.json`);
	const key = fingerprint(
		step,
		command.join('\0'),
		execFileSync('rustc', ['-V'], { encoding: 'utf8' }),
		treeFingerprint(join(ROOT, 'backend'), ['target'])
	);
	if (isStepFresh(readRecord(recordPath), key)) {
		console.log(`${step}: backend unchanged, skipping cargo`);
		return 0;
	}
	// A run that fails part-way leaves no record, so the next run starts over.
	rmSync(recordPath, { force: true });
	const args = [...command.slice(1)];
	if (!args.includes('--')) args.push('--');
	args.push('--cache-record', recordPath, '--cache-key', key);
	const result = spawnSync(command[0], args, { stdio: 'inherit' });
	if (result.error) throw result.error;
	return result.status ?? 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const [mode, step, ...rest] = process.argv.slice(2);
	const separator = rest.indexOf('--');
	if (mode !== 'cargo' || !step || separator === -1 || separator === rest.length - 1) {
		console.error('usage: build-cache.js cargo <step> [--force] -- <command…>');
		process.exit(64);
	}
	process.exit(cargoStep(step, rest.slice(separator + 1)));
}

import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {
	entryValue,
	fingerprint,
	isFresh,
	isStepFresh,
	readRecord,
	recordName,
	stepRecord,
	writeRecord
} from '../../scripts/build-cache.js';

let dir: string;
let output: string;

beforeEach(() => {
	dir = fs.mkdtempSync(path.join(os.tmpdir(), 'build-cache-'));
	output = path.join(dir, 'out.json');
	fs.writeFileSync(output, 'built');
});

afterEach(() => {
	fs.rmSync(dir, { recursive: true, force: true });
});

const recordFor = (inputHash: string, bytes = 'built') => ({
	[recordName(output)]: entryValue(inputHash, bytes)
});

describe('build records', () => {
	it('an unchanged output from the same input is fresh', () => {
		expect(isFresh(recordFor('in'), output, 'in', { force: false })).toBe(true);
	});

	it('a changed input misses', () => {
		expect(isFresh(recordFor('in'), output, 'other', { force: false })).toBe(false);
	});

	it('an edited or deleted output misses', () => {
		const record = recordFor('in');
		fs.writeFileSync(output, 'hand-edited');
		expect(isFresh(record, output, 'in', { force: false })).toBe(false);
		fs.rmSync(output);
		expect(isFresh(record, output, 'in', { force: false })).toBe(false);
	});

	it('force misses a fresh entry', () => {
		expect(isFresh(recordFor('in'), output, 'in', { force: true })).toBe(false);
	});

	it('a corrupt or missing record reads as empty, so the step runs', () => {
		const recordPath = path.join(dir, 'record.json');
		expect(readRecord(recordPath)).toEqual({});
		for (const corrupt of ['{not json', '["a"]', '{"out.json": 3}', '', 'null']) {
			fs.writeFileSync(recordPath, corrupt);
			expect(readRecord(recordPath)).toEqual({});
			expect(isStepFresh(readRecord(recordPath), 'in', { force: false })).toBe(false);
		}
	});

	it('writes sorted, reads back, and leaves an unchanged record alone', () => {
		const recordPath = path.join(dir, 'nested/record.json');
		writeRecord(recordPath, { b: '2', a: '1' });
		expect(Object.keys(readRecord(recordPath))).toEqual(['a', 'b']);
		const before = fs.statSync(recordPath).mtimeMs;
		writeRecord(recordPath, { a: '1', b: '2' });
		expect(fs.statSync(recordPath).mtimeMs).toBe(before);
	});

	it('a step is fresh only when every recorded output is', () => {
		const second = path.join(dir, 'second.json');
		fs.writeFileSync(second, 'other');
		const record = {
			[recordName(output)]: entryValue('key', 'built'),
			[recordName(second)]: entryValue('key', 'other')
		};
		expect(isStepFresh(record, 'key', { force: false })).toBe(true);
		fs.writeFileSync(second, 'changed');
		expect(isStepFresh(record, 'key', { force: false })).toBe(false);
	});

	it('records what it writes, and skips writing identical content', () => {
		const recordPath = path.join(dir, 'step.json');
		const step = stepRecord('test', { path: recordPath, force: false });
		expect(step.isFresh(output, 'in')).toBe(false);
		expect(step.put(output, 'in', 'built')).toBe(false);
		expect(step.put(output, 'in2', 'rebuilt')).toBe(true);
		step.save();

		const reread = stepRecord('test', { path: recordPath, force: false });
		expect(reread.isFresh(output, 'in2')).toBe(true);
		expect(stepRecord('test', { path: recordPath, force: true }).isFresh(output, 'in2')).toBe(
			false
		);
	});

	it('fingerprints keep part boundaries', () => {
		expect(fingerprint('ab', 'c')).not.toBe(fingerprint('a', 'bc'));
		expect(fingerprint('a', Buffer.from('b'))).toBe(fingerprint('a', 'b'));
	});
});

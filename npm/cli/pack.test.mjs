// Packs the npm packages, installs them as npm would, and runs the launcher on this platform.
//
//   node --test npm/cli/pack.test.mjs

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const platforms = JSON.parse(readFileSync(join(here, 'platforms.json'), 'utf8'));
const own = platforms.find(({ os, cpu }) => os === process.platform && cpu === process.arch);

// npm is a script on Windows, which only a shell starts.
const npm = (args, cwd) =>
	execFileSync('npm', args, { cwd, encoding: 'utf8', shell: process.platform === 'win32' });

test('the installed launcher runs the binary for this platform', { skip: !own }, (t) => {
	const work = mkdtempSync(join(tmpdir(), 'scanopy-npm-'));
	t.after(() => rmSync(work, { recursive: true, force: true }));
	const assets = join(work, 'assets');
	mkdirSync(assets);
	// Node stands in for this platform's binary, since it runs here and can check its arguments.
	const sums = platforms.map(({ asset }) => {
		const file = join(assets, asset);
		if (asset === own.asset) copyFileSync(process.execPath, file);
		else writeFileSync(file, asset);
		return `${createHash('sha256').update(readFileSync(file)).digest('hex')}  ${asset}`;
	});
	writeFileSync(join(assets, 'SHA256SUMS'), sums.join('\n') + '\n');
	writeFileSync(join(assets, 'THIRD-PARTY-NOTICES.txt'), 'notices');

	const packages = join(work, 'packages');
	execFileSync(process.execPath, [join(here, 'pack.mjs'), assets, '1.2.3', packages]);

	// Unpacked from the tarballs, so a file the manifest leaves out is missing here too.
	const modules = join(work, 'node_modules');
	for (const name of ['scanopy', own.package]) {
		const folder = name === 'scanopy' ? name : basename(name);
		const [{ filename }] = JSON.parse(npm(['pack', '--json', join(packages, folder)], work));
		const target = join(modules, name);
		mkdirSync(target, { recursive: true });
		execFileSync('tar', ['-xzf', filename, '-C', target, '--strip-components=1'], { cwd: work });
	}

	const launcher = JSON.parse(readFileSync(join(modules, 'scanopy', 'package.json'), 'utf8'));
	assert.deepEqual(
		Object.keys(launcher.optionalDependencies).sort(),
		platforms.map((platform) => platform.package).sort()
	);
	const start = join(modules, 'scanopy', launcher.bin.scanopy);
	const run = (args) => spawnSync(process.execPath, [start, ...args], { encoding: 'utf8' });

	const ran = run(['-e', 'console.log(process.argv[1]); process.exit(7)', 'an argument']);
	assert.equal(ran.stdout.trim(), 'an argument', ran.stderr);
	assert.equal(ran.status, 7);

	rmSync(join(modules, own.package), { recursive: true });
	const missing = run([]);
	assert.equal(missing.status, 1);
	assert.match(missing.stderr, /--include=optional/);
});

// Packs the npm packages, installs them as npm would, and runs the launcher on this platform and
// as other platforms.
//
//   node --test npm/cli/pack.test.mjs

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
	copyFileSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	realpathSync,
	renameSync,
	rmSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const platforms = JSON.parse(readFileSync(join(here, 'platforms.json'), 'utf8'));
const find = (os, arch) => platforms.find((p) => p.os === os && p.cpu.includes(arch));
const own = find(process.platform, process.arch);
const windows = find('win32', 'x64');

// npm is a script on Windows, which only a shell starts.
const npm = (args, cwd) =>
	execFileSync('npm', args, { cwd, encoding: 'utf8', shell: process.platform === 'win32' });

let work;
let modules;
let launcher;
const manifest = (name) => JSON.parse(readFileSync(join(modules, name, 'package.json'), 'utf8'));

before(() => {
	work = realpathSync(mkdtempSync(join(tmpdir(), 'scanopy-npm-')));
	const assets = join(work, 'assets');
	mkdirSync(assets);
	// Node stands in for the binaries the tests run, since it runs here and can check its arguments.
	const runnable = [own?.asset, windows.asset];
	const sums = platforms.map(({ asset }) => {
		const file = join(assets, asset);
		if (runnable.includes(asset)) copyFileSync(process.execPath, file);
		else writeFileSync(file, asset);
		return `${createHash('sha256').update(readFileSync(file)).digest('hex')}  ${asset}`;
	});
	writeFileSync(join(assets, 'SHA256SUMS'), sums.join('\n') + '\n');
	writeFileSync(join(assets, 'THIRD-PARTY-NOTICES.txt'), 'notices');

	const packages = join(work, 'packages');
	execFileSync(process.execPath, [join(here, 'pack.mjs'), assets, '1.2.3', packages]);

	// Unpacked from the tarballs, so a file the manifest leaves out is missing here too.
	modules = join(work, 'node_modules');
	for (const name of ['scanopy', ...platforms.map((platform) => platform.package)]) {
		const folder = name === 'scanopy' ? name : basename(name);
		const [{ filename }] = JSON.parse(npm(['pack', '--json', join(packages, folder)], work));
		const target = join(modules, name);
		mkdirSync(target, { recursive: true });
		execFileSync('tar', ['-xzf', filename, '-C', target, '--strip-components=1'], { cwd: work });
	}
	launcher = join(modules, 'scanopy', manifest('scanopy').bin.scanopy);
});
after(() => rmSync(work, { recursive: true, force: true }));

const run = (args, nodeArgs = []) =>
	spawnSync(process.execPath, [...nodeArgs, launcher, ...args], { encoding: 'utf8' });

/** Runs the launcher as Node.js would on another platform. */
function runAs(platform, arch, args) {
	const preload = join(work, `${platform}-${arch}.cjs`);
	writeFileSync(
		preload,
		`Object.defineProperties(process, { platform: { value: '${platform}' }, arch: { value: '${arch}' } });`
	);
	return run(args, ['--require', preload]);
}

test('npm installs one package per platform', () => {
	assert.deepEqual(
		Object.keys(manifest('scanopy').optionalDependencies).sort(),
		platforms.map((platform) => platform.package).sort()
	);
	for (const { package: name, os, cpu } of platforms) {
		// The launcher searches the list. In a plain string it would match parts of a name.
		assert.ok(Array.isArray(cpu), name);
		assert.deepEqual(manifest(name).os, [os], name);
		assert.deepEqual(manifest(name).cpu, cpu, name);
	}
});

test('Windows on ARM runs the x64 binary', () => {
	const ran = runAs('win32', 'arm64', ['-p', 'process.execPath']);
	assert.equal(ran.stdout.trim(), join(modules, windows.package, windows.binary), ran.stderr);
});

test('an unsupported platform is told which ones have a release', () => {
	const ran = runAs('win32', 'ia32', []);
	assert.equal(ran.status, 1);
	assert.match(ran.stderr, /has no release for win32 ia32/);
	for (const { label } of platforms) assert.ok(ran.stderr.includes(label), ran.stderr);
});

test('the installed launcher runs the binary for this platform', { skip: !own }, (t) => {
	const ran = run(['-e', 'console.log(process.argv[1]); process.exit(7)', 'an argument']);
	assert.equal(ran.stdout.trim(), 'an argument', ran.stderr);
	assert.equal(ran.status, 7);

	const installed = join(modules, own.package);
	renameSync(installed, `${installed}-away`);
	t.after(() => renameSync(`${installed}-away`, installed));
	const missing = run([]);
	assert.equal(missing.status, 1);
	assert.match(missing.stderr, /--include=optional/);
});

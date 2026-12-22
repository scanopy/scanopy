// Lays out the scanopy npm packages from a release's CLI binaries: one package per platform, and
// the launcher that depends on them. publish.sh runs it.
//
//   node pack.mjs <folder with the binaries, SHA256SUMS and THIRD-PARTY-NOTICES.txt> <version> <output folder>

import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [assets, version, out] = process.argv.slice(2);
if (!out) {
	console.error('Usage: node pack.mjs <assets folder> <version> <output folder>');
	process.exit(1);
}

const here = dirname(fileURLToPath(import.meta.url));
const license = join(here, '..', '..', 'LICENSE.md');
const launcher = JSON.parse(readFileSync(join(here, 'package.json'), 'utf8'));
const platforms = JSON.parse(readFileSync(join(here, 'platforms.json'), 'utf8'));

const checksums = new Map(
	readFileSync(join(assets, 'SHA256SUMS'), 'utf8')
		.trim()
		.split('\n')
		.map((line) => line.split(/\s+\*?/))
		.map(([digest, name]) => [name, digest])
);

// The licenses of the code compiled into the binaries.
const NOTICES = 'THIRD-PARTY-NOTICES.txt';

function writePackage(folder, manifest) {
	writeFileSync(join(folder, 'package.json'), JSON.stringify(manifest, null, '\t') + '\n');
	copyFileSync(license, join(folder, 'LICENSE.md'));
}

const optionalDependencies = {};
for (const { os, cpu, label, asset } of platforms) {
	const binary = readFileSync(join(assets, asset));
	const digest = createHash('sha256').update(binary).digest('hex');
	if (digest !== checksums.get(asset)) {
		throw new Error(`${asset} doesn't match the release's SHA256SUMS`);
	}

	const name = `@scanopy/cli-${os}-${cpu}`;
	const folder = join(out, `cli-${os}-${cpu}`);
	const file = join(folder, 'bin', os === 'win32' ? 'scanopy.exe' : 'scanopy');
	mkdirSync(dirname(file), { recursive: true });
	writeFileSync(file, binary);
	chmodSync(file, 0o755);
	copyFileSync(join(assets, NOTICES), join(folder, NOTICES));

	const { homepage, bugs, license: spdx, repository } = launcher;
	writePackage(folder, {
		name,
		version,
		description: `The scanopy CLI for ${label}. Install the scanopy package, which picks the right one.`,
		homepage,
		bugs,
		license: spdx,
		repository,
		os: [os],
		cpu: [cpu],
		files: ['bin', NOTICES],
		preferUnplugged: true
	});
	optionalDependencies[name] = version;
}

const folder = join(out, 'scanopy');
mkdirSync(folder, { recursive: true });
for (const file of [...launcher.files, 'README.md']) {
	cpSync(join(here, file), join(folder, file));
}
writePackage(folder, { ...launcher, version, optionalDependencies });

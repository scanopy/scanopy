#!/usr/bin/env node
// Runs the scanopy binary that npm installed for this platform, as if it had been called directly.

const { spawn } = require('node:child_process');
const platforms = require('../platforms.json');

function fail(message) {
	console.error(message);
	process.exit(1);
}

function binaryPath() {
	const { platform, arch } = process;
	if (!platforms.some(({ os, cpu }) => os === platform && cpu === arch)) {
		fail(
			`Scanopy has no release for ${platform} ${arch}. Supported: ${platforms.map((p) => p.label).join(', ')}.`
		);
	}
	const name = `@scanopy/cli-${platform}-${arch}`;
	try {
		return require.resolve(`${name}/bin/scanopy${platform === 'win32' ? '.exe' : ''}`);
	} catch {
		fail(
			`${name} isn't installed. npm skips it when optional dependencies are off. Run: npm install -g scanopy --include=optional`
		);
	}
}

const child = spawn(binaryPath(), process.argv.slice(2), { stdio: 'inherit' });

// The terminal sends Ctrl-C to the binary too, so the launcher only has to outlive it.
process.on('SIGINT', () => {});
for (const signal of ['SIGTERM', 'SIGHUP']) {
	process.on(signal, () => child.kill(signal));
}

child.on('error', (error) => fail(`Couldn't run scanopy: ${error.message}`));
child.on('exit', (code, signal) => {
	if (signal) {
		process.removeAllListeners(signal);
		process.kill(process.pid, signal);
	} else {
		process.exit(code);
	}
});

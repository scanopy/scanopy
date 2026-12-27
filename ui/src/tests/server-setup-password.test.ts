import { describe, expect, it } from 'vitest';
import {
	fitsPowerShell,
	singleQuoted
} from '#lib/features/settings/ServerSetupModal/server-setup-form.ts';

/**
 * The arguments a program gets from Windows PowerShell 5.1 for single-quoted `values`. PowerShell
 * puts double quotes around a value with a space and escapes nothing, then the program splits the
 * line as Windows' C runtime does. Matches what npx and a direct call printed on Windows 11.
 */
function received(values: string[]): string[] {
	const line = values
		.map((v) => singleQuoted(v, true).replaceAll("''", "'"))
		.map((v) => (/\s/.test(v) ? `"${v}"` : v))
		.join(' ');
	const args: string[] = [];
	let arg = '';
	let quoted = false;
	for (let i = 0; i < line.length; i++) {
		const slashes = /^\\*/.exec(line.slice(i))![0].length;
		if (slashes && line[i + slashes] === '"') {
			arg += '\\'.repeat(Math.floor(slashes / 2));
			i += slashes - 1;
			if (slashes % 2) {
				arg += '"';
				i++;
			}
		} else if (line[i] === '"') quoted = !quoted;
		else if (line[i] === ' ' && !quoted) {
			args.push(arg);
			arg = '';
		} else arg += line[i];
	}
	return [...args, arg];
}

describe('a database password in a PowerShell command', () => {
	it.each(["Pg 1'3$x%PATH%&^!;|<>(y)", 'end\\', 'a\\b c', 'a"b', 'a "b" c', 'x y\\', 'x y\\\\'])(
		'%s is refused exactly when PowerShell changes it',
		(password) => {
			const args = [password, '--license-server-url', 'http://cloud'];
			expect(fitsPowerShell(password)).toBe(
				JSON.stringify(received(args)) === JSON.stringify(args)
			);
		}
	);
});

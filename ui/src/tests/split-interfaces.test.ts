import { describe, expect, it } from 'vitest';
import { splitInterfaces } from '#lib/features/daemons/utils.ts';

/** The daemon splits the same text itself. `interfaces_split_on_unescaped_commas` in the daemon's
 *  config runs these cases against it. */
describe('splitInterfaces', () => {
	it.each([
		['eth1,wifi', ['eth1', 'wifi']],
		['eth0, Ethernet 4 ,', ['eth0', 'Ethernet 4']],
		['Office, Floor 2', ['Office', 'Floor 2']],
		['Office\\, Floor 2,Wi-Fi', ['Office, Floor 2', 'Wi-Fi']],
		['\\Device\\NPF_{A77E386F},Wi-Fi', ['\\Device\\NPF_{A77E386F}', 'Wi-Fi']],
		['', []]
	])('%s', (value, names) => {
		expect(splitInterfaces(value)).toEqual(names);
	});
});

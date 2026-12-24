import { describe, expect, it } from 'vitest';
import { splitInterfaces } from '#lib/features/daemons/utils.ts';
import cases from '../../../backend/src/tests/interface-list-cases.json';

/** The daemon splits the same text itself, and its `interfaces_split_on_unescaped_commas` test
 *  reads the same cases. */
describe('splitInterfaces', () => {
	it.each(cases)('$value', ({ value, names }) => {
		expect(splitInterfaces(value)).toEqual(names);
	});
});

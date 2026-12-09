import { describe, it, expect } from 'vitest';
import { entityFields } from '#lib/shared/entity-fields/index.ts';
import {
	ALL_FIELDS_TYPES,
	isDetailRowField
} from '#lib/features/topology/components/panel/inspectors/shared/selection-layout.ts';

describe('inspector detail rows', () => {
	// A device fact the registry gains (a new SNMP column) is a host row with no inspector edit.
	it('a host lists every single-valued inspector field from the registry', () => {
		const allFields = ALL_FIELDS_TYPES.has('Host');
		const fields = entityFields('Host');
		expect(fields.length).toBeGreaterThan(0);
		for (const field of fields.filter((f) => !f.many)) {
			expect(isDetailRowField(field, allFields), field.id).toBe(true);
		}
		// The addresses stay rows: a summary list is shown whatever the type.
		for (const field of fields.filter((f) => f.many && f.summary)) {
			expect(isDetailRowField(field, allFields), field.id).toBe(true);
		}
	});

	it('leaves out a long list of plain values unless the registry marks it summary or detail', () => {
		const plainList = { many: true, format: { type: 'Identifier' }, summary: false, detail: false };
		expect(isDetailRowField(plainList as never, true)).toBe(false);
		expect(isDetailRowField({ ...plainList, detail: true } as never, true)).toBe(true);
	});
});

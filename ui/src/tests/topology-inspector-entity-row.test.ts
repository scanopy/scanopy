import { describe, it, expect } from 'vitest';
import {
	entityEditor,
	entityRowContext
} from '#lib/features/topology/components/panel/inspectors/shared/entity-row.ts';
import { getTopologyEditState } from '#lib/features/topology/state.ts';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';

const topology = {
	entity_tags: [{ id: 'tag-1', name: 'Prod' }]
} as unknown as RenderableTopology;

const confirmedHost = { id: 'host-1', source: { type: 'Manual' } };
const unconfirmedHost = { id: 'host-2', source: { type: 'Inferred', via: 'ForwardingTable' } };

describe('inspector entity row', () => {
	it('an editable view offers the editor and the tag picker', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			entityEditor('Host', confirmedHost)
		);
		expect(context.onEntityEdit).toBeTypeOf('function');
		expect(context.entityEditDisabledReason).toBeNull();
		expect(context.tagPickerDisabled).toBe(false);
	});

	// A shared link or embed shows the entity and its tags, with nothing that edits it.
	it('a read-only view offers no editor and shows tags from the topology', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, true),
			topology,
			entityEditor('Host', confirmedHost)
		);
		expect(context.onEntityEdit).toBeUndefined();
		expect(context.tagPickerDisabled).toBe(true);
		expect(context.entityTags).toEqual(topology.entity_tags);
	});

	it('an unconfirmed host is resolved before it can be edited', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			entityEditor('Host', unconfirmedHost)
		);
		expect(context.onEntityEdit).toBeTypeOf('function');
		expect(context.entityEditDisabledReason).toBeTruthy();
	});
});

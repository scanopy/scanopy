import { describe, it, expect } from 'vitest';
import {
	entityEditor,
	entityRowContext
} from '#lib/features/topology/components/panel/inspectors/shared/entity-row.ts';
import { getTopologyEditState } from '#lib/features/topology/state.ts';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';

const confirmedHost = {
	id: 'host-1',
	source: { type: 'Manual' },
	description: 'Stores media and nightly backups'
};

const topology = {
	entity_tags: [{ id: 'tag-1', name: 'Prod' }],
	hosts: [confirmedHost]
} as unknown as RenderableTopology;

const unconfirmedHost = { id: 'host-2', source: { type: 'Inferred', via: 'ForwardingTable' } };

describe('inspector entity row', () => {
	it('an editable view offers the editor and the tag picker', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			entityEditor('Host', confirmedHost, topology)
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
			entityEditor('Host', confirmedHost, topology)
		);
		expect(context.onEntityEdit).toBeUndefined();
		expect(context.tagPickerDisabled).toBe(true);
		expect(context.entityTags).toEqual(topology.entity_tags);
	});

	it('an unconfirmed host is resolved before it can be edited', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			entityEditor('Host', unconfirmedHost, topology)
		);
		expect(context.onEntityEdit).toBeTypeOf('function');
		expect(context.entityEditDisabledReason).toBeTruthy();
	});

	// The description is read on the row and written in the editor, so a read-only view shows it too.
	it('shows the description on the row in every view', () => {
		for (const readonly of [false, true]) {
			const context = entityRowContext(
				getTopologyEditState(topology, false, readonly),
				topology,
				entityEditor('Host', confirmedHost, topology)
			);
			expect(context.entityDescription).toBe(confirmedHost.description);
		}
	});

	// The section heading carries the glyph of the one entity it is about.
	it('hides the icon only on the row a section is about', () => {
		const editState = getTopologyEditState(topology, false, false);
		const editor = entityEditor('Host', confirmedHost, topology);
		expect(entityRowContext(editState, topology, editor, { subject: true }).hideIcon).toBe(true);
		expect(entityRowContext(editState, topology, editor).hideIcon).toBe(false);
	});

	// An address is edited in its host's editor, from the host's own row.
	it('offers no editor on an IP address', () => {
		const address = { id: 'ip-1', host_id: confirmedHost.id };
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			entityEditor('IPAddress', address, topology)
		);
		expect(context.onEntityEdit).toBeUndefined();
	});
});

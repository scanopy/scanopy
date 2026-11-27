import { describe, it, expect } from 'vitest';
import {
	rowEntity,
	entityRowContext
} from '#lib/features/topology/components/panel/inspectors/shared/entity-row.ts';
import { getTopologyEditState } from '#lib/features/topology/state.ts';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';

const confirmedHost = {
	id: 'host-1',
	source: { type: 'Manual' },
	description: 'Stores media and nightly backups',
	tags: ['tag-1']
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
			rowEntity('Host', confirmedHost, topology)
		);
		expect(context.onEntityEdit).toBeTypeOf('function');
		expect(context.entityEditDisabledReason).toBeNull();
		expect(context.tagTarget).toMatchObject({ entityId: 'host-1', disabled: false });
	});

	// A shared link or embed shows the entity and its tags, with nothing that edits it.
	it('a read-only view offers no editor and shows tags from the topology', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, true),
			topology,
			rowEntity('Host', confirmedHost, topology)
		);
		expect(context.onEntityEdit).toBeUndefined();
		expect(context.tagTarget).toMatchObject({
			disabled: true,
			availableTags: topology.entity_tags
		});
	});

	it('an unconfirmed host is resolved before it can be edited', () => {
		const context = entityRowContext(
			getTopologyEditState(topology, false, false),
			topology,
			rowEntity('Host', unconfirmedHost, topology)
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
				rowEntity('Host', confirmedHost, topology)
			);
			expect(context.entityDescription).toBe(confirmedHost.description);
		}
	});

	// The section heading carries the glyph of the one entity it is about.
	it('hides the icon only on the row a section is about', () => {
		const editState = getTopologyEditState(topology, false, false);
		const editor = rowEntity('Host', confirmedHost, topology);
		expect(entityRowContext(editState, topology, editor, { subject: true }).hideIcon).toBe(true);
		expect(entityRowContext(editState, topology, editor).hideIcon).toBe(false);
	});

	// Which entities carry tags and which are edited through another come from the entity metadata,
	// not from the row: a dependency is taggable, an address is neither tagged nor edited on its own.
	it('reads taggability and editability from the entity metadata', () => {
		const editState = getTopologyEditState(topology, false, false);
		const dependency = { id: 'dep-1', tags: [] };
		const address = { id: 'ip-1', host_id: confirmedHost.id, tags: [] };
		expect(
			entityRowContext(editState, topology, rowEntity('Dependency', dependency, topology)).tagTarget
		).not.toBeNull();
		const addressRow = entityRowContext(
			editState,
			topology,
			rowEntity('IPAddress', address, topology)
		);
		expect(addressRow.tagTarget).toBeNull();
		expect(addressRow.onEntityEdit).toBeUndefined();
	});
});

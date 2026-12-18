import type { EntityDiscriminants } from '#lib/api/entities.ts';
import type { Dependency } from '#lib/features/dependencies/types/base.ts';
import { tagTarget, type TagTarget } from '#lib/features/tags/tag-target.ts';
import type { TopologyEditState } from '#lib/features/topology/state.ts';
import type { Node } from '@xyflow/svelte';
import type { RenderableTopology, TopologyNode } from '#lib/features/topology/types/base.ts';
import { nodeEntity, ownerOf } from '#lib/features/topology/resolvers.ts';
import { editDependencyOnMap } from '#lib/features/topology/dependency-edit.ts';
import { navigateToEntity, openModalOnTab } from '#lib/shared/stores/modal-registry.ts';
import { entities } from '#lib/shared/stores/metadata.ts';
import { isUnconfirmed, type ConfirmationSubject } from '#lib/shared/utils/confirmation.ts';
import {
	hosts_resolveFirst,
	hosts_resolveUnconfirmed,
	subnets_resolveRange,
	topology_focusNode
} from '#lib/paraglide/messages.js';

/**
 * The edit affordances every entity row in the inspector carries, read by `ListSelectItem`: the tag
 * picker for a taggable entity, and a pencil that opens the entity's editor. A read-only view gets
 * the assigned tags as plain chips and no pencil.
 */
export interface EntityRowContext {
	tagTarget: TagTarget | null;
	onEntityEdit?: () => void;
	entityEditDisabledReason?: string | null;
	/** Deletes the entity, for a row that offers it; an icon beside the pencil. */
	onEntityDelete?: () => void;
	/** Opens the resolve modal for an unconfirmed entity; an icon beside the tag picker. */
	onEntityConfirm?: () => void;
	/** The confirm icon's tooltip and accessible name. */
	entityConfirmLabel?: string;
	/** Moves the camera onto the entity; an icon before the others. */
	onEntityFocus?: () => void;
	/** The focus icon's tooltip and accessible name. */
	entityFocusLabel?: string;
	/** The entity's own description, shown as text. It is edited in the entity's editor. */
	entityDescription: string | null;
	/** The section's heading already shows the entity's glyph. */
	hideIcon: boolean;
	/** The entity's fields are rows below it, so the row shows its name alone. */
	hideSubtitle: boolean;
	/** `selection`: the entity the inspector is about, its name in the primary text color. */
	rowRole?: 'selection';
	compact: true;
}

/** The entity a row stands for: its type and record, and how its pencil opens its editor. */
export interface RowEntity {
	entityType: EntityDiscriminants;
	entity: { id: string } & Record<string, unknown>;
	/** Absent for an entity edited only through another, per the entity metadata. */
	open?: () => void;
	/** Deletes the entity, where the inspector offers that. */
	remove?: () => void;
	/** Resolves an unconfirmed entity: confirm, merge or dismiss a host; settle a subnet's range. */
	confirm?: { label: string; run: () => void };
	disabledReason: string | null;
}

/**
 * The row's entity, its pencil opening the editor `navigateToEntity` opens from anywhere else: its
 * own modal, or its host's for an interface. An entity the metadata says is edited through another
 * (`edited_through`, as an IP address is through its host) gets no pencil: its owner's row has one.
 * An unconfirmed host is resolved before it is edited, through its confirm action.
 */
export function rowEntity(
	entityType: EntityDiscriminants,
	entity: { id: string } & Record<string, unknown>,
	topology: RenderableTopology | null | undefined
): RowEntity {
	const editedThrough = entities.getMetadata(entityType)?.edited_through;
	// A sub-entity opens in its owner's editor, which needs the owner itself when that tab's current
	// page doesn't hold it.
	const parentData = topology
		? (ownerOf(entityType, entity, topology)?.entity as Record<string, unknown> | undefined)
		: undefined;
	return {
		entityType,
		entity,
		open: editedThrough
			? undefined
			: () => navigateToEntity(entityType, entity.id, entity, { parentData }),
		confirm: confirmAction(entityType, entity),
		disabledReason:
			entityType === 'Host' && isUnconfirmed(entity as unknown as ConfirmationSubject)
				? hosts_resolveFirst()
				: null
	};
}

/**
 * The resolve action for an unconfirmed host or subnet. Its modal lives on the entity's list tab,
 * so it opens there, with a way back to the map.
 */
function confirmAction(
	entityType: EntityDiscriminants,
	entity: { id: string } & Record<string, unknown>
): RowEntity['confirm'] {
	if (!isUnconfirmed(entity as unknown as ConfirmationSubject)) return undefined;
	const open = (tab: string, modal: string) => () =>
		openModalOnTab(tab, modal, { id: entity.id, returnUrl: window.location.href });
	if (entityType === 'Host') {
		return { label: hosts_resolveUnconfirmed(), run: open('hosts', 'unconfirmed-host') };
	}
	if (entityType === 'Subnet') {
		return { label: subnets_resolveRange(), run: open('subnets', 'provisional-range') };
	}
	return undefined;
}

/** A dependency has no editor modal: it is edited on the map, with its members selected. */
export function dependencyRowEntity(
	dependency: Dependency,
	topology: RenderableTopology | null | undefined,
	remove?: () => void
): RowEntity {
	return {
		entityType: 'Dependency',
		entity: dependency as unknown as RowEntity['entity'],
		open: () => {
			if (topology) editDependencyOnMap(dependency, topology);
		},
		remove,
		disabledReason: null
	};
}

/** Whether `row` is the inspector's selection (`TopologyEditState.selection`). */
export function isSelection(editState: TopologyEditState, row: RowEntity): boolean {
	const selection = editState.selection;
	return !!selection && selection.entityType === row.entityType && selection.id === row.entity.id;
}

/** The entity a selected node stands for, as the inspector's selection. */
export function selectionOf(
	node: Node | null | undefined,
	topology: RenderableTopology | null | undefined
): TopologyEditState['selection'] {
	if (!node || !topology) return null;
	const subject = nodeEntity(node.data as TopologyNode, topology);
	return subject ? { entityType: subject.entityType, id: subject.entity.id } : null;
}

export function entityRowContext(
	editState: TopologyEditState,
	topology: RenderableTopology | null | undefined,
	row?: RowEntity,
	opts: {
		/** The row is the one entity its section is about, so the heading carries its glyph. */
		subject?: boolean;
		/** Field rows follow the row, and carry what its subtitle would. */
		nameOnly?: boolean;
		/** The inspector's selection, its name in the primary text color. */
		role?: 'selection';
		/** Draws a Focus icon with the row's other controls. */
		onFocus?: () => void;
	} = {}
): EntityRowContext {
	// Only the entity the inspector is about is edited here; every other row is shown read-only.
	const editable =
		editState.isEditable && !editState.isReadonly && !!row && isSelection(editState, row);
	return {
		tagTarget: row
			? tagTarget(row.entityType, row.entity, {
					disabled: !editable,
					// A read-only view has no tag cache to resolve ids from, so it reads the topology's own.
					availableTags: editState.isReadonly ? (topology?.entity_tags ?? []) : undefined
				})
			: null,
		onEntityEdit: editable ? row?.open : undefined,
		entityEditDisabledReason: editable && row?.open ? row.disabledReason : null,
		onEntityDelete: editable ? row?.remove : undefined,
		onEntityConfirm: editable ? row?.confirm?.run : undefined,
		entityConfirmLabel: editable ? row?.confirm?.label : undefined,
		onEntityFocus: opts.onFocus,
		entityFocusLabel: opts.onFocus ? topology_focusNode() : undefined,
		entityDescription: (row?.entity.description as string | null | undefined) ?? null,
		hideIcon: !!opts.subject,
		hideSubtitle: !!opts.nameOnly,
		rowRole: opts.role,
		compact: true
	};
}

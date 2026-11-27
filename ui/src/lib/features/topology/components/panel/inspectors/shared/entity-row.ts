import type { EntityDiscriminants } from '#lib/api/entities.ts';
import type { Dependency } from '#lib/features/dependencies/types/base.ts';
import type { Tag } from '#lib/features/tags/types/base.ts';
import type { TopologyEditState } from '#lib/features/topology/state.ts';
import type { RenderableTopology } from '#lib/features/topology/types/base.ts';
import { editDependencyOnMap } from '#lib/features/topology/dependency-edit.ts';
import { navigateToEntity } from '#lib/shared/stores/modal-registry.ts';
import { isUnconfirmed, type ConfirmationSubject } from '#lib/shared/utils/confirmation.ts';
import { hosts_resolveFirst } from '#lib/paraglide/messages.js';

/**
 * The edit affordances every entity row in the inspector carries, read by `ListSelectItem`: the tag
 * picker for a taggable entity, and a pencil that opens the entity's editor. A read-only view gets
 * the assigned tags as plain chips and no pencil.
 */
export interface EntityRowContext {
	showEntityTagPicker: boolean;
	tagPickerDisabled: boolean;
	entityTags?: Tag[];
	onEntityEdit?: () => void;
	entityEditDisabledReason?: string | null;
	/** The entity's own description, shown as text. It is edited in the entity's editor. */
	entityDescription: string | null;
	/** The section's heading already shows the entity's glyph. */
	hideIcon: boolean;
	/** The entity's fields are rows below it, so the row shows its name alone. */
	hideSubtitle: boolean;
	compact: true;
}

/** How a row's pencil opens its entity's editor, and the description that editor holds. */
export interface EntityEditor {
	open: () => void;
	disabledReason: string | null;
	description: string | null;
}

/** Types with nothing to edit on their own: an IP address is edited through its host, whose row
 *  carries the pencil. */
const EDITED_THROUGH_HOST: ReadonlySet<EntityDiscriminants> = new Set(['IPAddress']);

/**
 * The entity's editor, as `navigateToEntity` opens it from anywhere else: its own modal, or its
 * host's for an interface or binding. An unconfirmed host is resolved before it is edited. None
 * for an entity edited only through its host.
 */
export function entityEditor(
	entityType: EntityDiscriminants,
	entity: { id: string } & Record<string, unknown>,
	topology: RenderableTopology | null | undefined
): EntityEditor | undefined {
	if (EDITED_THROUGH_HOST.has(entityType)) return undefined;
	// A sub-entity opens in its host's editor, which needs the host itself when the Hosts tab's
	// current page doesn't hold it.
	const hostId = entityType !== 'Host' ? (entity.host_id as string | undefined) : undefined;
	const parentData = hostId ? topology?.hosts.find((h) => h.id === hostId) : undefined;
	return {
		open: () => navigateToEntity(entityType, entity.id, entity, { parentData }),
		description: (entity.description as string | null | undefined) ?? null,
		disabledReason:
			entityType === 'Host' && isUnconfirmed(entity as unknown as ConfirmationSubject)
				? hosts_resolveFirst()
				: null
	};
}

/** A dependency has no editor modal: it is edited on the map, with its members selected. */
export function dependencyEditor(
	dependency: Dependency,
	topology: RenderableTopology | null | undefined
): EntityEditor {
	return {
		open: () => {
			if (topology) editDependencyOnMap(dependency, topology);
		},
		description: dependency.description ?? null,
		disabledReason: null
	};
}

export function entityRowContext(
	editState: TopologyEditState,
	topology: RenderableTopology | null | undefined,
	editor?: EntityEditor,
	opts: {
		/** The row is the one entity its section is about, so the heading carries its glyph. */
		subject?: boolean;
		/** Field rows follow the row, and carry what its subtitle would. */
		nameOnly?: boolean;
	} = {}
): EntityRowContext {
	const editable = editState.isEditable && !editState.isReadonly;
	return {
		showEntityTagPicker: true,
		tagPickerDisabled: !editable,
		// A read-only view has no tag cache to resolve ids from, so it reads the topology's own.
		entityTags: editState.isReadonly ? (topology?.entity_tags ?? []) : undefined,
		onEntityEdit: editable && editor ? editor.open : undefined,
		entityEditDisabledReason: editable && editor ? editor.disabledReason : null,
		entityDescription: editor?.description ?? null,
		hideIcon: !!opts.subject,
		hideSubtitle: !!opts.nameOnly,
		compact: true
	};
}

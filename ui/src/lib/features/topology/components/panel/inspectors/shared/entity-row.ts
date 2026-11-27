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
	compact: true;
}

/** How a row's pencil opens its entity's editor. */
export interface EntityEditor {
	open: () => void;
	disabledReason: string | null;
}

/**
 * The entity's editor, as `navigateToEntity` opens it from anywhere else: its own modal, or its
 * host's for an address, interface or binding. An unconfirmed host is resolved before it is edited.
 */
export function entityEditor(
	entityType: EntityDiscriminants,
	entity: { id: string } & Record<string, unknown>
): EntityEditor {
	return {
		open: () => navigateToEntity(entityType, entity.id, entity),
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
		disabledReason: null
	};
}

export function entityRowContext(
	editState: TopologyEditState,
	topology: RenderableTopology | null | undefined,
	editor?: EntityEditor
): EntityRowContext {
	const editable = editState.isEditable && !editState.isReadonly;
	return {
		showEntityTagPicker: true,
		tagPickerDisabled: !editable,
		// A read-only view has no tag cache to resolve ids from, so it reads the topology's own.
		entityTags: editState.isReadonly ? (topology?.entity_tags ?? []) : undefined,
		onEntityEdit: editable && editor ? editor.open : undefined,
		entityEditDisabledReason: editable && editor ? editor.disabledReason : null,
		compact: true
	};
}

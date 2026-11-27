import type { EntityDiscriminants } from '#lib/api/entities.ts';
import type { Tag } from '#lib/features/tags/types/base.ts';
import { entities } from '#lib/shared/stores/metadata.ts';

/** What a row's tag picker edits: one entity's tags, read by `ListSelectItem`. */
export interface TagTarget {
	entityType: EntityDiscriminants;
	entityId: string;
	selectedTagIds: string[];
	/** The tags the picker offers, in place of the tag cache: a topology's own on a share page. */
	availableTags?: Tag[];
	allowCreate?: boolean;
	/** Shows the assigned tags without letting them change. */
	disabled?: boolean;
}

/**
 * The entity's tag target, when the entity metadata says its type is taggable. Which entities carry
 * tags is the backend's call (`is_taggable`); a surface only says whether it shows them.
 */
export function tagTarget(
	entityType: EntityDiscriminants,
	entity: { id: string } & Record<string, unknown>,
	opts: Omit<TagTarget, 'entityType' | 'entityId' | 'selectedTagIds'> = {}
): TagTarget | null {
	if (!entities.getMetadata(entityType)?.is_taggable) return null;
	if (!Array.isArray(entity.tags)) return null;
	return {
		entityType,
		entityId: entity.id,
		selectedTagIds: entity.tags as string[],
		...opts
	};
}

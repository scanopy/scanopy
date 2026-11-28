/** Context key `SelectionBlock` sets: field rows below sit under an entity row's 28px icon slot. */
export const UNDER_ENTITY_ICON = Symbol('under-entity-icon');

/**
 * The host line's first row is 22px tall (its tag and edit buttons), with its 20px glyph centred
 * in it: the glyph ends 21px down. The entity row's glyph is centred in its 28px slot, 14px down.
 */
export const PARENT_GLYPH_BOTTOM = 21;
export const ENTITY_GLYPH_CENTER = 14;

/**
 * The elbow from the host's glyph to the entity's, positioned inside the entity's block: it starts
 * at the glyph's bottom however tall the host line grows (tags wrap under it) and ends at the
 * entity glyph's centre.
 */
export function elbowGeometry(parentHeight: number, gap: number): { top: number; height: number } {
	const above = Math.max(0, parentHeight - PARENT_GLYPH_BOTTOM) + gap;
	return { top: -above, height: above + ENTITY_GLYPH_CENTER };
}

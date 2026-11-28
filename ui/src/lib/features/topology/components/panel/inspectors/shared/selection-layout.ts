/** Context key `SelectionBlock` sets: field rows below sit under an entity row's 28px icon slot. */
export const UNDER_ENTITY_ICON = Symbol('under-entity-icon');

/**
 * Context key `SelectionBlock` sets: the labels its field rows show, which `EntityDetailRows`
 * fills. The selection's row leaves out a tag with one of these labels (an interface's Down
 * status, a subnet's type), so a value shows once, as a field.
 */
export const FIELD_LABELS = Symbol('field-labels');

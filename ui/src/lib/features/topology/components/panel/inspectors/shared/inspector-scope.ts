import { getContext, setContext } from 'svelte';
import type { TopologyEditState } from '#lib/features/topology/state.ts';

const KEY = Symbol('inspector-edit-state');

const NOTHING_EDITABLE: TopologyEditState = {
	isReadonly: true,
	isEditable: false,
	disabledReason: 'readonly',
	selection: null
};

/**
 * Set once per inspector by what was selected (`InspectorElementNode`, `InspectorContainerNode`,
 * `InspectorEdge`): the topology's edit state plus the entity the inspector is about. Every
 * section and edge inspector below reads it, so none decides for itself what may be edited.
 */
export function provideInspectorEditState(get: () => TopologyEditState) {
	setContext(KEY, get);
}

/** The inspector's edit state, as a getter to read inside `$derived`. */
export function inspectorEditState(): () => TopologyEditState {
	return getContext<(() => TopologyEditState) | undefined>(KEY) ?? (() => NOTHING_EDITABLE);
}

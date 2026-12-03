import { setupItems } from '#lib/shared/stores/metadata.ts';
import type { SetupItem } from './setup-list';

/**
 * What a Setup list row says. Its button follows the row's `fix_path`, which the server builds.
 */
export interface SetupRowView {
	title: string;
	sentence: string;
	/** The button's label. */
	action: string;
}

/** What the row for `item` says. The server's metadata carries every line, so the Setup digest
 *  reads the same. */
export function setupRowView(item: SetupItem): SetupRowView {
	return {
		title: setupItems.getName(item.type),
		sentence: setupItems.getDescription(item.type),
		action: setupItems.getMetadata(item.type).action_label
	};
}

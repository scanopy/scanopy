import type { components } from '#lib/api/schema';
import {
	daemonHealths,
	issueActions,
	metadataTag,
	serverHealths,
	setupItems
} from '#lib/shared/stores/metadata.ts';
import {
	home_setup_confirmServerTitle,
	home_setup_connectDaemonTitle,
	home_setup_finishInstallTitle,
	home_setup_finishSetup,
	home_setup_fixInstall,
	home_setup_fixInstallTitle
} from '#lib/paraglide/messages.js';
import type { ServerOs } from '#lib/features/billing/queries.ts';
import type { DaemonOS } from '#lib/features/daemons/utils.ts';
import type { SetupItem } from './setup-list';

type DaemonHealth = components['schemas']['DaemonHealth'];
type ServerHealth = components['schemas']['ServerHealth'];
type InstallReport = components['schemas']['InstallReport'];
type InstallTarget = components['schemas']['InstallTarget'];

/** The org's first daemon or server, before it connects or runs, that a first step names. */
export type PendingInstall =
	| {
			target: Extract<InstallTarget, 'daemon'>;
			name: string;
			os: DaemonOS | null;
			health: DaemonHealth;
			report: InstallReport | null;
	  }
	| {
			target: Extract<InstallTarget, 'server'>;
			name: string;
			os: ServerOs | null;
			health: ServerHealth;
			report: InstallReport | null;
	  };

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
 *  reads the same. A first step that names its daemon or server (`pending`) reads that one's
 *  status instead, and its button opens the fix that status's Issue would. */
export function setupRowView(item: SetupItem, pending: PendingInstall | null = null): SetupRowView {
	if (pending) return pendingRowView(pending);
	return {
		title: setupItems.getName(item.type),
		sentence: setupItems.getDescription(item.type),
		action: setupItems.getMetadata(item.type).action_label
	};
}

function pendingRowView(pending: PendingInstall): SetupRowView {
	const name = pending.name;
	if (pending.target === 'daemon') {
		const sentence = daemonHealths.getDescription(pending.health) ?? '';
		const action = issueActions.getName('TroubleshootConnection');
		switch (pending.health) {
			case 'install_failed':
				return { title: home_setup_fixInstallTitle({ name }), sentence, action };
			case 'installing':
				return { title: home_setup_finishInstallTitle({ name }), sentence, action };
			default:
				return { title: home_setup_connectDaemonTitle({ name }), sentence, action };
		}
	}
	const sentence = serverHealths.getDescription(pending.health) ?? '';
	switch (pending.health) {
		case 'install_failed':
			return {
				title: home_setup_fixInstallTitle({ name }),
				sentence,
				action: home_setup_fixInstall()
			};
		case 'unconfirmed':
			return {
				title: home_setup_confirmServerTitle({ name }),
				sentence,
				action: home_setup_finishSetup()
			};
		default:
			return {
				title: home_setup_finishInstallTitle({ name }),
				sentence,
				action: home_setup_finishSetup()
			};
	}
}

/** The status tag a pending daemon or server shows on its row, as its list draws it. */
export function pendingTag(pending: PendingInstall) {
	return metadataTag(
		pending.target === 'daemon' ? 'daemon_healths' : 'server_healths',
		pending.health
	);
}

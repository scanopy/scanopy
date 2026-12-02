import {
	activeView,
	showDependencyTutorial,
	showViewSwitcherHint
} from '#lib/features/topology/queries.ts';
import { openModal } from '#lib/shared/stores/modal-registry.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import { setupItems } from '#lib/shared/stores/metadata.ts';
import { docsUrl } from '#lib/shared/utils/docs.ts';
import {
	common_answer,
	common_getStarted,
	common_viewTopology,
	dependencies_createDependency,
	gettingStarted_stepDaemonLabel,
	gettingStarted_stepDiscoveryLabel,
	home_setup_installServerAction,
	home_nudges_apiKeysAction,
	home_nudges_dependenciesAction,
	home_nudges_exploreViewsAction,
	home_nudges_inviteTeamAction,
	home_nudges_multiSiteAction,
	home_nudges_shareAction,
	home_nudges_tagHostsAction
} from '#lib/paraglide/messages.js';
import type { SetupItem, SetupItemType } from './setup-list';

/** A step's button: what it does, and its label. */
export interface SetupFix {
	label: string;
	run: () => void;
}

/** What a Setup list row says and does. */
export interface SetupRowView {
	title: string;
	sentence: string;
	fix: SetupFix;
}

/** What a row reads and calls besides its step. */
export interface SetupRowContext {
	/** The org's done Setup step types. */
	setup: SetupItemType[];
	/** Opens the question a question step asks. */
	onAnswer: (itemType: 'AnswerReferralSource' | 'AnswerProfile') => void;
}

function go(tab: string, modal?: string) {
	window.location.hash = tab;
	if (modal) openModal(modal);
}

/** What the row for `item` says and does, by step type. */
export function setupRowView(item: SetupItem, ctx: SetupRowContext): SetupRowView {
	const { setup, onAnswer } = ctx;
	const title = setupItems.getName(item.type);
	const sentence = setupItems.getDescription(item.type);
	const plain = (fix: SetupFix) => ({ title, sentence, fix });
	switch (item.type) {
		// The server runs on the org's own machine; the guide walks through installing it.
		case 'InstallServer':
			return plain({
				label: home_setup_installServerAction(),
				run: () =>
					window.open(
						docsUrl('/docs/self-hosted-server/installation/?edition=commercial'),
						'_blank',
						'noopener,noreferrer'
					)
			});
		case 'InstallDaemon':
			return plain({
				label: gettingStarted_stepDaemonLabel(),
				run: () => go('daemons', 'create-daemon')
			});
		// Registration creates and starts the first daemon's scans, so its list shows the scan
		// running, or Run if it stopped.
		case 'RunFirstScan': {
			const daemonId = item.daemon_id;
			return plain({
				label: gettingStarted_stepDiscoveryLabel(),
				run: daemonId
					? () => openTab('discovery-scans', new URLSearchParams({ daemon_ids: daemonId }))
					: () => go('discovery-scans')
			});
		}
		case 'OpenTopology':
			return plain({ label: common_viewTopology(), run: () => go('topology') });
		case 'AnswerReferralSource':
		case 'AnswerProfile': {
			const type = item.type;
			return plain({ label: common_answer(), run: () => onAnswer(type) });
		}
		case 'ExploreViews':
			return plain({
				label: home_nudges_exploreViewsAction(),
				run: () => {
					showViewSwitcherHint.set(true);
					go('topology');
				}
			});
		case 'ApplicationTags':
			return plain({
				label: common_getStarted(),
				run: () => {
					activeView.set('Application');
					go('topology');
				}
			});
		// The same step to the user: the first opens the tutorial, the second (once the
		// tutorial is finished) the map where the dependency is made.
		case 'DependencyTutorial':
		case 'Dependencies': {
			const tutorial = item.type === 'DependencyTutorial';
			return plain({
				label: tutorial ? home_nudges_dependenciesAction() : dependencies_createDependency(),
				run: () => {
					activeView.set(setup.includes('ApplicationTags') ? 'Application' : 'Workloads');
					showDependencyTutorial.set(tutorial);
					go('topology');
				}
			});
		}
		case 'Tags':
			// The step needs a tag on an entity. Each host's Tags cell assigns one, and creates it
			// from a typed name when the org has none.
			return plain({ label: home_nudges_tagHostsAction(), run: () => go('hosts') });
		case 'InviteTeam':
			return plain({
				label: home_nudges_inviteTeamAction(),
				run: () => go('users', 'invite-user')
			});
		case 'MultiSite':
			return plain({
				label: home_nudges_multiSiteAction(),
				run: () => go('sites', 'site-editor')
			});
		case 'ApiKeys':
			return plain({
				label: home_nudges_apiKeysAction(),
				run: () => go('api-keys', 'user-api-key')
			});
		case 'Share':
			return plain({
				label: home_nudges_shareAction(),
				run: () => go('topology', 'topology-share')
			});
	}
}

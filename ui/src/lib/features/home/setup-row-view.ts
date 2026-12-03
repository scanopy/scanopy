import { setupItems } from '#lib/shared/stores/metadata.ts';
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

/** The label of the button on `item`'s row, by step type. */
function actionLabel(item: SetupItem): string {
	switch (item.type) {
		case 'InstallServer':
			return home_setup_installServerAction();
		case 'InstallDaemon':
			return gettingStarted_stepDaemonLabel();
		case 'RunFirstScan':
			return gettingStarted_stepDiscoveryLabel();
		case 'OpenTopology':
			return common_viewTopology();
		case 'AnswerReferralSource':
		case 'AnswerProfile':
			return common_answer();
		case 'ExploreViews':
			return home_nudges_exploreViewsAction();
		case 'ApplicationTags':
			return common_getStarted();
		// The same step to the user: the first opens the tutorial, the second (once the tutorial is
		// finished) the map where the dependency is made.
		case 'DependencyTutorial':
			return home_nudges_dependenciesAction();
		case 'Dependencies':
			return dependencies_createDependency();
		case 'Tags':
			return home_nudges_tagHostsAction();
		case 'InviteTeam':
			return home_nudges_inviteTeamAction();
		case 'MultiSite':
			return home_nudges_multiSiteAction();
		case 'ApiKeys':
			return home_nudges_apiKeysAction();
		case 'Share':
			return home_nudges_shareAction();
	}
}

/** What the row for `item` says. */
export function setupRowView(item: SetupItem): SetupRowView {
	return {
		title: setupItems.getName(item.type),
		sentence: setupItems.getDescription(item.type),
		action: actionLabel(item)
	};
}

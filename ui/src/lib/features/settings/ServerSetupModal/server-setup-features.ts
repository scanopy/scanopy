import {
	BellOff,
	Contact,
	Database,
	Download,
	FlaskConical,
	Lock,
	Mail,
	Server,
	UserCheck
} from '@lucide/svelte';
import { entities } from '#lib/shared/stores/metadata.ts';
import { docsUrl } from '#lib/shared/utils/docs.ts';
import type { IconComponent } from '#lib/shared/utils/types.ts';
import {
	settings_serverSetup_featureAdminContactDescription,
	settings_serverSetup_featureAdminContactTitle,
	settings_serverSetup_featureAdminContactWithout,
	settings_serverSetup_featureDaemonPollDescription,
	settings_serverSetup_featureDaemonPollLinkText,
	settings_serverSetup_featureDaemonPollTitle,
	settings_serverSetup_featureDaemonPollWithout,
	settings_serverSetup_featureDownloadGatewayDescription,
	settings_serverSetup_featureDownloadGatewayLinkText,
	settings_serverSetup_featureDownloadGatewayTitle,
	settings_serverSetup_featureDownloadGatewayWithout,
	settings_serverSetup_featureEmailDescription,
	settings_serverSetup_featureEmailLinkText,
	settings_serverSetup_featureEmailTitle,
	settings_serverSetup_featureEmailWithout,
	settings_serverSetup_featureExternalDatabaseDescription,
	settings_serverSetup_featureExternalDatabaseTitle,
	settings_serverSetup_featureExternalDatabaseWithout,
	settings_serverSetup_featureHttpsDescription,
	settings_serverSetup_featureHttpsLinkText,
	settings_serverSetup_featureHttpsTitle,
	settings_serverSetup_featureHttpsWithout,
	settings_serverSetup_featureIntegratedDaemonDescription,
	settings_serverSetup_featureIntegratedDaemonLinkText,
	settings_serverSetup_featureIntegratedDaemonTitle,
	settings_serverSetup_featureIntegratedDaemonWithout,
	settings_serverSetup_featureInviteOnlyDescription,
	settings_serverSetup_featureInviteOnlyTitle,
	settings_serverSetup_featureInviteOnlyWithout,
	settings_serverSetup_featureInvitesDescription,
	settings_serverSetup_featureInvitesLinkText,
	settings_serverSetup_featureInvitesTitle,
	settings_serverSetup_featureInvitesWithout,
	settings_serverSetup_featureNonProductionDescription,
	settings_serverSetup_featureNonProductionTitle,
	settings_serverSetup_featureNonProductionWithout,
	settings_serverSetup_featureRetentionDescription,
	settings_serverSetup_featureRetentionLinkText,
	settings_serverSetup_featureRetentionTitle,
	settings_serverSetup_featureRetentionWithout,
	settings_serverSetup_featureUpdateCheckDescription,
	settings_serverSetup_featureUpdateCheckLinkText,
	settings_serverSetup_featureUpdateCheckTitle,
	settings_serverSetup_featureUpdateCheckWithout,
	settings_serverSetup_lockedAirGapped,
	settings_serverSetup_productionTaken
} from '#lib/paraglide/messages.js';

/** The setup form's on/off choices, each named after the form field it toggles. */
export type FeatureField =
	| 'integrated_daemon'
	| 'invites'
	| 'daemon_poll'
	| 'send_email'
	| 'use_secure_session_cookies'
	| 'external_database'
	| 'disable_registration'
	| 'admin_contact'
	| 'retention'
	| 'disable_update_check'
	| 'disable_download_gateway'
	| 'non_production';

export interface Feature {
	field: FeatureField;
	Icon: IconComponent;
	title: () => string;
	description: () => string;
	without: () => string;
	docs?: { path: string; linkText: () => string };
}

// An air-gapped server can't reach GitHub, so the command turns the release check off.
export const ON_FOR_AIR_GAPPED = new Set<FeatureField>(['disable_update_check']);

export const FEATURES: Feature[] = [
	{
		field: 'non_production',
		Icon: FlaskConical as IconComponent,
		title: () => settings_serverSetup_featureNonProductionTitle(),
		description: () => settings_serverSetup_featureNonProductionDescription(),
		without: () => settings_serverSetup_featureNonProductionWithout()
	},
	{
		field: 'invites',
		Icon: entities.getIconComponent('Invite'),
		title: () => settings_serverSetup_featureInvitesTitle(),
		description: () => settings_serverSetup_featureInvitesDescription(),
		without: () => settings_serverSetup_featureInvitesWithout(),
		docs: {
			path: '/docs/using-scanopy/organization/',
			linkText: () => settings_serverSetup_featureInvitesLinkText()
		}
	},
	{
		field: 'daemon_poll',
		Icon: entities.getIconComponent('Daemon'),
		title: () => settings_serverSetup_featureDaemonPollTitle(),
		description: () => settings_serverSetup_featureDaemonPollDescription(),
		without: () => settings_serverSetup_featureDaemonPollWithout(),
		docs: {
			path: '/docs/plan-your-deployment/daemons/#choosing-a-polling-mode',
			linkText: () => settings_serverSetup_featureDaemonPollLinkText()
		}
	},
	{
		field: 'send_email',
		Icon: Mail as IconComponent,
		title: () => settings_serverSetup_featureEmailTitle(),
		description: () => settings_serverSetup_featureEmailDescription(),
		without: () => settings_serverSetup_featureEmailWithout(),
		docs: {
			path: '/docs/reference/server-configuration/#smtp-configuration',
			linkText: () => settings_serverSetup_featureEmailLinkText()
		}
	},
	{
		field: 'use_secure_session_cookies',
		Icon: Lock as IconComponent,
		title: () => settings_serverSetup_featureHttpsTitle(),
		description: () => settings_serverSetup_featureHttpsDescription(),
		without: () => settings_serverSetup_featureHttpsWithout(),
		docs: {
			path: '/docs/troubleshooting/self-hosted-server/#reverse-proxy-setup',
			linkText: () => settings_serverSetup_featureHttpsLinkText()
		}
	},
	{
		field: 'external_database',
		Icon: Database as IconComponent,
		title: () => settings_serverSetup_featureExternalDatabaseTitle(),
		description: () => settings_serverSetup_featureExternalDatabaseDescription(),
		without: () => settings_serverSetup_featureExternalDatabaseWithout()
	},
	{
		field: 'integrated_daemon',
		Icon: Server as IconComponent,
		title: () => settings_serverSetup_featureIntegratedDaemonTitle(),
		description: () => settings_serverSetup_featureIntegratedDaemonDescription(),
		without: () => settings_serverSetup_featureIntegratedDaemonWithout(),
		docs: {
			path: '/docs/self-hosted-server/installation/?edition=commercial#integrated-daemon',
			linkText: () => settings_serverSetup_featureIntegratedDaemonLinkText()
		}
	},
	{
		field: 'disable_registration',
		Icon: UserCheck as IconComponent,
		title: () => settings_serverSetup_featureInviteOnlyTitle(),
		description: () => settings_serverSetup_featureInviteOnlyDescription(),
		without: () => settings_serverSetup_featureInviteOnlyWithout()
	},
	{
		field: 'admin_contact',
		Icon: Contact as IconComponent,
		title: () => settings_serverSetup_featureAdminContactTitle(),
		description: () => settings_serverSetup_featureAdminContactDescription(),
		without: () => settings_serverSetup_featureAdminContactWithout()
	},
	{
		field: 'retention',
		Icon: entities.getIconComponent('Snapshot'),
		title: () => settings_serverSetup_featureRetentionTitle(),
		description: () => settings_serverSetup_featureRetentionDescription(),
		without: () => settings_serverSetup_featureRetentionWithout(),
		docs: {
			path: '/docs/using-scanopy/topology/#snapshots',
			linkText: () => settings_serverSetup_featureRetentionLinkText()
		}
	},
	{
		field: 'disable_update_check',
		Icon: BellOff as IconComponent,
		title: () => settings_serverSetup_featureUpdateCheckTitle(),
		description: () => settings_serverSetup_featureUpdateCheckDescription(),
		without: () => settings_serverSetup_featureUpdateCheckWithout(),
		docs: {
			path: '/docs/self-hosted-server/upgrading/',
			linkText: () => settings_serverSetup_featureUpdateCheckLinkText()
		}
	},
	{
		field: 'disable_download_gateway',
		Icon: Download as IconComponent,
		title: () => settings_serverSetup_featureDownloadGatewayTitle(),
		description: () => settings_serverSetup_featureDownloadGatewayDescription(),
		without: () => settings_serverSetup_featureDownloadGatewayWithout(),
		docs: {
			path: '/docs/reference/outbound-connections/',
			linkText: () => settings_serverSetup_featureDownloadGatewayLinkText()
		}
	}
];

// The order features show in, within either section.
const FEATURE_ORDER: FeatureField[] = [
	'non_production',
	'integrated_daemon',
	'invites',
	'daemon_poll',
	'disable_registration',
	'admin_contact',
	'send_email',
	'use_secure_session_cookies',
	'external_database',
	'retention',
	'disable_update_check',
	'disable_download_gateway'
];
// Features that start on show as compact rows, so the choices still to make stand out. A feature
// stays in its section when toggled, so nothing moves under the pointer. On an air-gapped server
// the release check off joins them, locked on.
const DEFAULT_ON = new Set<FeatureField>([
	'integrated_daemon',
	'invites',
	'daemon_poll',
	'disable_registration',
	'admin_contact'
]);
const featureByField = new Map(FEATURES.map((feature) => [feature.field, feature]));

/** The visible features, split into the ones that start on and the choices still to make. */
export function featureSections(
	hidden: Set<FeatureField>,
	airGapped: boolean
): { on: Feature[]; choices: Feature[] } {
	const visible = FEATURE_ORDER.filter((field) => !hidden.has(field));
	const startsOn = (field: FeatureField) =>
		DEFAULT_ON.has(field) || (airGapped && ON_FOR_AIR_GAPPED.has(field));
	const features = (fields: FeatureField[]) =>
		fields.flatMap((field) => featureByField.get(field) ?? []);
	return {
		on: features(visible.filter(startsOn)),
		choices: features(visible.filter((field) => !startsOn(field)))
	};
}

/**
 * What a feature's card or row shows. `productionLocked`: the key's production server is running,
 * so this one can only be non-production.
 */
export function featureProps(feature: Feature, airGapped: boolean, productionLocked: boolean) {
	return {
		id: `server-setup-${feature.field}`,
		Icon: feature.Icon,
		title: feature.title(),
		description: feature.description(),
		without: feature.without(),
		docs: feature.docs
			? { href: docsUrl(feature.docs.path), linkText: feature.docs.linkText() }
			: undefined,
		lockedReason:
			feature.field === 'non_production' && productionLocked
				? settings_serverSetup_productionTaken()
				: airGapped && ON_FOR_AIR_GAPPED.has(feature.field)
					? settings_serverSetup_lockedAirGapped()
					: undefined
	};
}

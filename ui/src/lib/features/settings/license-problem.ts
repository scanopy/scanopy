import type { components } from '#lib/api/schema';
import {
	license_problem_licenseLinkText,
	license_problem_plansLinkText,
	common_troubleshooting
} from '#lib/paraglide/messages.js';
import { metaDescriptionWith } from '#lib/i18n/metadata.ts';
import { slot } from '#lib/shared/components/data/MessageWithSlots.svelte';
import type { MessageLink } from '#lib/shared/components/data/MessageWithLinks.svelte';
import { licenseProblems } from '#lib/shared/stores/metadata.ts';
import { docsUrl } from '#lib/shared/utils/docs.ts';
import { LICENSE_PORTAL_URL, PLAN_PICKER_PORTAL_URL } from '#lib/shared/utils/site-links.ts';

export type LicenseProblem = components['schemas']['LicenseProblem'];

const LINK_SLOTS: Record<components['schemas']['LicenseProblemSlot'], string> = {
	proxy: slot('proxy'),
	ca_bundle: slot('ca_bundle'),
	email: slot('email'),
	license: slot('license'),
	plans: slot('plans')
};

/** The cause and next step, with `slot()` markers for its links. Render it with
 *  `licenseBannerLinks`, or with in-app actions for the `license` and `plans` slots. */
export const licenseProblemMessage = (problem: LicenseProblem): string =>
	metaDescriptionWith(
		'license_problems',
		problem,
		LINK_SLOTS,
		licenseProblems.getItem(problem)?.description ?? ''
	);

/** The cause and next step, ending with a link to the troubleshooting guide. Render it with
 *  `licenseBannerLinks`. */
export const licenseProblemBanner = (problem: LicenseProblem): string =>
	`${licenseProblemMessage(problem)} ${slot('troubleshoot')}`;

/** The problem links that lead out of the app wherever the message shows: the docs for a
 *  setting it names, and the licensing address. Named by the setting or address, which reads
 *  the same in every language. */
export const licenseProblemExternalLinks = (): Record<string, MessageLink> => ({
	proxy: {
		href: docsUrl(
			'/docs/troubleshooting/self-hosted-server/?edition=commercial#license-key-set-server-stays-read-only-or-community'
		),
		label: 'HTTPS_PROXY'
	},
	ca_bundle: {
		href: docsUrl('/docs/reference/server-configuration/#trusted-ca-certificates'),
		label: 'SCANOPY_TRUSTED_CA_BUNDLE'
	},
	email: { href: 'mailto:licensing@scanopy.net', label: 'licensing@scanopy.net' }
});

/** The links the license banners place on a self-hosted server, where Scanopy Cloud is another
 *  app: `link` and `license` lead to the license in Scanopy Cloud, `plans` to its plan picker, and
 *  `troubleshoot` is the troubleshooting guide a problem banner ends with. */
export const licenseBannerLinks = (): Record<string, MessageLink> => ({
	...licenseProblemExternalLinks(),
	license: { href: LICENSE_PORTAL_URL, label: license_problem_licenseLinkText() },
	plans: { href: PLAN_PICKER_PORTAL_URL, label: license_problem_plansLinkText() },
	// Named by its host, which reads the same in every language.
	link: { href: LICENSE_PORTAL_URL, label: new URL(LICENSE_PORTAL_URL).host },
	troubleshoot: {
		href: docsUrl('/docs/troubleshooting/self-hosted-server/?edition=commercial'),
		label: common_troubleshooting()
	}
});

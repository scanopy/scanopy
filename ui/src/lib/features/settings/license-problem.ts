import type { components } from '#lib/api/schema';
import {
	license_problem_certificateDates,
	license_problem_connect,
	license_problem_dns,
	license_problem_instanceLimit,
	license_problem_keyMalformed,
	license_problem_keyRefused,
	license_problem_keyRegenerated,
	license_problem_licenseLinkText,
	license_problem_organizationMissing,
	license_problem_planHasNoKey,
	license_problem_plansLinkText,
	license_problem_proxy,
	license_problem_rateLimited,
	license_problem_serverError,
	license_problem_timeout,
	license_problem_untrustedCertificate,
	common_troubleshooting
} from '#lib/paraglide/messages.js';
import { slot } from '#lib/shared/components/data/MessageWithSlots.svelte';
import type { MessageLink } from '#lib/shared/components/data/MessageWithLinks.svelte';
import { docsUrl } from '#lib/shared/utils/docs.ts';
import { LICENSE_PORTAL_URL, PLAN_PICKER_PORTAL_URL } from '#lib/shared/utils/site-links.ts';

export type LicenseProblem = components['schemas']['LicenseProblem'];

const messages: Record<LicenseProblem, () => string> = {
	dns: () => license_problem_dns(),
	connect: () => license_problem_connect({ proxy: slot('proxy') }),
	timeout: () => license_problem_timeout({ proxy: slot('proxy') }),
	untrusted_certificate: () => license_problem_untrustedCertificate({ caBundle: slot('caBundle') }),
	certificate_dates: () => license_problem_certificateDates(),
	proxy: () => license_problem_proxy(),
	server_error: () => license_problem_serverError(),
	rate_limited: () => license_problem_rateLimited(),
	key_malformed: () => license_problem_keyMalformed({ license: slot('license') }),
	key_regenerated: () => license_problem_keyRegenerated({ license: slot('license') }),
	organization_missing: () => license_problem_organizationMissing({ email: slot('email') }),
	plan_has_no_key: () => license_problem_planHasNoKey({ plans: slot('plans') }),
	instance_limit: () => license_problem_instanceLimit({ license: slot('license') }),
	key_refused: () => license_problem_keyRefused({ license: slot('license') })
};

/** Every problem a server can report, from the exhaustive map above. */
export const LICENSE_PROBLEMS = Object.keys(messages) as LicenseProblem[];

/** The cause and next step, with `slot()` markers for its links. Render it with
 *  `licenseBannerLinks`, or with in-app actions for the `license` and `plans` slots. */
export const licenseProblemMessage = (problem: LicenseProblem): string => messages[problem]();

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
	caBundle: {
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

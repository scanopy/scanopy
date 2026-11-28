import type { components } from '#lib/api/schema';

type PublicConfig = Pick<
	components['schemas']['PublicConfigResponse'],
	'public_url' | 'public_url_configured'
>;

/**
 * Whether links the server builds from `SCANOPY_PUBLIC_URL` would point somewhere this browser
 * didn't come from: the operator never set the address, so it is the localhost default, and the
 * page is open at a different address. Invite links, email links, the OIDC callback and Daemon
 * Poll install commands then point at the wrong place. A server only ever used at its default
 * address isn't flagged.
 */
export function publicUrlUnset(config: PublicConfig | undefined, origin: string): boolean {
	if (!config || config.public_url_configured) return false;
	try {
		return new URL(config.public_url).origin !== origin;
	} catch {
		return true;
	}
}

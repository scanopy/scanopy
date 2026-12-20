/**
 * Whether the org's owner sees its license key: the Billing tab's license key card, and the
 * server setup a licensed org lands on. The landing in routes/+page.svelte uses it too, so the
 * two can't disagree.
 *
 * - `isOwner`: license keys are owner-only.
 * - `isDemoOrg`: a demo org never holds a license.
 * - `isCloudDeployment`: only Scanopy Cloud sells licenses through Stripe; a self-hosted server
 *   has nothing to show.
 * - `signingAvailable`: no signing key means the mint endpoints fail and no self-hosted plan can
 *   be bought, so the card would only produce an error toast.
 *
 * Takes booleans so it can be tested without the metadata store.
 */
export function licenseKeyVisible(s: {
	isOwner: boolean;
	isDemoOrg: boolean;
	isCloudDeployment: boolean;
	signingAvailable: boolean;
}): boolean {
	return s.isOwner && !s.isDemoOrg && s.isCloudDeployment && s.signingAvailable;
}

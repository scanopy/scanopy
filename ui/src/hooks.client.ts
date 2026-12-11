import type { HandleClientError } from '@sveltejs/kit/hooks';
import { captureError } from '#lib/shared/utils/analytics.ts';

/**
 * An error no `RegionBoundary` contained reaches SvelteKit, which replaces the app with its error
 * page. Send the ones our code threw to PostHog, so a page crash shows up there before anyone
 * reports it. Framework errors (a 404) are not crashes. Returning nothing keeps SvelteKit's message.
 */
export const handleError: HandleClientError = (input) => {
	if (input.kind !== 'unknown') return;
	captureError(input.error, 'root');
};

import type { HandleClientError } from '@sveltejs/kit/hooks';
import { captureError } from '#lib/shared/utils/analytics.ts';
import { appErrorFrom } from '#lib/shared/components/layout/bug-report-context.ts';

/**
 * Every error a render throws passes through here before a boundary sees it: one a
 * `RegionBoundary` contains, and one that reaches SvelteKit's error page. This is the one place
 * that has the thrown value, so it logs it, sends it to PostHog, and hands the boundary its
 * message and stack for the bug report. Framework errors (a 404) are not crashes and keep
 * SvelteKit's own error.
 */
export const handleError: HandleClientError = (input) => {
	if (input.kind !== 'unknown') return;
	console.error(input.error);
	captureError(input.error);
	return appErrorFrom(input.error);
};

import type { ServerOs } from '#lib/features/billing/queries.ts';

/** The OSes the server installs on, in the order the OS selector offers them. Typed by the
 *  generated enum, so a renamed backend variant fails `npm run check`. */
export const SERVER_OSES: ServerOs[] = ['linux', 'windows'];

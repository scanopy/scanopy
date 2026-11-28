/**
 * Where an install flow is while it waits for the thing it installed to connect: the command
 * isn't run yet (`idle`), it was run and the flow polls for the first contact (`waiting`), it
 * arrived (`connected`), or the wait ran out and the flow shows troubleshooting (`trouble`).
 * Polling continues in `trouble`, so a late arrival still ends on `connected`.
 */
export type ConnectionStatus = 'idle' | 'waiting' | 'connected' | 'trouble';

/** How long `waiting` lasts before it becomes `trouble`. */
export const CONNECTION_WAIT_MS = 45_000;

/** How often a waiting flow polls for the arrival. */
export const CONNECTION_POLL_MS = 5_000;

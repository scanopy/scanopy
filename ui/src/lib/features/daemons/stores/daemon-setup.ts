import { writable } from 'svelte/store';
import type { ConnectionStatus } from '#lib/shared/components/setup/connection-status.ts';

export type DaemonConnectionStatus = ConnectionStatus;

export const daemonSetupState = writable<{
	connectionStatus: DaemonConnectionStatus;
}>({ connectionStatus: 'idle' });

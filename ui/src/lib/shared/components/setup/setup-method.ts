import type { components } from '#lib/api/schema';
import {
	mcpShipped,
	type UserApiKey,
	type UserOrgPermissions
} from '#lib/features/user_api_keys/queries.ts';
import { permissions } from '#lib/shared/stores/metadata.ts';
import type { ConnectionStatus } from '#lib/shared/components/setup/connection-status.ts';
import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
import {
	common_back,
	setupWithAi_installTitle,
	setupWithAi_methodStep
} from '#lib/paraglide/messages.js';

/** Who does a setup: the user's own AI agent, or the user in the steps that follow. */
export type SetupMethod = 'ai' | 'manual';

/** Whether a setup starts by asking for its method. Until AI setup ships there is only one. */
export function offersAiSetup(): boolean {
	return mcpShipped();
}

/** What an AI agent, or the user, can set up. */
export type SetupTarget = components['schemas']['SetupTarget'];

/** The key the command on screen uses. */
type AgentKey =
	/** Created for this setup, so the command holds it. */
	| { type: 'new'; id: string; commands: components['schemas']['McpInstallCommands'] }
	/** Saved on the agent's computer already. A use after `usedBefore` means the command ran. */
	| { type: 'saved'; id: string; usedBefore: string };

type AgentSetupState =
	| { type: 'idle' }
	/** The key is on its way: its request outlives the step, so a return to it asks for no other. */
	| { type: 'preparing' }
	/** `useConnected` is what the failed try was given, for the next one. */
	| { type: 'failed'; useConnected: boolean }
	/** `command` is whether the command has run. The setup itself has a status of its own. */
	| { type: 'ready'; key: AgentKey; command: ConnectionStatus };

/** How far a setup by an agent got. The modal keeps it, so Back doesn't lose the command, which is
 * shown once and holds a key. */
export interface AgentSetup {
	state: AgentSetupState;
}

export function newAgentSetup(): AgentSetup {
	return { state: { type: 'idle' } };
}

/**
 * Whether `key`, last used at `lastUsed`, was used since its command appeared. `lastUsed` can come
 * from a cache that is older than `usedBefore`, so only a later time counts.
 */
export function usedSince(key: AgentKey, lastUsed: string | null | undefined): boolean {
	if (lastUsed == null) return false;
	return key.type === 'new' || Date.parse(lastUsed) > Date.parse(key.usedBefore);
}

/** How far `setup` was when the user left it, for analytics. */
export function agentSetupStatus({ state }: AgentSetup) {
	return state.type === 'ready' ? state.command : state.type;
}

const RECENT_USE_MS = 7 * 24 * 60 * 60_000;

/**
 * The MCP key an agent of this user is connected with: one used in the last week that can do a setup
 * needing `level` on any site. An agent uses its key each time it starts.
 */
export function connectedKey(
	keys: UserApiKey[],
	level: UserOrgPermissions,
	now: number
): UserApiKey | undefined {
	return keys.find(
		(key) =>
			key.key_type === 'mcp' &&
			key.is_enabled &&
			key.site_ids == null &&
			key.last_used != null &&
			now - Date.parse(key.last_used) < RECENT_USE_MS &&
			(key.expires_at == null || Date.parse(key.expires_at) > now) &&
			key.permissions != null &&
			permissions.getMetadata(key.permissions).grantable_api_key_permissions.includes(level)
	);
}

/** A setup's steps: the method, then those of the method picked. */
export function setupTabs(method: SetupMethod | null, manualTabs: ModalTab[]): ModalTab[] {
	if (!offersAiSetup()) return manualTabs;
	const first = { id: 'method', label: setupWithAi_methodStep() };
	if (method === 'ai') return [first, { id: 'agent', label: setupWithAi_installTitle() }];
	return method === 'manual' ? [first, ...manualTabs] : [first];
}

/** Back to the method step, where there is one. */
export function backToMethod(onBack: () => void): ModalAction[] {
	return offersAiSetup() ? [{ role: 'secondary', label: common_back(), onClick: onBack }] : [];
}

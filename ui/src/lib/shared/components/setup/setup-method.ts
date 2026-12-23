import type { components } from '#lib/api/schema';
import { mcpShipped } from '#lib/features/user_api_keys/queries.ts';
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

/** How far a setup by an agent got. The modal keeps it, so Back doesn't lose the command, which is
 * shown once and holds a key. */
export interface AgentSetup {
	created: {
		commands: components['schemas']['McpInstallCommands'];
		expiresAt: string | null;
	} | null;
	waiting: boolean;
}

export const NO_AGENT_SETUP: AgentSetup = { created: null, waiting: false };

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

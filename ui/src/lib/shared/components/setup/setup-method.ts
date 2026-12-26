import { Check, Copy } from '@lucide/svelte';
import cliPerShell from '#lib/data/cli-commands.json';
import type { components } from '#lib/api/schema';
import {
	mcpShipped,
	type UserApiKey,
	type UserOrgPermissions
} from '#lib/features/user_api_keys/queries.ts';
import { detectOS, type DaemonOS } from '#lib/features/daemons/utils.ts';
import { permissions } from '#lib/shared/stores/metadata.ts';
import { pushSuccess, pushWarning } from '#lib/shared/stores/feedback.ts';
import { trackEvent } from '#lib/shared/utils/analytics.ts';
import { copyText } from '#lib/shared/utils/clipboard.ts';
import type { ConnectionStatus } from '#lib/shared/components/setup/connection-status.ts';
import type { ModalTab } from '#lib/shared/components/layout/GenericModal.svelte';
import type { ModalAction } from '#lib/shared/components/layout/modalActions.ts';
import {
	common_back,
	common_close,
	common_copied,
	common_failedToCopy,
	common_install,
	common_next,
	daemons_installCopyCommand,
	daemons_installIveRunCommand,
	daemons_installReturnToCommands,
	setupWithAi_installTitle,
	setupWithAi_methodStep,
	setupWithAi_windowsHint,
	setupWithAi_windowsHintNpm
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
	/**
	 * `command` is how far the command got: on screen, run, or known to Scanopy. What the agent sets
	 * up has a status of its own. `copied` holds for the command on screen.
	 */
	| { type: 'ready'; key: AgentKey; command: ConnectionStatus; copied: boolean };

/** How far a setup by an agent got. The modal keeps it, so Back doesn't lose the command, which is
 * shown once and holds a key. */
export interface AgentSetup {
	state: AgentSetupState;
	/** The OS of the computer the agent runs on, which can differ from the one being set up. */
	os: DaemonOS;
	/** Where a new key's command gets the CLI from. A saved key's command always uses npm. */
	cli: CliSource;
}

export function newAgentSetup(): AgentSetup {
	return { state: { type: 'idle' }, os: detectOS(), cli: DEFAULT_CLI };
}

/** A text for a terminal on macOS or Linux, and its counterpart for PowerShell. */
export interface PerShell {
	unix: string;
	windows: string;
}

export function shellOf(os: DaemonOS): keyof PerShell {
	return os === 'windows' ? 'windows' : 'unix';
}

/** Where a command gets the `scanopy` CLI from. */
export type CliSource = components['schemas']['CliSource'];

/** The source each setup window opens with, where the command has both. */
export const DEFAULT_CLI: CliSource = 'npm';

/** `scanopy <args>`, with the CLI from `cli`. */
function cliCommands(cli: CliSource, args: string): PerShell {
	const { unix, windows } = cliPerShell[cli];
	return { unix: `${unix} ${args}`, windows: `${windows} ${args}` };
}

/** Commands that each save a host's logs for a bug report, and the shell they are written for. */
export interface DiagnoseCommands {
	commands: string[];
	shell: keyof PerShell;
}

/**
 * The commands that save a host's logs for a bug report, by where its install got the CLI from: both
 * when that isn't known. Without an OS, they are written for a Linux or macOS terminal.
 */
export function diagnoseCommands(
	target: SetupTarget,
	os: DaemonOS | null,
	cli: CliSource | null
): DiagnoseCommands {
	const shell = os ? shellOf(os) : 'unix';
	const sources: CliSource[] = cli ? [cli] : ['script', 'npm'];
	return {
		commands: sources.map((source) => cliCommands(source, `${target} diagnose`)[shell]),
		shell
	};
}

/** The commands that connect an agent with a new key, with the CLI from `cli`. */
export function mcpCommands(
	commands: components['schemas']['McpInstallCommands'],
	cli: CliSource
): PerShell {
	return cli === 'npm' ? commands.npm : commands;
}

/** How to open PowerShell for `mcpCommands`: only the script writes to Program Files. */
export function mcpWindowsHint(cli: CliSource): string {
	return cli === 'npm' ? setupWithAi_windowsHintNpm() : setupWithAi_windowsHint();
}

/** Where the command on screen gets the CLI from. */
export function agentCli({ state, cli }: AgentSetup): CliSource {
	return state.type === 'ready' && state.key.type === 'saved' ? 'npm' : cli;
}

/** The command that connects the agent with `key`, and starts it on setting up `target`. */
export function agentCommands(setup: AgentSetup, key: AgentKey, target: SetupTarget): PerShell {
	const cli = agentCli(setup);
	if (key.type === 'new') return mcpCommands(key.commands, cli);
	return cliCommands(cli, `mcp install --set-up ${target}`);
}

/** The command on screen was copied, from the footer or its own button. */
export function agentCommandCopied(setup: AgentSetup, target: SetupTarget) {
	const { state } = setup;
	if (state.type !== 'ready') return;
	state.copied = true;
	pushSuccess(common_copied());
	trackEvent('setup_with_ai_copied', {
		target,
		key: state.key.type,
		cli_source: agentCli(setup)
	});
}

export function selectAgentOs(setup: AgentSetup, os: DaemonOS) {
	if (setup.os === os) return;
	setup.os = os;
	if (setup.state.type === 'ready') setup.state.copied = false;
}

export function selectAgentCli(setup: AgentSetup, cli: CliSource) {
	setup.cli = cli;
	if (setup.state.type === 'ready') setup.state.copied = false;
}

/**
 * Whether `key`, last used at `lastUsed`, was used since its command appeared. `lastUsed` can come
 * from a cache that is older than `usedBefore`, so only a later time counts.
 */
export function usedSince(key: AgentKey, lastUsed: string | null | undefined): boolean {
	if (lastUsed == null) return false;
	return key.type === 'new' || Date.parse(lastUsed) > Date.parse(key.usedBefore);
}

/**
 * Moves `setup` on when its key's last use means the command ran. An agent at work uses a saved key
 * too, so only a use after the command was copied counts for one.
 */
export function noteKeyUse({ state }: AgentSetup, lastUsed: string | null | undefined) {
	if (state.type !== 'ready' || lastUsed == null || !usedSince(state.key, lastUsed)) return;
	if (state.key.type === 'saved' && state.command === 'idle') {
		if (!state.copied) state.key.usedBefore = lastUsed;
		return;
	}
	state.command = 'connected';
}

/** How far `setup` was when the user left it, for analytics. */
export function agentSetupStatus({ state }: AgentSetup) {
	if (state.type !== 'ready') return state.type;
	return state.command === 'idle' ? 'shown' : state.command;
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

/** The steps of a setup by an agent: connecting it, then waiting for what it installs. */
const AGENT_STEPS = ['agent', 'agent-install'] as const;
export type AgentStep = (typeof AGENT_STEPS)[number];

export function isAgentStep(step: string): step is AgentStep {
	return AGENT_STEPS.some((agentStep) => agentStep === step);
}

/** The user's agent runs an install. `onManual` leaves the agent for the manual steps. */
export interface AgentInstaller {
	type: 'agent';
	onManual: () => void;
}

/** A setup's steps: the method, then those of the method picked. `install` is how far the agent's install got. */
export function setupTabs(
	method: SetupMethod | null,
	manualTabs: ModalTab[],
	{ state }: AgentSetup,
	install: ConnectionStatus
): ModalTab[] {
	if (!offersAiSetup()) return manualTabs;
	const first = { id: 'method', label: setupWithAi_methodStep() };
	if (method === 'ai') {
		const reached =
			install === 'connected' || (state.type === 'ready' && state.command === 'connected');
		return [
			first,
			{ id: 'agent', label: setupWithAi_installTitle() },
			{ id: 'agent-install', label: common_install(), disabled: !reached }
		];
	}
	return method === 'manual' ? [first, ...manualTabs] : [first];
}

/** Back to the method step, where there is one. */
export function backToMethod(onBack: () => void): ModalAction[] {
	return offersAiSetup() ? [{ role: 'secondary', label: common_back(), onClick: onBack }] : [];
}

/**
 * The footer of the step that connects the agent, which moves on as a manual install's does.
 * `install` is how far the agent's install got.
 */
export function agentActions(
	setup: AgentSetup,
	target: SetupTarget,
	install: ConnectionStatus,
	{ onBack, onNext, onClose }: { onBack: () => void; onNext: () => void; onClose: () => void }
): ModalAction[] {
	const { state } = setup;
	if (state.type !== 'ready') return backToMethod(onBack);

	const returnToCommand: ModalAction = {
		role: 'secondary',
		label: daemons_installReturnToCommands(),
		onClick: () => (state.command = 'idle')
	};
	switch (state.command) {
		case 'idle':
			return [
				...backToMethod(onBack),
				state.copied
					? {
							role: 'primary',
							label: daemons_installIveRunCommand(),
							onClick: () => {
								state.command = 'waiting';
								trackEvent('setup_with_ai_command_run', { target, key: state.key.type });
							},
							icon: Check
						}
					: {
							role: 'primary',
							label: daemons_installCopyCommand(),
							onClick: () => copyAgentCommand(setup, target),
							icon: Copy
						}
			];
		case 'waiting':
		case 'trouble':
			return [returnToCommand, { role: 'cancel', label: common_close(), onClick: onClose }];
		case 'connected':
			return [
				// A saved key's use can be the agent's own work, so the command stays within reach. It is
				// copied again, so that only a use after that counts.
				...(state.key.type === 'saved' && install !== 'connected'
					? [
							{
								...returnToCommand,
								onClick: () => {
									state.command = 'idle';
									state.copied = false;
								}
							}
						]
					: []),
				{ role: 'primary', label: common_next(), onClick: onNext }
			];
	}
}

async function copyAgentCommand(setup: AgentSetup, target: SetupTarget) {
	if (setup.state.type !== 'ready') return;
	try {
		await copyText(agentCommands(setup, setup.state.key, target)[shellOf(setup.os)]);
		agentCommandCopied(setup, target);
	} catch (error) {
		pushWarning(common_failedToCopy({ error: String(error) }));
	}
}

/** The footer while the agent installs, until what it installs connects. */
export function agentInstallActions(onBack: () => void, onClose: () => void): ModalAction[] {
	return [
		{ role: 'secondary', label: common_back(), onClick: onBack },
		{ role: 'cancel', label: common_close(), onClick: onClose }
	];
}

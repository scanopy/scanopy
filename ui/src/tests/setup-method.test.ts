import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mcpShipped } from '#lib/features/user_api_keys/queries.ts';
import type { ConnectionStatus } from '#lib/shared/components/setup/connection-status.ts';
import {
	agentActions,
	backToMethod,
	newAgentSetup,
	noteKeyUse,
	selectAgentOs,
	setupTabs,
	type AgentSetup
} from '#lib/shared/components/setup/setup-method.ts';

vi.mock('#lib/features/user_api_keys/queries.ts', () => ({ mcpShipped: vi.fn() }));

const manual = [
	{ id: 'configure', label: 'Configure' },
	{ id: 'install', label: 'Install' }
];
const ids = (method: 'ai' | 'manual' | null) =>
	setupTabs(method, manual, newAgentSetup(), 'idle').map((tab) => tab.id);

function shown(command: ConnectionStatus, type: 'new' | 'saved' = 'new'): AgentSetup {
	const key =
		type === 'new'
			? {
					type,
					id: 'k',
					commands: {
						unix: 'u',
						windows: 'w',
						url: 'https://s/mcp',
						npm: { unix: 'nu', windows: 'nw' }
					}
				}
			: { type, id: 'k', usedBefore: '2026-12-24T10:00:00Z' };
	return { os: 'linux', cli: 'npm', state: { type: 'ready', key, command, copied: false } };
}
const footer = (setup: AgentSetup, install: ConnectionStatus = 'idle') =>
	agentActions(setup, 'daemon', install, { onBack: () => {}, onNext: () => {}, onClose: () => {} });
const primary = (setup: AgentSetup) => footer(setup).find((action) => action.role === 'primary');

describe('setup steps', () => {
	beforeEach(() => vi.mocked(mcpShipped).mockReturnValue(true));

	it('shows the steps of the method picked, and none before', () => {
		expect(ids(null)).toEqual(['method']);
		expect(ids('ai')).toEqual(['method', 'agent', 'agent-install']);
		expect(ids('manual')).toEqual(['method', 'configure', 'install']);
		expect(backToMethod(() => {})).toHaveLength(1);
	});

	it('leaves the manual setup as it was while AI setup is unreleased', () => {
		vi.mocked(mcpShipped).mockReturnValue(false);
		expect(ids(null)).toEqual(['configure', 'install']);
		expect(backToMethod(() => {})).toHaveLength(0);
	});
});

describe('connecting an agent', () => {
	beforeEach(() => vi.mocked(mcpShipped).mockReturnValue(true));

	it('opens the install step once the command reached Scanopy', () => {
		const isOpen = (command: ConnectionStatus) =>
			!setupTabs('ai', manual, shown(command), 'idle').at(-1)?.disabled;
		expect(isOpen('waiting')).toBe(false);
		expect(isOpen('trouble')).toBe(false);
		expect(isOpen('connected')).toBe(true);
	});

	it('starts the wait only after a copy of the command on screen', () => {
		const setup = shown('idle');
		const copy = primary(setup)?.label;
		if (setup.state.type === 'ready') setup.state.copied = true;
		expect(primary(setup)?.label).not.toBe(copy);

		selectAgentOs(setup, 'windows');
		expect(primary(setup)?.label).toBe(copy);

		if (setup.state.type === 'ready') setup.state.copied = true;
		selectAgentOs(setup, 'windows');
		primary(setup)?.onClick();
		expect(setup.state).toMatchObject({ command: 'waiting' });
	});

	it('leads back to the command from the wait and its help, and on from the confirmation', () => {
		for (const command of ['waiting', 'trouble'] as const) {
			const setup = shown(command);
			expect(primary(setup)).toBeUndefined();
			footer(setup)[0].onClick();
			expect(setup.state).toMatchObject({ command: 'idle' });
		}
		expect(footer(shown('connected'))).toHaveLength(1);
		// An agent at work uses a saved key too, so its command stays within reach.
		expect(footer(shown('connected', 'saved'))).toHaveLength(2);
	});

	it('counts a use of a saved key only after the command was copied', () => {
		const setup = shown('idle', 'saved');
		const run = () => {
			if (setup.state.type === 'ready') setup.state.copied = true;
			primary(setup)?.onClick();
		};
		noteKeyUse(setup, '2026-12-24T10:05:00Z');
		run();
		noteKeyUse(setup, '2026-12-24T10:05:00Z');
		expect(setup.state).toMatchObject({ command: 'waiting' });
		noteKeyUse(setup, '2026-12-24T10:06:00Z');
		expect(setup.state).toMatchObject({ command: 'connected' });

		footer(setup)[0].onClick();
		noteKeyUse(setup, '2026-12-24T10:06:00Z');
		run();
		noteKeyUse(setup, '2026-12-24T10:06:00Z');
		expect(setup.state).toMatchObject({ command: 'waiting' });
	});

	it('keeps the connected install within reach', () => {
		expect(footer(shown('connected', 'saved'), 'connected')).toHaveLength(1);
		const install = setupTabs('ai', manual, shown('idle'), 'connected').at(-1);
		expect(install?.disabled).toBe(false);
	});

	it('takes any use of a new key for the command', () => {
		const setup = shown('idle');
		noteKeyUse(setup, null);
		expect(setup.state).toMatchObject({ command: 'idle' });
		noteKeyUse(setup, '2026-12-24T09:00:00Z');
		expect(setup.state).toMatchObject({ command: 'connected' });
	});
});

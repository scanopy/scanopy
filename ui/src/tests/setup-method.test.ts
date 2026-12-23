import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mcpShipped } from '#lib/features/user_api_keys/queries.ts';
import { backToMethod, setupTabs } from '#lib/shared/components/setup/setup-method.ts';

vi.mock('#lib/features/user_api_keys/queries.ts', () => ({ mcpShipped: vi.fn() }));

const manual = [
	{ id: 'configure', label: 'Configure' },
	{ id: 'install', label: 'Install' }
];
const ids = (method: 'ai' | 'manual' | null) => setupTabs(method, manual).map((tab) => tab.id);

describe('setup steps', () => {
	beforeEach(() => vi.mocked(mcpShipped).mockReturnValue(true));

	it('shows the steps of the method picked, and none before', () => {
		expect(ids(null)).toEqual(['method']);
		expect(ids('ai')).toEqual(['method', 'agent']);
		expect(ids('manual')).toEqual(['method', 'configure', 'install']);
		expect(backToMethod(() => {})).toHaveLength(1);
	});

	it('leaves the manual setup as it was while AI setup is unreleased', () => {
		vi.mocked(mcpShipped).mockReturnValue(false);
		expect(ids(null)).toEqual(['configure', 'install']);
		expect(backToMethod(() => {})).toHaveLength(0);
	});
});

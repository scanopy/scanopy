import { describe, expect, it, vi } from 'vitest';

vi.mock('#lib/shared/stores/modal-registry.ts', () => ({
	openModal: vi.fn(),
	closeModal: vi.fn(),
	navigateToEntity: vi.fn()
}));
vi.mock('#lib/features/credentials/utils/prefill.ts', () => ({
	createIntegrationCredentialLabel: () => 'Create credential',
	openCredentialCreate: vi.fn()
}));

import warningCodes from '#lib/data/warning-codes.json';
import { hasDestination } from '#lib/features/discovery/utils/warningActions.ts';
import type { DiscoveryWarningCode } from '#lib/features/discovery/utils/warnings.ts';

/**
 * A row filed under *Fix in Scanopy* promises the reader a fix to open, so every code the backend
 * files there needs a destination in `warningActions.ts`. Which codes those are comes from the
 * backend's metadata, so moving a code into that remedy is checked as well as adding one.
 */
describe('Fix in Scanopy warnings', () => {
	it('each have a destination to open', () => {
		const missing = warningCodes
			.filter((c) => c.category === 'FixInScanopy')
			.map((c) => c.id as DiscoveryWarningCode)
			.filter((code) => !hasDestination(code));
		expect(missing).toEqual([]);
	});
});

import { describe, it, expect } from 'vitest';
import { canTrialTopology, topologyTrialDays } from '#lib/shared/utils/trial.ts';
import type { Organization } from '#lib/features/organizations/types.ts';

function org(overrides: Partial<Organization> = {}): Organization {
	return {
		id: '00000000-0000-4000-8000-000000000000',
		created_at: '2026-01-01T00:00:00Z',
		updated_at: '2026-01-01T00:00:00Z',
		name: 'Acme',
		setup: [],
		daemon_connected: false,
		plan_recommendation: {},
		trial_available: true,
		plan: { type: 'Free' } as Organization['plan'],
		plan_status: null,
		...overrides
	};
}

// The topology gate offers a trial only when the server would grant one (`trial_available`, the
// rule the plan picker follows).
describe('topology gate trial offer', () => {
	it('is offered when the server has a trial available', () => {
		expect(topologyTrialDays()).toBeGreaterThan(0);
		expect(canTrialTopology(org())).toBe(true);
	});

	it('is withheld when the server has none', () => {
		expect(canTrialTopology(org({ trial_available: false }))).toBe(false);
	});
});

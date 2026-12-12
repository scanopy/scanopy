import { describe, it, expect } from 'vitest';
import {
	licenseHomeTabs,
	lockedOrgKeepsModal,
	sidebarEntryOpens,
	type Organization
} from '#lib/features/organizations/types.ts';
import { modalTabId } from '#lib/shared/entity-ui-config.ts';

type Plan = NonNullable<Organization['plan']>;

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

function plan(type: string): Plan {
	return { type } as Plan;
}

/** The sidebar entries an org sees, out of a nav with the main tabs, Issues and Settings. */
function visibleEntries(o: Organization, isCloud: boolean): string[] {
	const tabs = licenseHomeTabs(o, isCloud);
	return ['setup', 'topology', 'hosts', 'daemons-group', 'issues', 'users', 'settings'].filter(
		(id) => sidebarEntryOpens(id, tabs)
	);
}

describe('the sidebar of a license-plan org on Scanopy Cloud', () => {
	// The same org before its trial starts, while it runs, and after it lapses: the server opens
	// the same routes to all three.
	const lifecycle: Record<string, Organization> = {
		beforeTrial: org({ plan: plan('SelfHostedStandard'), plan_status: null }),
		trialing: org({
			plan: plan('SelfHostedStandard'),
			plan_status: 'trialing',
			trial_end_date: '2027-01-03T00:00:00Z'
		}),
		lapsed: org({
			plan: plan('SelfHostedStandard'),
			plan_status: 'cancelled',
			trial_end_date: '2026-11-01T00:00:00Z'
		})
	};

	it.each(Object.entries(lifecycle))(
		'shows only Setup, Issues, Users and Settings (%s)',
		(_, o) => {
			expect(visibleEntries(o, true)).toEqual(['setup', 'issues', 'users', 'settings']);
		}
	);

	it('shows every entry to a cloud plan', () => {
		const cloud = org({ plan: plan('Pro'), plan_status: 'active' });
		expect(visibleEntries(cloud, true)).toEqual([
			'setup',
			'topology',
			'hosts',
			'daemons-group',
			'issues',
			'users',
			'settings'
		]);
	});

	it('shows every entry on a self-hosted server, whatever the plan', () => {
		expect(visibleEntries(lifecycle.trialing, false)).toHaveLength(7);
	});
});

describe('the modals a locked license-plan org keeps open on Scanopy Cloud', () => {
	const trialing = org({
		plan: plan('SelfHostedStandard'),
		plan_status: 'trialing',
		trial_end_date: '2027-01-03T00:00:00Z'
	});
	const tabs = licenseHomeTabs(trialing, true);
	const keeps = (name: string) => lockedOrgKeepsModal(name, modalTabId(name), tabs);

	it('keeps the Users tab invite and editor modals', () => {
		expect(keeps('invite-user')).toBe(true);
		expect(keeps('user-editor')).toBe(true);
	});

	it('keeps Settings and server setup', () => {
		expect(keeps('settings')).toBe(true);
		expect(keeps('server-setup')).toBe(true);
	});

	it('closes the modals of tabs the plan keeps locked', () => {
		expect(keeps('host-editor')).toBe(false);
		expect(keeps('site-editor')).toBe(false);
	});
});

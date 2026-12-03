import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('#lib/shared/stores/modal-registry.ts', () => ({
	openModal: vi.fn(),
	openModalOnTab: vi.fn(),
	showTab: vi.fn(),
	closeModal: vi.fn(),
	navigateToEntity: vi.fn()
}));
vi.mock('#lib/shared/stores/url-state.ts', () => ({ openTab: vi.fn() }));

import issueActionsJson from '#lib/data/issue-actions.json';
import credentialIntegrationsJson from '#lib/data/credential-integrations.json';
import { openModal, openModalOnTab } from '#lib/shared/stores/modal-registry.ts';
import { openTab } from '#lib/shared/stores/url-state.ts';
import {
	issueActionRun,
	issueRowView,
	type IssueRowContext
} from '#lib/features/issues/issue-row-view.ts';
import type { Issue, IssueAction } from '#lib/features/issues/issue-list.ts';

const DAEMON = '00000000-0000-4000-8000-000000000001';
const SITE = '00000000-0000-4000-8000-000000000002';
const SCAN = '00000000-0000-4000-8000-000000000003';
const RUN = '00000000-0000-4000-8000-000000000004';

const ctx: IssueRowContext = {
	lookups: {
		daemon: () => undefined,
		host: () => undefined,
		site: () => undefined,
		credential: () => undefined,
		scan: () => undefined
	},
	onTroubleshoot: vi.fn(),
	onTroubleshootServer: vi.fn(),
	onRetryScans: vi.fn(),
	onAddPaymentMethod: vi.fn(),
	cloud: false
};

const failed = (
	reason: 'WatchdogTimeout' | 'SessionSilent' | 'DaemonReportedFailure',
	nextRunFull: boolean,
	error: string | null = null
): Issue => ({
	type: 'FailedScans',
	daemon_id: DAEMON,
	daemon_name: 'edge-01',
	site_id: SITE,
	reason,
	scans: [{ scan_id: SCAN, name: 'Office LAN', run_id: RUN, error, next_run_full: nextRunFull }]
});

/** The tab and list params the last `openTab` call opened. */
function openedTab() {
	const [tab, params] = vi.mocked(openTab).mock.lastCall ?? [];
	return { tab, params: Object.fromEntries(params ?? []) };
}

const open = vi.fn();

beforeEach(() => {
	vi.mocked(openModal).mockClear();
	vi.mocked(openTab).mockClear();
	open.mockClear();
	vi.stubGlobal('window', { location: { hash: '' }, open });
});

describe('Issue actions', () => {
	// The switch over `IssueAction` fails the type check on an action it misses; this catches a
	// fixture that carries one the build's types don't, and a label left empty.
	it.each(issueActionsJson.map((action) => action.id))(
		'%s has a button that does something',
		(id) => {
			const action = (
				id === 'SetServerEnv' ? { type: id, vars: ['SCANOPY_PUBLIC_URL'] } : { type: id }
			) as IssueAction;
			expect(typeof issueActionRun(action, failed('DaemonReportedFailure', false), ctx)).toBe(
				'function'
			);
			const fixture = issueActionsJson.find((a) => a.id === id);
			expect(fixture?.name).toBeTruthy();
		}
	);
});

describe('Daemon rows', () => {
	it('sends a daemon on standby to its own scans, whose Run wakes it', () => {
		issueRowView(
			{
				type: 'DaemonHealth',
				daemon_id: DAEMON,
				name: 'edge-01',
				site_id: SITE,
				health: 'standby'
			},
			ctx
		).fix.run();
		expect(openedTab()).toEqual({ tab: 'discovery-scans', params: { daemon_ids: DAEMON } });
	});

	it('sends an unreachable daemon to the connection help', () => {
		issueRowView(
			{
				type: 'DaemonHealth',
				daemon_id: DAEMON,
				name: 'edge-01',
				site_id: SITE,
				health: 'unreachable'
			},
			ctx
		).fix.run();
		expect(ctx.onTroubleshoot).toHaveBeenCalledWith(DAEMON);
	});
});

describe('Failed scan rows', () => {
	it("runs a failed scan again, with the failed run's error beside the button", () => {
		const view = issueRowView(failed('DaemonReportedFailure', false), ctx);
		view.fix.run();
		expect(ctx.onRetryScans).toHaveBeenCalledWith([SCAN]);
		view.guide?.run();
		expect(openModalOnTab).toHaveBeenCalledWith('discovery-history', 'discovery-history-detail', {
			id: RUN
		});
	});

	it("sends a timed-out scan to its editor's Performance tab, with the layout guide beside it", () => {
		const view = issueRowView(failed('WatchdogTimeout', false), ctx);
		view.fix.run();
		expect(openModalOnTab).toHaveBeenCalledWith('discovery-scans', 'discovery-editor', {
			id: SCAN,
			tab: 'performance'
		});
		view.guide?.run();
		expect(open.mock.calls[0][0]).toContain('#how-many-subnets-do-you-want-to-scan-on-this-site');
	});

	it('sends a silent scan to the troubleshooting help, with no guide beside it', () => {
		const view = issueRowView(failed('SessionSilent', false), ctx);
		view.fix.run();
		expect(ctx.onTroubleshoot).toHaveBeenCalled();
		expect(view.guide).toBeUndefined();
	});

	it('says a full scan runs full again only when one in the row was full', () => {
		const light = issueRowView(failed('DaemonReportedFailure', false), ctx);
		const full = issueRowView(failed('DaemonReportedFailure', true), ctx);
		expect(full.sentence.startsWith(light.sentence)).toBe(true);
		expect(full.sentence.length).toBeGreaterThan(light.sentence.length);
	});

	it("tells the newest run's error on the row", () => {
		const bare = issueRowView(failed('DaemonReportedFailure', false), ctx);
		const withError = issueRowView(
			failed('DaemonReportedFailure', false, 'Port scan failed: raw socket denied'),
			ctx
		);
		expect(withError.sentence).toContain('Port scan failed: raw socket denied');
		expect(bare.sentence).not.toContain('Port scan failed');
	});
});

describe('Account and Server rows', () => {
	it('opens the payment dialog for a missing payment method', () => {
		issueRowView(
			{ type: 'MissingPaymentMethod', renews_at: '2026-12-20T00:00:00Z' },
			ctx
		).fix.run();
		expect(ctx.onAddPaymentMethod).toHaveBeenCalled();
	});

	it('offers the trial extension beside the payment prompt only when the org can take it', () => {
		const trial: Issue = { type: 'TrialEndingWithoutPayment', trial_end: '2026-12-03T00:00:00Z' };
		expect(issueRowView(trial, ctx).alternative).toBeUndefined();
		const onExtendTrial = vi.fn();
		const view = issueRowView(trial, { ...ctx, onExtendTrial });
		view.alternative?.run();
		expect(onExtendTrial).toHaveBeenCalled();
		expect(
			issueRowView(
				{ type: 'MissingPaymentMethod', renews_at: '2026-12-20T00:00:00Z' },
				{ ...ctx, onExtendTrial }
			).alternative
		).toBeUndefined();
	});

	it('opens Settings > License for the server limit on Scanopy Cloud, and the portal elsewhere', () => {
		const limit: Issue = { type: 'LicenseInstanceLimit', active: 2, limit: 1 };
		issueRowView(limit, { ...ctx, cloud: true }).fix.run();
		expect(openModal).toHaveBeenCalledWith('settings', { tab: 'license' });
		expect(open).not.toHaveBeenCalled();

		vi.mocked(openModal).mockClear();
		issueRowView(limit, ctx).fix.run();
		expect(open).toHaveBeenCalled();
		expect(openModal).not.toHaveBeenCalled();
	});

	it("opens the server's check-in checklist, with no docs link beside it, for a silent server", () => {
		const silent: Issue = {
			type: 'LicenseServerSilent',
			last_check_in_at: '2026-11-25T00:00:00Z',
			server_version: '0.18.0',
			last_seen_ip: '203.0.113.7',
			lockout_at: '2026-12-14T00:00:00Z'
		};
		const onTroubleshootServer = vi.fn();
		const view = issueRowView(silent, { ...ctx, onTroubleshootServer });
		view.fix.run();
		expect(onTroubleshootServer).toHaveBeenCalled();
		expect(open).not.toHaveBeenCalled();
		expect(view.guide).toBeUndefined();
	});

	it('opens the docs for a server setting from its button, with no settings listed in the row', () => {
		const view = issueRowView(
			{ type: 'PublicUrlNotSet', public_url: 'http://localhost:60072', email: false, oidc: false },
			ctx
		);
		expect(view).not.toHaveProperty('envVars');
		expect(view.sentence).toContain('http://localhost:60072');
		view.fix.run();
		expect(open).toHaveBeenCalled();
		expect(view.guide).toBeUndefined();
	});
});

describe('Credential rows', () => {
	it("names the integration on an uncovered integration's create button", () => {
		const view = issueRowView(
			{ type: 'UncoveredIntegration', integration: 'Snmp', host_ids: [], site_ids: [SITE] },
			ctx
		);
		const snmp = credentialIntegrationsJson.find((i) => i.id === 'Snmp')?.name ?? '';
		expect(snmp).toBeTruthy();
		expect(view.fix.label).toContain(snmp);
		expect(view.fix.label).not.toContain('{');
	});
});

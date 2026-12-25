//! Each Issue type's condition, tested from a hand-built [`IssueContext`].

use super::*;
use crate::daemon::discovery::types::warnings::CredentialAttempt;
use crate::server::credentials::r#impl::{
    capability::CapabilityGap, mapping::CredentialQueryPayloadDiscriminants,
};
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::{
    billing::types::base::PlanStatus,
    config::ServerConfig,
    issues::types::{IssueAction, IssueCategory, IssueEntry, IssueOverrides, IssuePriority},
    license::{
        instances::ServerInstanceFacts,
        online::InstanceUsage,
        types::{LicenseClaims, LicenseStatus},
    },
};
use IssueDiscriminants as T;
use strum::IntoEnumIterator;

fn daemon(site_id: Uuid, health: DaemonHealth) -> IssueDaemon {
    IssueDaemon {
        id: Uuid::new_v4(),
        name: "edge-01".to_string(),
        site_id,
        health,
        version: Some(Version::new(0, 18, 0)),
    }
}

fn site(name: &str) -> IssueSite {
    IssueSite {
        id: Uuid::new_v4(),
        name: name.to_string(),
    }
}

/// An org whose user may write everything, with its first daemon connected and nothing found.
fn ctx() -> IssueContext {
    IssueContext {
        daemons: Vec::new(),
        sites: vec![site("Head office")],
        targetless_credentials: Vec::new(),
        uncovered_integrations: Vec::new(),
        daemon_host_credentials: Vec::new(),
        run_warnings: Vec::new(),
        failed_scans: Vec::new(),
        unconfirmed_hosts: Vec::new(),
        unconfirmed_subnets: Vec::new(),
        subject_names: Default::default(),
        install_daemon_recorded: true,
        can_write: Some(Resource::iter().collect()),
        billing: BillingFacts::default(),
        license: None,
        available_upgrade: None,
        server: None,
        cloud_license: None,
        now: crate::server::shared::clock::now(),
    }
}

fn without_write(mut ctx: IssueContext, resource: Resource) -> IssueContext {
    if let Some(writable) = ctx.can_write.as_mut() {
        writable.remove(&resource);
    }
    ctx
}

fn count(issue_type: T, ctx: &IssueContext) -> usize {
    issue_type.items(ctx).len()
}

fn items(issue_type: T, ctx: &IssueContext) -> Vec<Issue> {
    issue_type.items(ctx)
}

fn needs_newer_daemon(last_unsupported: Version) -> DiscoveryWarning {
    DiscoveryWarning::CredentialNeedsNewerDaemon {
        integration: CredentialQueryPayloadDiscriminants::Snmp,
        credential_id: Some(Uuid::new_v4()),
        gap: CapabilityGap::ParsesCredentialType,
        last_unsupported_daemon_version: last_unsupported,
        daemon_version: None,
    }
}

fn time_limit() -> DiscoveryWarning {
    DiscoveryWarning::ScanTimeLimit {
        hours: 4,
        hosts_not_scanned: 12,
    }
}

#[test]
fn every_unhealthy_daemon_is_an_issue() {
    let mut ctx = ctx();
    let site_id = ctx.sites[0].id;
    let outdated = daemon(site_id, DaemonHealth::Outdated);
    ctx.daemons = vec![daemon(site_id, DaemonHealth::Healthy), outdated.clone()];
    let items = items(T::DaemonHealth, &ctx);
    assert!(matches!(
        items.as_slice(),
        [Issue::DaemonHealth { daemon_id, health: DaemonHealth::Outdated, .. }]
            if *daemon_id == outdated.id
    ));
}

/// A daemon's row takes its health's priority, so one daemon moves between levels as its status
/// changes, and every status a row can carry has a priority.
#[test]
fn a_daemon_row_follows_its_health_priority() {
    let site_id = Uuid::new_v4();
    for health in DaemonHealth::iter() {
        let mut ctx = ctx();
        ctx.daemons = vec![daemon(site_id, health)];
        let rows = items(T::DaemonHealth, &ctx);
        match health.issue_priority() {
            None => assert!(rows.is_empty(), "{health:?} is not an Issue"),
            Some(priority) => {
                assert_eq!(rows.len(), 1, "{health:?}");
                assert_eq!(rows[0].priority(), priority, "{health:?}");
            }
        }
    }
}

/// Before any daemon connects, the first daemon's state shows on the InstallDaemon Setup step,
/// so it raises no Issue. A daemon that never connects after another has is an Issue.
#[test]
fn a_never_connected_daemon_is_an_issue_only_after_the_first_connection() {
    let mut ctx = ctx();
    ctx.install_daemon_recorded = false;
    let site_id = ctx.sites[0].id;
    for unconnected in DaemonHealth::iter().filter(|h| h.is_unconnected()) {
        ctx.daemons = vec![daemon(site_id, unconnected)];
        assert_eq!(count(T::DaemonHealth, &ctx), 0, "{unconnected:?}");
    }

    let second = daemon(site_id, DaemonHealth::AwaitingConnection);
    ctx.daemons = vec![daemon(site_id, DaemonHealth::Healthy), second.clone()];
    ctx.install_daemon_recorded = true;
    assert!(matches!(
        items(T::DaemonHealth, &ctx).as_slice(),
        [Issue::DaemonHealth {
            daemon_id,
            health: DaemonHealth::AwaitingConnection,
            ..
        }] if *daemon_id == second.id
    ));
}

/// The DaemonHealth Issue and the InstallDaemon step open the same dialog for the same daemon, each
/// over its own tab: the Issues tab is empty while the step is open. The ServerHealth Issue and the
/// InstallServer step for the same server lead to the same place.
#[test]
fn a_step_and_its_issue_share_a_fix_path() {
    use crate::server::issues::types::IssueFixTarget;
    use crate::server::setup::types::SetupItem;
    let site_id = ctx().sites[0].id;
    let pending = daemon(site_id, DaemonHealth::AwaitingConnection);
    let issue = Issue::DaemonHealth {
        daemon_id: pending.id,
        name: pending.name.clone(),
        site_id,
        health: pending.health,
        sunset: None,
    };
    let step = SetupItem::InstallDaemon {
        pending_daemon_id: Some(pending.id),
    };
    let IssueFixTarget::App(issue_path) = issue.fix_target(true) else {
        panic!("the Issue's fix opens in the app");
    };
    let step_path = step.fix_path(false);
    let (issue_dialog, issue_tab) = issue_path.split_once('#').unwrap();
    let (step_dialog, step_tab) = step_path.split_once('#').unwrap();
    assert_eq!(issue_dialog, step_dialog);
    assert_eq!((issue_tab, step_tab), ("issues", "setup"));

    let server_id = Uuid::new_v4();
    for health in ServerHealth::iter().filter(|h| h.is_before_first_run()) {
        let issue = Issue::ServerHealth {
            server_id,
            name: "scanopy-prod".to_string(),
            health,
            lockout_at: None,
        };
        let step = SetupItem::InstallServer {
            pending_server_id: Some(server_id),
        };
        assert_eq!(
            issue.fix_target(true),
            IssueFixTarget::App(step.fix_path(false)),
            "{health:?}"
        );
    }
}

#[test]
fn found_integrations_and_targetless_credentials_are_issues_while_listed() {
    let mut ctx = ctx();
    assert_eq!(count(T::UncoveredIntegration, &ctx), 0);
    assert_eq!(count(T::TargetlessCredential, &ctx), 0);
    ctx.uncovered_integrations = vec![UncoveredIntegration {
        integration: CredentialIntegration::Snmp,
        host_ids: vec![Uuid::new_v4()],
        site_ids: vec![ctx.sites[0].id],
    }];
    ctx.targetless_credentials = vec![TargetlessCredential {
        id: Uuid::new_v4(),
        name: "Core switch".to_string(),
        integration: CredentialIntegration::Snmp,
    }];
    assert_eq!(count(T::UncoveredIntegration, &ctx), 1);
    assert_eq!(count(T::TargetlessCredential, &ctx), 1);
}

/// Only once the org has connected a daemon, and then on every site with none, including after
/// the last daemon is deleted.
#[test]
fn a_site_without_a_daemon_is_an_issue_after_the_first_connection() {
    let mut ctx = ctx();
    ctx.install_daemon_recorded = false;
    let branch = site("Branch");
    ctx.sites.push(branch.clone());
    ctx.daemons = vec![daemon(ctx.sites[0].id, DaemonHealth::Healthy)];
    assert_eq!(count(T::SiteWithoutDaemon, &ctx), 0);

    ctx.install_daemon_recorded = true;
    assert!(matches!(
        items(T::SiteWithoutDaemon, &ctx).as_slice(),
        [Issue::SiteWithoutDaemon { site_id, .. }] if *site_id == branch.id
    ));

    ctx.daemons.clear();
    assert_eq!(count(T::SiteWithoutDaemon, &ctx), 2);
}

/// One Issue per daemon and code, carrying every warning of that code, the newest run that raised
/// it and every scan that did. A deleted daemon's runs raise nothing.
#[test]
fn run_warnings_group_by_daemon_and_code() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.daemons = vec![d.clone()];
    let (newer, older) = (Uuid::new_v4(), Uuid::new_v4());
    let (newer_scan, older_scan) = (Uuid::new_v4(), Uuid::new_v4());
    ctx.run_warnings = vec![
        DaemonRunWarnings {
            daemon_id: d.id,
            discovery_id: newer,
            scan_id: Some(newer_scan),
            warnings: vec![time_limit()],
        },
        DaemonRunWarnings {
            daemon_id: d.id,
            discovery_id: older,
            scan_id: Some(older_scan),
            warnings: vec![time_limit()],
        },
        DaemonRunWarnings {
            daemon_id: Uuid::new_v4(),
            discovery_id: Uuid::new_v4(),
            scan_id: None,
            warnings: vec![time_limit()],
        },
    ];
    let items = items(T::RunWarnings, &ctx);
    assert!(matches!(
        items.as_slice(),
        [Issue::RunWarnings { discovery_id, code: DiscoveryWarningCode::ScanTimeLimit, warnings, .. }]
            if *discovery_id == newer && warnings.len() == 2
    ));
    assert_eq!(items[0].cleared_by_scans(), [newer_scan, older_scan]);
}

/// A credential failure that a failed run and the completed run before it both report is listed
/// once, on the newer run. Other codes still carry one warning per run.
#[test]
fn a_credential_failure_reported_by_two_runs_is_listed_once() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.daemons = vec![d.clone()];
    let credential_id = Uuid::new_v4();
    let unreachable = DiscoveryWarning::CredentialUnreachable(attempt(credential_id, "10.0.0.5"));
    let failed_run = run(d.id, vec![unreachable.clone()]);
    let completed_run = run(d.id, vec![unreachable]);
    ctx.run_warnings = vec![failed_run.clone(), completed_run];

    assert!(matches!(
        items(T::RunWarnings, &ctx).as_slice(),
        [Issue::RunWarnings { discovery_id, warnings, .. }]
            if *discovery_id == failed_run.discovery_id && warnings.len() == 1
    ));
}

/// A credential withheld from a daemon too old for it clears once the daemon passes the gap.
#[test]
fn a_withheld_credential_clears_once_the_daemon_is_newer_than_the_gap() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.daemons = vec![d.clone()];
    ctx.run_warnings = vec![DaemonRunWarnings {
        daemon_id: d.id,
        discovery_id: Uuid::new_v4(),
        scan_id: None,
        warnings: vec![needs_newer_daemon(Version::new(0, 18, 0))],
    }];
    assert_eq!(count(T::RunWarnings, &ctx), 1);

    ctx.daemons[0].version = Some(Version::new(0, 18, 1));
    assert_eq!(count(T::RunWarnings, &ctx), 0);
}

/// Counts only what the user may review, one Issue per kind of row per site that has some.
#[test]
fn unconfirmed_rows_are_issues_per_site_the_user_can_write() {
    let mut ctx = ctx();
    assert_eq!(count(T::UnconfirmedHosts, &ctx), 0);
    let (hq, branch) = (ctx.sites[0].id, Uuid::new_v4());
    ctx.unconfirmed_hosts = vec![(hq, 3), (branch, 2)];
    ctx.unconfirmed_subnets = vec![(hq, 1)];
    let hosts: Vec<(Uuid, u64)> = items(T::UnconfirmedHosts, &ctx)
        .into_iter()
        .map(|item| match item {
            Issue::UnconfirmedHosts { site_id, count } => (site_id, count),
            other => panic!("unexpected Issue {other:?}"),
        })
        .collect();
    assert_eq!(hosts, [(hq, 3), (branch, 2)]);
    let read_only = without_write(ctx.clone(), Resource::Subnet);
    assert_eq!(count(T::UnconfirmedSubnets, &read_only), 0);
    assert_eq!(count(T::UnconfirmedHosts, &read_only), 2);
    // The sweep, with no user, passes every write check.
    let mut sweep = ctx;
    sweep.can_write = None;
    assert_eq!(count(T::UnconfirmedSubnets, &sweep), 1);
}

#[test]
fn a_deleted_credentials_warning_is_not_an_issue() {
    let DiscoveryWarning::CredentialNeedsNewerDaemon {
        integration,
        gap,
        last_unsupported_daemon_version,
        ..
    } = needs_newer_daemon(Version::new(0, 18, 0))
    else {
        unreachable!()
    };
    let orphaned = DiscoveryWarning::CredentialNeedsNewerDaemon {
        integration,
        credential_id: None,
        gap,
        last_unsupported_daemon_version,
        daemon_version: None,
    };
    assert!(is_issue_warning(&needs_newer_daemon(Version::new(
        0, 18, 0
    ))));
    assert!(!is_issue_warning(&orphaned));
    assert!(is_issue_warning(&time_limit()));
}

fn failed_run(daemon: &IssueDaemon, reason: DiscoveryTerminalReason) -> FailedScanRun {
    FailedScanRun {
        daemon_id: daemon.id,
        scan_id: Uuid::new_v4(),
        scan_name: "Office LAN".to_string(),
        run_id: Uuid::new_v4(),
        reason,
        error: None,
        previous_run_failed: false,
        scheduled: false,
        next_run_full: false,
    }
}

/// Scans whose runs ended the same way on one daemon are one Issue, naming each scan. Another
/// reason is its own Issue, and a deleted daemon's scans raise none.
#[test]
fn failed_scans_group_by_daemon_and_reason() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.daemons = vec![d.clone()];
    let gone = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.failed_scans = vec![
        failed_run(&d, DiscoveryTerminalReason::SessionSilent),
        failed_run(&d, DiscoveryTerminalReason::SessionSilent),
        failed_run(&d, DiscoveryTerminalReason::WatchdogTimeout),
        failed_run(&gone, DiscoveryTerminalReason::SessionSilent),
    ];
    let rows: Vec<(DiscoveryTerminalReason, usize)> = items(T::FailedScans, &ctx)
        .into_iter()
        .map(|item| match item {
            Issue::FailedScans { reason, scans, .. } => (reason, scans.len()),
            other => panic!("unexpected Issue {other:?}"),
        })
        .collect();
    assert_eq!(
        rows,
        [
            (DiscoveryTerminalReason::SessionSilent, 2),
            (DiscoveryTerminalReason::WatchdogTimeout, 1),
        ]
    );
}

/// A lost connection is the daemon's Issue while its health reports it. Once the daemon is
/// back, the scan that never finished is listed.
#[test]
fn a_lost_connection_is_one_row_owned_by_the_daemon_while_it_lasts() {
    for (reason, health) in itertools::iproduct!(
        [
            DiscoveryTerminalReason::DaemonUnreachable,
            DiscoveryTerminalReason::DaemonOffline,
            DiscoveryTerminalReason::StalledNoUpdates,
        ],
        [
            DaemonHealth::Unreachable,
            DaemonHealth::RestartNeeded,
            DaemonHealth::NotCheckingIn,
        ]
    ) {
        let mut ctx = ctx();
        let d = daemon(ctx.sites[0].id, health);
        ctx.daemons = vec![d.clone()];
        ctx.failed_scans = vec![failed_run(&d, reason)];
        assert_eq!(count(T::FailedScans, &ctx), 0, "{reason:?}");
        assert_eq!(count(T::DaemonHealth, &ctx), 1, "{reason:?}");

        ctx.daemons[0].health = DaemonHealth::Healthy;
        assert_eq!(
            count(T::FailedScans, &ctx),
            1,
            "{reason:?} after reconnecting"
        );
    }
    // A cause the connection doesn't explain is listed whatever the daemon's health.
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Unreachable);
    ctx.daemons = vec![d.clone()];
    ctx.failed_scans = vec![failed_run(&d, DiscoveryTerminalReason::WatchdogTimeout)];
    assert_eq!(count(T::FailedScans, &ctx), 1);
}

/// A one-off the next run usually gets past waits for a second failure, unless no schedule
/// will run the scan again.
#[test]
fn a_one_off_failure_waits_for_a_repeat_on_a_scheduled_scan() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    ctx.daemons = vec![d.clone()];
    let mut busy = failed_run(&d, DiscoveryTerminalReason::DaemonBusy);
    busy.scheduled = true;
    ctx.failed_scans = vec![busy];
    assert_eq!(count(T::FailedScans, &ctx), 0);

    ctx.failed_scans[0].previous_run_failed = true;
    assert_eq!(count(T::FailedScans, &ctx), 1);

    ctx.failed_scans[0].previous_run_failed = false;
    ctx.failed_scans[0].scheduled = false;
    assert_eq!(count(T::FailedScans, &ctx), 1);
}

/// A credential assigned to a daemon's host at `.155` (and loopback), with SNMP found on
/// `other_host_ids` elsewhere on the site.
fn on_daemon_host(
    d: &IssueDaemon,
    integration: CredentialIntegration,
    other_host_ids: Vec<Uuid>,
) -> DaemonHostCredential {
    DaemonHostCredential {
        id: Uuid::new_v4(),
        name: "Switches v3".to_string(),
        integration,
        daemon_id: d.id,
        daemon_host_id: Uuid::new_v4(),
        site_id: d.site_id,
        addresses: vec![
            "206.167.119.155".parse().unwrap(),
            "127.0.0.1".parse().unwrap(),
        ],
        other_host_ids,
    }
}

fn attempt(credential_id: Uuid, address: &str) -> CredentialAttempt {
    CredentialAttempt {
        address: address.parse().unwrap(),
        integration: CredentialQueryPayloadDiscriminants::Snmp,
        credential_id: Some(credential_id),
        detail: Some("port 161: no answer".to_string()),
    }
}

fn run(daemon_id: Uuid, warnings: Vec<DiscoveryWarning>) -> DaemonRunWarnings {
    DaemonRunWarnings {
        daemon_id,
        discovery_id: Uuid::new_v4(),
        scan_id: None,
        warnings,
    }
}

/// Nothing on the daemon's machine answered the credential the trial customer meant for his
/// switches: one Issue names it, carries the hosts that run SNMP, and the run's own "timed out"
/// Issue no longer repeats it.
#[test]
fn a_credential_nothing_answered_on_the_daemon_host_is_one_issue() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    let switch = Uuid::new_v4();
    let credential = on_daemon_host(&d, CredentialIntegration::Snmp, vec![switch]);
    ctx.daemons = vec![d.clone()];
    ctx.daemon_host_credentials = vec![credential.clone()];
    ctx.run_warnings = vec![run(
        d.id,
        vec![
            DiscoveryWarning::CredentialTimedOut(attempt(credential.id, "206.167.119.155")),
            DiscoveryWarning::CredentialTargetNotResponding {
                address: "127.0.0.1".parse().unwrap(),
                integration: CredentialQueryPayloadDiscriminants::Snmp,
                credential_id: Some(credential.id),
            },
        ],
    )];

    assert!(matches!(
        items(T::CredentialUnansweredOnDaemonHost, &ctx).as_slice(),
        [Issue::CredentialUnansweredOnDaemonHost { credential_id, host_ids, warnings, .. }]
            if *credential_id == credential.id && *host_ids == vec![switch] && warnings.len() == 2
    ));
    assert_eq!(count(T::RunWarnings, &ctx), 0);
}

/// A refusal means a device on that machine answered and the values are wrong, so it stays a
/// "credential refused" Issue: a daemon on a UniFi console with a mistyped password.
#[test]
fn a_refusal_on_the_daemon_host_stays_a_run_warning() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    let credential = on_daemon_host(&d, CredentialIntegration::UnifiController, vec![]);
    ctx.daemons = vec![d.clone()];
    ctx.daemon_host_credentials = vec![credential.clone()];
    ctx.run_warnings = vec![run(
        d.id,
        vec![DiscoveryWarning::CredentialRejected(attempt(
            credential.id,
            "206.167.119.155",
        ))],
    )];

    assert_eq!(count(T::CredentialUnansweredOnDaemonHost, &ctx), 0);
    assert_eq!(count(T::RunWarnings, &ctx), 1);
}

/// A no-answer at another host's address is that host's problem, and the run reports it as
/// before. A credential that answered everywhere raises nothing.
#[test]
fn only_a_no_answer_at_the_daemon_hosts_own_address_is_carried() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    let credential = on_daemon_host(&d, CredentialIntegration::Snmp, vec![]);
    ctx.daemons = vec![d.clone()];
    ctx.daemon_host_credentials = vec![credential.clone()];
    assert_eq!(count(T::CredentialUnansweredOnDaemonHost, &ctx), 0);

    ctx.run_warnings = vec![run(
        d.id,
        vec![DiscoveryWarning::CredentialTimedOut(attempt(
            credential.id,
            "10.0.0.20",
        ))],
    )];
    assert_eq!(count(T::CredentialUnansweredOnDaemonHost, &ctx), 0);
    assert_eq!(count(T::RunWarnings, &ctx), 1);
}

/// With no other host found running the service (an integration no scan finds without a
/// credential, such as gNMI), the Issue still says the daemon's machine did not answer, and
/// names no hosts to assign it to.
#[test]
fn an_integration_with_no_hosts_found_still_raises_the_issue() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    let credential = on_daemon_host(&d, CredentialIntegration::Gnmi, vec![]);
    ctx.daemons = vec![d.clone()];
    ctx.daemon_host_credentials = vec![credential.clone()];
    ctx.run_warnings = vec![run(
        d.id,
        vec![DiscoveryWarning::CredentialUnreachable(attempt(
            credential.id,
            "206.167.119.155",
        ))],
    )];
    assert!(matches!(
        items(T::CredentialUnansweredOnDaemonHost, &ctx).as_slice(),
        [Issue::CredentialUnansweredOnDaemonHost { host_ids, .. }] if host_ids.is_empty()
    ));
}

/// Loopback names a daemon's host only in that daemon's own runs.
#[test]
fn loopback_is_the_daemon_host_only_in_its_own_daemons_runs() {
    let mut ctx = ctx();
    let d = daemon(ctx.sites[0].id, DaemonHealth::Healthy);
    let credential = on_daemon_host(&d, CredentialIntegration::Snmp, vec![]);
    ctx.daemons = vec![d.clone()];
    ctx.daemon_host_credentials = vec![credential.clone()];
    ctx.run_warnings = vec![run(
        Uuid::new_v4(),
        vec![DiscoveryWarning::CredentialTimedOut(attempt(
            credential.id,
            "127.0.0.1",
        ))],
    )];
    assert_eq!(count(T::CredentialUnansweredOnDaemonHost, &ctx), 0);
}

// Account Issues

fn billing(plan_status: Option<PlanStatus>, can_pay: bool) -> BillingFacts {
    BillingFacts {
        cloud: true,
        stripe_managed: true,
        license_plan: false,
        plan_status,
        can_pay,
        trial_end: None,
        renews_at: Some(crate::server::shared::clock::now() + chrono::Duration::days(20)),
        pending_quote: false,
    }
}

fn account_types(ctx: &IssueContext) -> Vec<T> {
    T::iter()
        .filter(|t| t.issue_category() == IssueCategory::Account)
        .flat_map(|t| t.items(ctx))
        .map(|i| T::from(&i))
        .collect()
}

/// Exactly one card prompt shows: an active plan with no way to pay is missing a payment method,
/// a trial in its last 3 days is ending without one, quote out or not, and a past-due plan is past
/// due. A quote out on a live subscription, a card on file, a self-hosted server or a plan Stripe doesn't bill shows none.
#[test]
fn each_billing_state_raises_its_one_card_prompt() {
    let mut ctx = ctx();
    let now = ctx.now;

    ctx.billing = billing(Some(PlanStatus::Active), false);
    assert_eq!(account_types(&ctx), [T::MissingPaymentMethod]);

    ctx.billing = billing(Some(PlanStatus::PastDue), false);
    assert_eq!(account_types(&ctx), [T::BillingPastDue]);
    // Dunning needs attention with a card on file too.
    ctx.billing = billing(Some(PlanStatus::PastDue), true);
    assert_eq!(account_types(&ctx), [T::BillingPastDue]);

    let trial = |days: i64| BillingFacts {
        trial_end: Some(now + chrono::Duration::days(days) - chrono::Duration::hours(1)),
        ..billing(Some(PlanStatus::Trialing), false)
    };
    ctx.billing = trial(3);
    assert_eq!(account_types(&ctx), [T::TrialEndingWithoutPayment]);
    ctx.billing = trial(5);
    assert!(account_types(&ctx).is_empty());
    // A quote out stops the renewal prompt, but not the trial's: until it is accepted the trial
    // still ends without payment. Its Issue asks for the quote to be accepted, on Billing, where
    // the card dialog would not end the trial's loss for an org paying by invoice.
    ctx.billing = BillingFacts {
        pending_quote: true,
        ..trial(1)
    };
    assert_eq!(account_types(&ctx), [T::TrialEndingWithQuote]);
    assert_eq!(
        T::TrialEndingWithQuote.fix().action,
        IssueAction::OpenBilling
    );

    for quiet in [
        billing(Some(PlanStatus::Active), true),
        BillingFacts {
            pending_quote: true,
            ..billing(Some(PlanStatus::Active), false)
        },
        BillingFacts {
            cloud: false,
            ..billing(Some(PlanStatus::Active), false)
        },
        BillingFacts {
            stripe_managed: false,
            ..billing(Some(PlanStatus::Active), false)
        },
        billing(None, false),
    ] {
        ctx.billing = quiet;
        assert!(account_types(&ctx).is_empty(), "{:?}", ctx.billing);
    }
}

/// A license plan's trial without a card is reported from its first day, since the server locks
/// when it ends. A Cloud plan's trial 14 days from its end is not.
#[test]
fn a_license_trial_without_a_card_is_reported_for_its_whole_length() {
    let mut ctx = ctx();
    let cloud_trial = BillingFacts {
        trial_end: Some(ctx.now + chrono::Duration::days(14)),
        ..billing(Some(PlanStatus::Trialing), false)
    };
    ctx.billing = BillingFacts {
        license_plan: true,
        ..cloud_trial.clone()
    };
    assert_eq!(account_types(&ctx), [T::TrialEndingWithoutPayment]);
    ctx.billing = cloud_trial;
    assert!(account_types(&ctx).is_empty());
}

fn license_claims(now: DateTime<Utc>, intended_in: chrono::Duration) -> LicenseClaims {
    let intended = now + intended_in;
    LicenseClaims {
        sub: "scanopy-license".to_string(),
        iss: "scanopy".to_string(),
        iat: (now - chrono::Duration::days(300)).timestamp(),
        exp: (intended + chrono::Duration::days(7)).timestamp(),
        intended_exp: intended.timestamp(),
        org_id: None,
        plan: None,
        paid_through: None,
    }
}

fn licensed(status: LicenseStatus, instances: Option<InstanceUsage>) -> Option<LicenseFacts> {
    Some(LicenseFacts { status, instances })
}

/// A valid key 3 days from its expiry raises the license Issue, and so does one past it in its
/// grace period, both due at the lockout. One a month out raises nothing. A key over its server
/// count raises the limit unless it is invalid.
#[test]
fn license_states_raise_their_issues() {
    let mut ctx = ctx();
    let now = ctx.now;
    let valid = |days: i64| LicenseStatus::Valid(license_claims(now, chrono::Duration::days(days)));

    ctx.license = licensed(valid(3), None);
    assert_eq!(account_types(&ctx), [T::LicenseExpiring]);
    ctx.license = licensed(valid(-2), None);
    assert_eq!(account_types(&ctx), [T::LicenseExpiring]);
    assert!(matches!(
        items(T::LicenseExpiring, &ctx).as_slice(),
        [Issue::LicenseExpiring { expires_at, lockout_at }]
            if *expires_at < now && *lockout_at > now
    ));
    ctx.license = licensed(valid(30), None);
    assert!(account_types(&ctx).is_empty());

    let over = InstanceUsage {
        active: 3,
        limit: Some(2),
        non_production_active: 0,
        non_production_limit: None,
    };
    ctx.license = licensed(valid(30), Some(over));
    assert!(matches!(
        items(T::LicenseInstanceLimit, &ctx).as_slice(),
        [Issue::LicenseInstanceLimit {
            active: 3,
            limit: 2
        }]
    ));
    let non_production_over = InstanceUsage {
        active: 1,
        limit: Some(2),
        non_production_active: 4,
        non_production_limit: Some(1),
    };
    ctx.license = licensed(valid(30), Some(non_production_over));
    assert!(matches!(
        items(T::LicenseInstanceLimit, &ctx).as_slice(),
        [Issue::LicenseInstanceLimit {
            active: 4,
            limit: 1
        }]
    ));
    ctx.license = licensed(LicenseStatus::Invalid("rejected".into()), Some(over));
    assert!(account_types(&ctx).is_empty());
    ctx.license = None;
    assert!(account_types(&ctx).is_empty());
}

/// A license-plan org's server on Scanopy Cloud, created `age` ago, with `health`.
fn server(health: ServerHealth, age: chrono::Duration) -> IssueServer {
    IssueServer {
        id: Uuid::new_v4(),
        name: "Production server".to_string(),
        health,
        lockout_at: Some(crate::server::shared::clock::now() + chrono::Duration::days(5)),
        created_at: crate::server::shared::clock::now() - age,
    }
}

/// What Scanopy Cloud records of a license-plan org's servers, with nothing wrong.
fn cloud_license() -> CloudLicenseFacts {
    CloudLicenseFacts {
        servers: vec![server(ServerHealth::Healthy, chrono::Duration::days(30))],
        install_server_step_done: false,
        airgap_valid_through: None,
        bills_by_invoice: false,
    }
}

/// Before any server runs, the first server's install, failed install or unconfirmed state shows
/// on the InstallServer Setup step, so it raises no Issue, however long it has waited.
#[test]
fn the_first_server_before_its_first_run_raises_no_issue() {
    let mut ctx = ctx();
    for health in ServerHealth::iter().filter(|h| h.is_before_first_run()) {
        ctx.cloud_license = Some(CloudLicenseFacts {
            servers: vec![server(health, chrono::Duration::days(3))],
            ..cloud_license()
        });
        assert!(items(T::ServerHealth, &ctx).is_empty(), "{health:?}");
    }
}

/// Each server whose status needs action raises one Issue naming it, with its read-only date only
/// when it stopped checking in. A healthy or confirmed server raises nothing.
#[test]
fn a_cloud_license_server_raises_its_status_issue() {
    let mut ctx = ctx();
    let silent = server(ServerHealth::NotCheckingIn, chrono::Duration::days(30));
    let over = server(ServerHealth::OverLimit, chrono::Duration::days(30));
    ctx.cloud_license = Some(CloudLicenseFacts {
        servers: vec![
            silent.clone(),
            over.clone(),
            server(ServerHealth::Confirmed, chrono::Duration::days(30)),
        ],
        ..cloud_license()
    });
    let raised = items(T::ServerHealth, &ctx);
    assert!(matches!(
        raised.as_slice(),
        [
            Issue::ServerHealth { server_id: a, health: ServerHealth::NotCheckingIn, lockout_at: Some(_), .. },
            Issue::ServerHealth { server_id: b, health: ServerHealth::OverLimit, lockout_at: None, .. },
        ] if *a == silent.id && *b == over.id
    ));
    assert_eq!(raised[0].deadline(), silent.lockout_at);
    assert_eq!(
        raised[1].priority(),
        crate::server::issues::types::IssuePriority::Degraded
    );
    ctx.cloud_license = Some(cloud_license());
    assert!(account_types(&ctx).is_empty());
}

/// Once a server has run, another server set up in the form gets a day to finish installing
/// before it raises an Issue. A failed install raises one at once.
#[test]
fn a_later_unfinished_install_raises_its_issue_after_a_day() {
    let mut ctx = ctx();
    let fresh = |health| server(health, chrono::Duration::hours(1));
    let running = server(ServerHealth::Healthy, chrono::Duration::days(30));
    ctx.cloud_license = Some(CloudLicenseFacts {
        servers: vec![
            running.clone(),
            fresh(ServerHealth::AwaitingConnection),
            fresh(ServerHealth::Installing),
        ],
        ..cloud_license()
    });
    assert!(items(T::ServerHealth, &ctx).is_empty());

    let stalled = server(ServerHealth::Installing, chrono::Duration::hours(25));
    let failed = fresh(ServerHealth::InstallFailed);
    ctx.cloud_license = Some(CloudLicenseFacts {
        servers: vec![running, stalled.clone(), failed.clone()],
        ..cloud_license()
    });
    let raised: Vec<Uuid> = items(T::ServerHealth, &ctx)
        .iter()
        .filter_map(|issue| match issue {
            Issue::ServerHealth { server_id, .. } => Some(*server_id),
            _ => None,
        })
        .collect();
    assert_eq!(raised, vec![stalled.id, failed.id]);
}

/// An air-gapped key inside its 14-day expiry window raises its Issue; a renewed one doesn't.
#[test]
fn an_expiring_air_gapped_key_raises_its_issue_until_renewed() {
    let mut ctx = ctx();
    let valid_through = ctx.now + chrono::Duration::days(5);
    ctx.cloud_license = Some(CloudLicenseFacts {
        airgap_valid_through: Some(valid_through),
        ..cloud_license()
    });
    assert!(matches!(
        items(T::AirGappedKeyExpiring, &ctx).as_slice(),
        [Issue::AirGappedKeyExpiring { valid_through: at }] if *at == valid_through
    ));
    ctx.cloud_license = Some(cloud_license());
    assert!(account_types(&ctx).is_empty());
}

/// An org paying by invoice gets the renewal-invoice wording for its expiring air-gapped key:
/// its renewal invoice is sent on the key's end date, and its renewed key is ready that day.
#[test]
fn an_invoice_org_gets_the_renewal_invoice_issue_for_its_air_gapped_key() {
    let mut ctx = ctx();
    let valid_through = ctx.now + chrono::Duration::days(5);
    ctx.cloud_license = Some(CloudLicenseFacts {
        airgap_valid_through: Some(valid_through),
        bills_by_invoice: true,
        ..cloud_license()
    });
    assert_eq!(account_types(&ctx), [T::AirGappedRenewalInvoice]);
    assert_eq!(
        T::AirGappedRenewalInvoice.fix().action,
        IssueAction::DownloadLicenseKey
    );
    assert!(matches!(
        items(T::AirGappedRenewalInvoice, &ctx).as_slice(),
        [Issue::AirGappedRenewalInvoice { valid_through: at }] if *at == valid_through
    ));
}

#[test]
fn a_newer_release_is_an_upgrade_issue() {
    let mut ctx = ctx();
    assert_eq!(count(T::UpgradeAvailable, &ctx), 0);
    ctx.available_upgrade = Some(AvailableUpgrade {
        version: Version::new(99, 0, 0),
        release_notes_url: "https://scanopy.net/changelog/v99.0.0".to_string(),
    });
    assert_eq!(count(T::UpgradeAvailable, &ctx), 1);
}

// Server Issues

/// A self-hosted server set up the way the install guide recommends.
fn recommended_config() -> ServerConfig {
    ServerConfig {
        public_url: "https://scanopy.example.com".to_string(),
        public_url_configured: true,
        use_secure_session_cookies: true,
        database_url: "postgresql://postgres:s3cret@db:5432/scanopy".to_string(),
        client_ip_source: Some("RightmostXForwardedFor".to_string()),
        smtp_relay: Some("smtp.example.com".to_string()),
        smtp_password: Some("app-password".to_string()),
        ..ServerConfig::default()
    }
}

fn server_types(config: &ServerConfig, origin: &str, state: impl Fn(&mut ServerFacts)) -> Vec<T> {
    let now = crate::server::shared::clock::now();
    let mut facts = ServerFacts::read(ServerState {
        config,
        recorded: &ServerInstanceFacts {
            last_request_origin: Some((origin.to_string(), now)),
            forwarded_header_seen_at: Some(now),
            ..Default::default()
        },
        email_on: true,
        oidc_on: false,
        now,
    });
    state(&mut facts);
    let mut ctx = ctx();
    ctx.server = Some(facts);
    T::iter()
        .filter(|t| t.issue_category() == IssueCategory::Server)
        .flat_map(|t| t.items(&ctx))
        .map(|i| T::from(&i))
        .collect()
}

/// A server set up as the guide recommends raises nothing; each setting left as the compose
/// file's default, or a placeholder left in, raises its own Issue.
#[test]
fn each_unrecommended_server_setting_raises_its_issue() {
    let origin = "https://scanopy.example.com";
    let none = |_: &mut ServerFacts| {};
    assert!(server_types(&recommended_config(), origin, none).is_empty());

    let config = ServerConfig {
        smtp_password: Some(
            crate::server::license::install_artifacts::SMTP_PASSWORD_PLACEHOLDER.to_string(),
        ),
        ..recommended_config()
    };
    assert_eq!(
        server_types(&config, origin, none),
        [T::EmailDeliveryFailing]
    );
    let failed = |f: &mut ServerFacts| f.last_send_error = Some("535 authentication failed".into());
    assert_eq!(
        server_types(&recommended_config(), origin, failed),
        [T::EmailDeliveryFailing]
    );
    // No relay, no email to fail.
    let config = ServerConfig {
        smtp_relay: None,
        ..recommended_config()
    };
    assert!(server_types(&config, origin, failed).is_empty());

    let config = ServerConfig {
        database_url: "postgresql://postgres:password@db:5432/scanopy".to_string(),
        ..recommended_config()
    };
    assert_eq!(
        server_types(&config, origin, none),
        [T::DefaultDatabasePassword]
    );

    let config = ServerConfig {
        use_secure_session_cookies: false,
        ..recommended_config()
    };
    assert_eq!(
        server_types(&config, origin, none),
        [T::InsecureSessionCookies]
    );
    // Plain HTTP has nothing to mark secure.
    let config = ServerConfig {
        public_url: "http://10.0.0.5:60072".to_string(),
        use_secure_session_cookies: false,
        ..recommended_config()
    };
    assert!(server_types(&config, "http://10.0.0.5:60072", none).is_empty());

    let config = ServerConfig {
        client_ip_source: None,
        ..recommended_config()
    };
    assert_eq!(
        server_types(&config, origin, none),
        [T::ClientIpSourceNotSet]
    );
    let unseen = |f: &mut ServerFacts| f.forwarded_without_ip_source = false;
    assert!(server_types(&config, origin, unseen).is_empty());

    let config = ServerConfig {
        public_url: ServerConfig::default().public_url,
        public_url_configured: false,
        use_secure_session_cookies: false,
        ..recommended_config()
    };
    assert_eq!(server_types(&config, origin, none), [T::PublicUrlNotSet]);
}

/// A browser origin or a forwarding header last recorded more than 30 days ago raises nothing:
/// the operator may have fixed the proxy or moved the server since.
#[test]
fn request_facts_older_than_30_days_raise_nothing() {
    let now = crate::server::shared::clock::now();
    let config = ServerConfig {
        public_url: ServerConfig::default().public_url,
        public_url_configured: false,
        client_ip_source: None,
        ..recommended_config()
    };
    let types_recorded_at = |at| {
        let facts = ServerFacts::read(ServerState {
            config: &config,
            recorded: &ServerInstanceFacts {
                last_request_origin: Some(("https://scanopy.example.com".to_string(), at)),
                forwarded_header_seen_at: Some(at),
                ..Default::default()
            },
            email_on: true,
            oidc_on: false,
            now,
        });
        let mut ctx = ctx();
        ctx.server = Some(facts);
        T::iter()
            .filter(|t| t.issue_category() == IssueCategory::Server)
            .flat_map(|t| t.items(&ctx))
            .map(|i| T::from(&i))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        types_recorded_at(now - chrono::Duration::days(29)),
        [T::PublicUrlNotSet, T::ClientIpSourceNotSet]
    );
    assert!(types_recorded_at(now - chrono::Duration::days(31)).is_empty());
}

/// The demo org's Issue digest lists the Issues its Issues tab does, each under the name its row
/// shows and its priority's heading, in the tab's order: most urgent first, then by category. Its digest
/// once named a credential warning "Scan left data missing", the generic type's name, where the
/// tab named it "Credential target did not respond".
#[test]
fn the_demo_digest_lists_what_the_demo_issues_tab_does() {
    use crate::server::discovery::r#impl::types::RunType;
    use crate::server::discovery::service::{daemon_run_warnings, runs_for_setup};
    use crate::server::email::messages::{Email, IssueDigest, IssueLine};
    use crate::server::issues::{email::issue_line, service::IssueService};
    use crate::server::organizations::demo_data::DemoData;
    use crate::server::organizations::r#impl::base::UseCase;
    use crate::server::shared::types::metadata::HasId;
    use crate::server::shared::types::metadata::TypeMetadataProvider;

    let demo = DemoData::generate(Uuid::new_v4(), Uuid::new_v4(), UseCase::default());
    let mut ctx = ctx();
    ctx.sites = demo
        .sites
        .iter()
        .map(|s| IssueSite {
            id: s.id,
            name: s.base.name.clone(),
        })
        .collect();
    ctx.daemons = demo
        .daemons
        .iter()
        .map(|d| IssueDaemon {
            id: d.id,
            name: d.base.name.clone(),
            site_id: d.base.site_id,
            health: DaemonHealth::Healthy,
            version: None,
        })
        .collect();
    for daemon in &demo.daemons {
        // Newest first, as the service reads them.
        let mut runs: Vec<_> = demo
            .discoveries
            .iter()
            .filter(|d| {
                d.base.daemon_id == daemon.id
                    && matches!(d.base.run_type, RunType::Historical { .. })
            })
            .cloned()
            .collect();
        runs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        ctx.run_warnings
            .extend(daemon_run_warnings(daemon.id, runs_for_setup(runs)));
    }

    let entries = IssueService::list(&ctx);
    assert!(
        entries
            .iter()
            .any(|e| matches!(e.item, Issue::RunWarnings { .. })),
        "the demo raises run warning Issues"
    );
    let lines: Vec<IssueLine> = entries.iter().map(|e| issue_line(e, &ctx.sites)).collect();
    let html = IssueDigest {
        attention: &[],
        issues: &lines,
    }
    .body_html();
    let escaped = |text: &str| text.replace('&', "&amp;").replace('\'', "&#39;");

    // The tab's default order, with ties kept in list order.
    let mut ordered: Vec<&IssueEntry> = entries.iter().collect();
    ordered.sort_by_key(|e| {
        let position = |t: &str, all: Vec<String>| all.iter().position(|a| a == t);
        (
            position(
                e.item.priority().id(),
                IssuePriority::iter().map(|p| p.id().to_string()).collect(),
            ),
            position(
                e.item.issue_category().id(),
                IssueCategory::iter().map(|c| c.id().to_string()).collect(),
            ),
        )
    });
    let mut cursor = 0;
    for entry in ordered {
        let name = escaped(&entry.item.title());
        let found = html[cursor..]
            .find(&name)
            .unwrap_or_else(|| panic!("{name} missing or out of the tab's order"));
        let heading = format!("{} &middot;", entry.item.priority().name());
        let under = html
            .find(&heading)
            .expect("a heading for each listed priority");
        assert!(
            under < cursor + found,
            "{name} isn't under its {heading} heading"
        );
        cursor += found + name.len();
    }
    assert!(
        !html.contains(&escaped(T::RunWarnings.name())),
        "a run warning card fell back to its type's name"
    );
}

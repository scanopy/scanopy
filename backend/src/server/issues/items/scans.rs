//! The Issues built from a daemon's latest runs: the warnings they raised, and the scans whose
//! latest run didn't finish.

use super::*;

/// One item per daemon and code, from the newest run that raised it. `ctx.run_warnings` holds
/// completed runs and the credential warnings of failed runs since them. A daemon deleted since has
/// nothing to fix. A credential withheld from a daemon too old for it clears once the daemon is
/// upgraded past the gap, before the next run says so.
pub(super) fn run_warning_items(ctx: &IssueContext) -> Vec<Issue> {
    let mut items: Vec<Issue> = Vec::new();
    for run in &ctx.run_warnings {
        let Some(daemon) = ctx.daemons.iter().find(|d| d.id == run.daemon_id) else {
            continue;
        };
        for warning in &run.warnings {
            if let DiscoveryWarning::CredentialNeedsNewerDaemon {
                last_unsupported_daemon_version,
                ..
            } = warning
                && daemon
                    .version
                    .as_ref()
                    .is_some_and(|v| v > last_unsupported_daemon_version)
            {
                continue;
            }
            // Carried by the item that says the credential is on the daemon's own machine.
            if covered_by_daemon_host_item(ctx, daemon.id, warning) {
                continue;
            }
            let code = warning.code();
            let mut existing = items.iter_mut().find_map(|item| match item {
                Issue::RunWarnings {
                    daemon_id,
                    code: c,
                    warnings,
                    scan_ids,
                    ..
                } if *daemon_id == daemon.id && *c == code => Some((warnings, scan_ids)),
                _ => None,
            });
            if let Some((_, scan_ids)) = &mut existing
                && let Some(scan_id) = run.scan_id
                && !scan_ids.contains(&scan_id)
            {
                scan_ids.push(scan_id);
            }
            match existing {
                // A failed run and the completed run before it can report the same credential
                // failure. It is one fact about the credential, so it is listed once.
                Some((warnings, _)) if code.concerns_credential() && warnings.contains(warning) => {
                }
                Some((warnings, _)) => warnings.push(warning.clone()),
                None => items.push(Issue::RunWarnings {
                    daemon_id: daemon.id,
                    daemon_name: daemon.name.clone(),
                    site_id: daemon.site_id,
                    discovery_id: run.discovery_id,
                    scan_ids: run.scan_id.into_iter().collect(),
                    code,
                    warnings: vec![warning.clone()],
                }),
            }
        }
    }
    items
}

/// One item per daemon and reason, naming each scan whose latest run ended that way. A deleted
/// daemon's scans have nothing to fix.
///
/// Left out:
/// - A lost connection while the daemon's health still reports it. The DaemonHealth item owns
///   that cause and its fix, and no rerun can start until the connection is back. Once the daemon
///   reconnects, the scan, still not finished, is listed here with its own fix.
/// - A one-off the next run usually gets past ([`DiscoveryTerminalReason::clears_on_next_run`]),
///   until it happens twice in a row or no schedule will run the scan again.
pub(super) fn failed_scan_items(ctx: &IssueContext) -> Vec<Issue> {
    let mut items: Vec<Issue> = Vec::new();
    for run in &ctx.failed_scans {
        let Some(daemon) = ctx.daemons.iter().find(|d| d.id == run.daemon_id) else {
            continue;
        };
        if run.reason.is_lost_connection() && daemon.health.is_disconnected() {
            continue;
        }
        if run.reason.clears_on_next_run() && run.scheduled && !run.previous_run_failed {
            continue;
        }
        let scan = FailedScan {
            scan_id: run.scan_id,
            name: run.scan_name.clone(),
            run_id: run.run_id,
            error: run.error.clone(),
            next_run_full: run.next_run_full,
        };
        let existing = items.iter_mut().find_map(|item| match item {
            Issue::FailedScans {
                daemon_id,
                reason,
                scans,
                ..
            } if *daemon_id == daemon.id && *reason == run.reason => Some(scans),
            _ => None,
        });
        match existing {
            Some(scans) => scans.push(scan),
            None => items.push(Issue::FailedScans {
                daemon_id: daemon.id,
                daemon_name: daemon.name.clone(),
                site_id: daemon.site_id,
                reason: run.reason,
                scans: vec![scan],
            }),
        }
    }
    items
}

/// Whether a stored run warning still belongs on the Issues list: its code is an Issue, and a
/// credential warning still names its credential (one deleted since has nothing to fix).
pub fn is_issue_warning(warning: &DiscoveryWarning) -> bool {
    let code: DiscoveryWarningCode = warning.code();
    code.is_setup_issue() && (!code.concerns_credential() || warning.credential_id().is_some())
}

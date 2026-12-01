//! The Issue emails: one per org per sweep listing every Issue the sweep reported stuck, and the
//! weekly digest of the org's open Issues. Both go to the org's owner and the installer of each
//! daemon an Issue names, and only for Issue types that email ([`IssueDiscriminants::emails`]).
//! `EmailService::dispatch` drops a send to a user who turned off `issue_alerts`, and every send
//! to an org locked out of this app by a self-hosted plan.
//!
//! The sweep sends both itself, after it saves the keys it reported and the digest's date. The
//! per-key `IssueOperation::Stuck` events stay the record PostHog reads. No batch event carries the
//! email's list: its only consumer would be this email, and the sweep already holds the list.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use email_address::EmailAddress;
use semver::Version;
use uuid::Uuid;

use super::items::IssueSite;
use super::service::IssueService;
use super::types::{
    Issue, IssueActionDiscriminants, IssueDiscriminants, IssueEntry, IssueOperation,
};
use crate::server::{
    daemons::r#impl::{
        api::DaemonHealth,
        base::Daemon,
        version::{applicable_sunset, tags_log_lines_with_session},
    },
    email::{messages::IssueLine, service::EmailService},
    organizations::r#impl::base::Organization,
    shared::{services::traits::CrudService, types::metadata::TypeMetadataProvider},
    users::r#impl::base::User,
};

/// How long after one weekly digest the next is due.
const DIGEST_EVERY: chrono::Duration = chrono::Duration::days(7);

/// The Issues the weekly digest lists at `now`: every open one whose type emails, in list order,
/// when the last digest went out `DIGEST_EVERY` or longer ago, or none has. Empty when none is due,
/// and when nothing that emails is open, which sends no digest that week.
pub(crate) fn due_digest(
    entries: &[IssueEntry],
    sent_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Vec<&IssueEntry> {
    if sent_at.is_some_and(|at| now - at < DIGEST_EVERY) {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| entry.key.issue_type().emails())
        .collect()
}

/// The Issues `operations` reported stuck, which the sweep's Issue email lists, in list order.
pub(crate) fn stuck_issues<'a>(
    entries: &'a [IssueEntry],
    operations: &[IssueOperation],
) -> Vec<&'a IssueEntry> {
    entries
        .iter()
        .filter(|entry| entry.key.issue_type().emails())
        .filter(|entry| {
            operations
                .iter()
                .any(|op| matches!(op, IssueOperation::Stuck { key, .. } if *key == entry.key))
        })
        .collect()
}

/// Who an Issue email goes to: the owner, then each installer, each user once.
pub(crate) fn recipients(owner: Option<&User>, installers: &[User]) -> Vec<EmailAddress> {
    let mut seen: Vec<Uuid> = Vec::new();
    let mut addresses = Vec::new();
    for user in owner.into_iter().chain(installers) {
        if !seen.contains(&user.id) {
            seen.push(user.id);
            addresses.push(user.base.email.clone());
        }
    }
    addresses
}

/// `count` of `one`, with an s past one: "1 host", "12 hosts".
fn count_of(count: u64, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {one}s")
    }
}

/// What `issue` is about, by name: its daemon and site, its credential, its scans, its site.
pub(crate) fn about(issue: &Issue, sites: &[IssueSite]) -> String {
    let site_name = |site_id: &Uuid| {
        sites
            .iter()
            .find(|s| s.id == *site_id)
            .map(|s| s.name.as_str())
    };
    let on_site = |name: &str, site_id: &Uuid| match site_name(site_id) {
        Some(site) => format!("{name} on {site}"),
        None => name.to_string(),
    };
    match issue {
        Issue::DaemonHealth {
            name,
            site_id,
            health,
            ..
        } => format!("{} ({})", on_site(name, site_id), health.name()),
        Issue::UncoveredIntegration {
            integration,
            host_ids,
            ..
        } => format!(
            "{} on {}",
            integration.name(),
            count_of(host_ids.len() as u64, "host")
        ),
        Issue::TargetlessCredential {
            name, integration, ..
        }
        | Issue::CredentialUnansweredOnDaemonHost {
            name, integration, ..
        } => format!("{name} ({})", integration.name()),
        Issue::SiteWithoutDaemon { name, .. } => name.clone(),
        Issue::RunWarnings {
            daemon_name,
            site_id,
            code,
            ..
        } => {
            let daemon = on_site(daemon_name, site_id);
            // A name with a slot reads only once the UI fills it from the warning.
            match code.name() {
                name if name.contains('{') => daemon,
                name => format!("{daemon}: {name}"),
            }
        }
        Issue::FailedScans {
            daemon_name,
            reason,
            scans,
            ..
        } => {
            let names: Vec<&str> = scans.iter().map(|s| s.name.as_str()).collect();
            format!("{} on {daemon_name} ({})", names.join(", "), reason.name())
        }
        Issue::UnconfirmedHosts { site_id, count } => on_site(&count_of(*count, "host"), site_id),
        Issue::UnconfirmedSubnets { site_id, count } => {
            on_site(&count_of(*count, "subnet"), site_id)
        }
        // About the org or its server, which never email; the type's description says it.
        Issue::MissingPaymentMethod { .. }
        | Issue::TrialEndingWithoutPayment { .. }
        | Issue::BillingPastDue { .. }
        | Issue::LicenseExpiring { .. }
        | Issue::LicenseGrace { .. }
        | Issue::LicenseInstanceLimit { .. }
        | Issue::UpgradeAvailable { .. }
        | Issue::EmailDeliveryFailing { .. }
        | Issue::PublicUrlNotSet { .. }
        | Issue::DefaultDatabasePassword { .. }
        | Issue::InsecureSessionCookies { .. }
        | Issue::ClientIpSourceNotSet { .. } => {
            IssueDiscriminants::from(issue).description().to_string()
        }
    }
}

/// The fix button's label for `issue`, with its integration filled into the slot a label names.
fn action_label(issue: &Issue) -> String {
    let label = IssueActionDiscriminants::from(&issue.fix().action).name();
    match issue {
        Issue::UncoveredIntegration { integration, .. }
        | Issue::TargetlessCredential { integration, .. }
        | Issue::CredentialUnansweredOnDaemonHost { integration, .. } => {
            label.replace("{integration}", integration.name())
        }
        _ => label.to_string(),
    }
}

/// The fix sentence for `issue`, with the sunset date a Deprecated daemon faces.
fn fix_sentence(issue: &Issue, daemons: &HashMap<Uuid, Daemon>) -> String {
    let action = IssueActionDiscriminants::from(&issue.fix().action);
    let mut sentence = action.description().to_string();
    if let Issue::DaemonHealth {
        daemon_id,
        health: DaemonHealth::Deprecated,
        ..
    } = issue
        && let Some(daemon) = daemons.get(daemon_id)
        && let Some((_, sunset)) = applicable_sunset(daemon.base.version.as_ref())
    {
        sentence.push_str(&format!(
            " Its sunset date is {}.",
            sunset.format("%B %-d, %Y")
        ));
    }
    sentence
}

impl IssueService {
    /// Email `issues`, the ones this sweep reported stuck, to the org's owner and the installers
    /// of the daemons they name.
    pub async fn send_issue_alert(
        &self,
        org: &Organization,
        issues: &[&IssueEntry],
        sites: &[IssueSite],
        email: &EmailService,
    ) -> Result<()> {
        let (lines, to) = self.lines_and_recipients(org, issues, sites).await?;
        let mut failed = Vec::new();
        for address in to {
            if let Err(e) = email.send_issue_alert_email(address, &lines).await {
                failed.push(format!("{e:#}"));
            }
        }
        sends_failed(failed)
    }

    /// Email the weekly digest of `issues`, the org's open ones, to the same recipients.
    pub async fn send_issue_digest(
        &self,
        org: &Organization,
        issues: &[&IssueEntry],
        sites: &[IssueSite],
        email: &EmailService,
    ) -> Result<()> {
        let (lines, to) = self.lines_and_recipients(org, issues, sites).await?;
        let mut failed = Vec::new();
        for address in to {
            if let Err(e) = email.send_issue_digest_email(address, &lines).await {
                failed.push(format!("{e:#}"));
            }
        }
        sends_failed(failed)
    }

    /// Each Issue as the emails list it, and who they go to.
    async fn lines_and_recipients(
        &self,
        org: &Organization,
        issues: &[&IssueEntry],
        sites: &[IssueSite],
    ) -> Result<(Vec<IssueLine>, Vec<EmailAddress>)> {
        let mut daemons: HashMap<Uuid, Daemon> = HashMap::new();
        for daemon_id in issues.iter().filter_map(|entry| entry.item.daemon_id()) {
            if !daemons.contains_key(&daemon_id)
                && let Some(daemon) = self.daemon_service.get_by_id(&daemon_id).await?
            {
                daemons.insert(daemon_id, daemon);
            }
        }

        let mut owners = self.user_service.get_organization_owners(&org.id).await?;
        owners.sort_by_key(|u| u.created_at);
        let mut installers: Vec<User> = Vec::new();
        for daemon in daemons.values() {
            if !installers.iter().any(|u| u.id == daemon.base.user_id)
                && let Some(user) = self.user_service.get_by_id(&daemon.base.user_id).await?
                && user.base.organization_id == org.id
            {
                installers.push(user);
            }
        }

        let mut lines = Vec::with_capacity(issues.len());
        for entry in issues {
            let issue = &entry.item;
            let fix = issue.fix();
            lines.push(IssueLine {
                name: IssueDiscriminants::from(issue).name(),
                about: about(issue, sites),
                priority: issue.priority(),
                fix: fix_sentence(issue, &daemons),
                action: action_label(issue),
                docs_url: fix.docs_url,
                log_command: self.log_command(issue, &daemons).await?,
            });
        }
        Ok((lines, recipients(owners.first(), &installers)))
    }

    /// The command that prints a failed scan's log lines on its daemon's host, as the run view
    /// decides it: the reason must be one the daemon's logs explain, the newest failed run's daemon
    /// version must tag its lines with the session, and the daemon must have said which OS it
    /// runs on, which picks the command. `None` for every other Issue: the lines a daemon that
    /// stopped checking in writes carry no session to search for.
    async fn log_command(
        &self,
        issue: &Issue,
        daemons: &HashMap<Uuid, Daemon>,
    ) -> Result<Option<String>> {
        let Issue::FailedScans {
            daemon_id,
            reason,
            scans,
            ..
        } = issue
        else {
            return Ok(None);
        };
        let (Some(os), Some(newest)) = (
            daemons.get(daemon_id).and_then(|d| d.base.os),
            scans.first(),
        ) else {
            return Ok(None);
        };
        if !reason.explained_by_daemon_logs() {
            return Ok(None);
        }
        let Some(run) = self.discovery_service.get_by_id(&newest.run_id).await? else {
            return Ok(None);
        };
        Ok(run
            .base
            .run_type
            .historical_results()
            .filter(|results| {
                tags_log_lines_with_session(
                    results
                        .daemon_version
                        .as_deref()
                        .and_then(|v| Version::parse(v).ok())
                        .as_ref(),
                )
            })
            .map(|results| os.log_command(&results.session_id.to_string())))
    }
}

/// `Ok` when every send went out, else one error naming each failure. Every recipient is tried.
fn sends_failed(failed: Vec<String>) -> Result<()> {
    if failed.is_empty() {
        Ok(())
    } else {
        Err(anyhow::anyhow!(
            "{} Issue email sends failed: {}",
            failed.len(),
            failed.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        daemon::discovery::types::{base::DiscoveryTerminalReason, warnings::DiscoveryWarningCode},
        server::{
            billing::plans::get_enterprise_plan,
            credentials::r#impl::types::CredentialIntegration,
            issues::types::{FailedScan, IssueKey, IssuePriority},
        },
    };

    fn daemon_issue(health: DaemonHealth) -> IssueEntry {
        IssueEntry::new(Issue::DaemonHealth {
            daemon_id: Uuid::new_v4(),
            name: "edge-01".to_string(),
            site_id: Uuid::new_v4(),
            health,
        })
    }

    fn failed_scans() -> IssueEntry {
        IssueEntry::new(Issue::FailedScans {
            daemon_id: Uuid::new_v4(),
            daemon_name: "edge-02".to_string(),
            site_id: Uuid::new_v4(),
            reason: DiscoveryTerminalReason::SessionSilent,
            scans: vec![FailedScan {
                scan_id: Uuid::new_v4(),
                name: "Office LAN".to_string(),
                run_id: Uuid::new_v4(),
                error: None,
                next_run_full: false,
            }],
        })
    }

    fn run_warnings() -> IssueEntry {
        IssueEntry::new(Issue::RunWarnings {
            daemon_id: Uuid::new_v4(),
            daemon_name: "edge-03".to_string(),
            site_id: Uuid::new_v4(),
            discovery_id: Uuid::new_v4(),
            scan_id: None,
            code: DiscoveryWarningCode::ScanTimeLimit,
            warnings: Vec::new(),
        })
    }

    fn stuck(entry: &IssueEntry) -> IssueOperation {
        IssueOperation::Stuck {
            key: entry.key.clone(),
            priority: entry.item.priority(),
            hours_open: 0,
            plan: get_enterprise_plan(),
            trial_end: None,
            owner_email: None,
        }
    }

    fn user(email: &str) -> User {
        let mut user = crate::tests::user(&Uuid::new_v4());
        user.base.email = EmailAddress::new_unchecked(email);
        user
    }

    /// One sweep's email lists every Issue that sweep reported stuck, and nothing that only
    /// opened or was reported before.
    #[test]
    fn the_email_lists_every_issue_reported_stuck_in_the_sweep() {
        let entries = vec![
            daemon_issue(DaemonHealth::Unreachable),
            failed_scans(),
            run_warnings(),
        ];
        let operations = vec![
            stuck(&entries[0]),
            IssueOperation::Opened {
                key: entries[2].key.clone(),
                priority: IssuePriority::Degraded,
            },
            stuck(&entries[1]),
        ];
        let listed: Vec<&IssueKey> = stuck_issues(&entries, &operations)
            .iter()
            .map(|e| &e.key)
            .collect();
        assert_eq!(listed, [&entries[0].key, &entries[1].key]);
        assert!(stuck_issues(&entries, &[]).is_empty());
    }

    /// Account and Server Issues never reach either email, even reported stuck.
    #[test]
    fn account_and_server_issues_never_email() {
        let entries = vec![
            IssueEntry::new(Issue::BillingPastDue {}),
            IssueEntry::new(Issue::DefaultDatabasePassword {}),
            IssueEntry::new(Issue::LicenseInstanceLimit {
                active: 3,
                limit: 2,
            }),
        ];
        let operations: Vec<IssueOperation> = entries.iter().map(stuck).collect();
        let now = crate::server::shared::clock::now();
        assert!(stuck_issues(&entries, &operations).is_empty());
        assert!(due_digest(&entries, None, now).is_empty());

        let mut with_daemon = entries;
        with_daemon.push(daemon_issue(DaemonHealth::Outdated));
        let digest: Vec<IssueDiscriminants> = due_digest(&with_daemon, None, now)
            .iter()
            .map(|e| IssueDiscriminants::from(&e.item))
            .collect();
        assert_eq!(digest, [IssueDiscriminants::DaemonHealth]);
    }

    /// The digest goes out with none sent yet and once 7 days have passed since the last one, when
    /// an Issue is open, and not in a week with none open.
    #[test]
    fn the_digest_sends_weekly_with_open_issues() {
        let now = crate::server::shared::clock::now();
        let days_ago = |days| Some(now - chrono::Duration::days(days));
        let open = vec![daemon_issue(DaemonHealth::Outdated), run_warnings()];
        assert_eq!(due_digest(&open, None, now).len(), 2);
        assert!(due_digest(&open, days_ago(6), now).is_empty());
        assert_eq!(due_digest(&open, days_ago(7), now).len(), 2);
        assert!(due_digest(&[], days_ago(30), now).is_empty());
    }

    /// The owner comes first, an installer who isn't the owner follows, and a user named twice
    /// gets one email.
    #[test]
    fn recipients_are_the_owner_and_each_installer_once() {
        let owner = user("owner@example.test");
        let installer = user("installer@example.test");
        let to = recipients(
            Some(&owner),
            &[installer.clone(), owner.clone(), installer.clone()],
        );
        assert_eq!(to, [owner.base.email.clone(), installer.base.email.clone()]);
        assert_eq!(
            recipients(None, &[installer.clone()]),
            [installer.base.email]
        );
    }

    /// A fix label with an integration slot names the Issue's integration, and no Issue's label
    /// keeps a slot unfilled.
    #[test]
    fn a_create_credential_label_names_the_integration() {
        let integration = CredentialIntegration::Snmp;
        let uncovered = Issue::UncoveredIntegration {
            integration,
            host_ids: vec![Uuid::new_v4()],
            site_ids: vec![Uuid::new_v4()],
        };
        let label = action_label(&uncovered);
        assert!(label.contains(integration.name()), "{label}");
        for issue in [
            uncovered,
            daemon_issue(DaemonHealth::Unreachable).item,
            failed_scans().item,
            run_warnings().item,
        ] {
            assert!(!action_label(&issue).contains('{'), "{issue:?}");
        }
    }

    /// Each emailed Issue names what it is about from the gathered names, with its site.
    #[test]
    fn an_issue_names_its_daemon_and_site() {
        let entry = daemon_issue(DaemonHealth::Unreachable);
        let Issue::DaemonHealth { site_id, .. } = &entry.item else {
            unreachable!()
        };
        let sites = [IssueSite {
            id: *site_id,
            name: "Head office".to_string(),
        }];
        let daemon = about(&entry.item, &sites);
        assert!(daemon.contains("edge-01") && daemon.contains("Head office"));
        assert!(about(&failed_scans().item, &sites).contains("Office LAN"));
    }
}

//! The Issue emails: one per org per sweep listing every Issue the sweep reported stuck, and the
//! weekly digest of the org's open Issues. Both go to the org's owner and the installer of each
//! daemon an Issue names. The email lists the types that alert ([`IssueDiscriminants::alerts`]),
//! and the digest the types it carries ([`IssueDiscriminants::in_digest`]), billing Issues among
//! them. `EmailService::dispatch` drops an alert to a user who turned off `issue_alerts`, and a
//! digest to one who turned off `issue_digest`. An org on a self-hosted license plan gets the
//! digest on Scanopy Cloud too, for its billing Issues; it never gets an alert there, since none of
//! its Cloud Issues alert.
//!
//! Each Issue reads as on its row: what is wrong and the entities it names, with a link to its
//! fix on the Issues tab. What the fix takes is shown where it happens.
//!
//! The sweep sends both itself, after it saves the keys it reported and the digest's date. The
//! per-key `IssueOperation::Stuck` events stay the record PostHog reads. No batch event carries the
//! email's list: its only consumer would be this email, and the sweep already holds the list.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use email_address::EmailAddress;
use uuid::Uuid;

use super::items::IssueSite;
use super::service::IssueService;
use super::types::{
    Issue, IssueActionDiscriminants, IssueDiscriminants, IssueEntry, IssueOperation,
};
use crate::server::{
    daemons::r#impl::{api::DaemonHealth, base::Daemon, version::applicable_sunset},
    email::{
        messages::{IssueChip, IssueLine},
        service::EmailService,
    },
    organizations::r#impl::base::Organization,
    shared::{
        entities::EntityDiscriminants, services::traits::CrudService,
        types::metadata::TypeMetadataProvider,
    },
    users::r#impl::base::User,
};

/// How long after one weekly digest the next is due.
const DIGEST_EVERY: chrono::Duration = chrono::Duration::days(7);

/// The Issues the weekly digest lists at `now`: every open one whose type the digest carries, in
/// list order, when the last digest went out `DIGEST_EVERY` or longer ago, or none has. Empty when
/// none is due, and when none of those is open, which sends no digest that week.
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
        .filter(|entry| entry.key.issue_type().in_digest())
        .collect()
}

/// The Issues `operations` reported stuck, which the sweep's Issue email lists, in list order.
pub(crate) fn stuck_issues<'a>(
    entries: &'a [IssueEntry],
    operations: &[IssueOperation],
) -> Vec<&'a IssueEntry> {
    entries
        .iter()
        .filter(|entry| entry.key.issue_type().alerts())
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
        // About the org or its server: the type's description says it.
        Issue::MissingPaymentMethod { .. }
        | Issue::TrialEndingWithoutPayment { .. }
        | Issue::BillingPastDue { .. }
        | Issue::LicenseExpiring { .. }
        | Issue::LicenseGrace { .. }
        | Issue::LicenseInstanceLimit { .. }
        | Issue::LicenseServerSilent { .. }
        | Issue::AirGappedKeyExpiring { .. }
        | Issue::LicensedServerOutdated { .. }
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

/// Where `issue`'s fix button leads in an email: the payment dialog, or the Billing or License
/// settings, for the fixes the Issues tab makes there on Scanopy Cloud, the only server that sends
/// them; the guide, for a fix made on the org's own server; the Issues tab, whose row opens the
/// fix, for the rest.
fn action_link(issue: &Issue) -> &'static str {
    use crate::server::email::messages::links;
    match IssueActionDiscriminants::from(&issue.fix().action) {
        IssueActionDiscriminants::AddPaymentMethod => links::ADD_PAYMENT_METHOD,
        IssueActionDiscriminants::OpenBilling => links::SETTINGS_BILLING,
        IssueActionDiscriminants::RenewLicense
        | IssueActionDiscriminants::ManageLicenseServers
        | IssueActionDiscriminants::DownloadLicenseKey => links::SETTINGS_LICENSE,
        // A guide is the fix, for a server the email can't reach.
        IssueActionDiscriminants::TroubleshootLicenseCheckIn
        | IssueActionDiscriminants::UpgradeServer => {
            issue.fix().docs_url.unwrap_or(links::APP_ISSUES)
        }
        _ => links::APP_ISSUES,
    }
}

/// What is wrong, for `issue`: its daemon status's or its scans' terminal reason's description, or
/// its type's, with the sunset date a Deprecated daemon faces.
fn sentence(issue: &Issue, daemons: &HashMap<Uuid, Daemon>) -> String {
    match issue {
        Issue::DaemonHealth {
            daemon_id, health, ..
        } => {
            let mut sentence = health.description().to_string();
            if *health == DaemonHealth::Deprecated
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
        Issue::FailedScans { reason, .. } => reason.description().to_string(),
        Issue::LicenseServerSilent {
            last_check_in_at,
            server_version,
        } => {
            let running = server_version
                .as_deref()
                .map(|v| format!(", running v{v}"))
                .unwrap_or_default();
            format!(
                "{} The last check-in was {}{running}.",
                IssueDiscriminants::LicenseServerSilent.description(),
                last_check_in_at.format("%B %-d, %Y")
            )
        }
        Issue::AirGappedKeyExpiring { valid_through } => format!(
            "{} It ends {}.",
            IssueDiscriminants::AirGappedKeyExpiring.description(),
            valid_through.format("%B %-d, %Y")
        ),
        Issue::LicensedServerOutdated {
            server_version,
            version,
            ..
        } => format!("The server runs v{server_version}, and v{version} is out."),
        _ => IssueDiscriminants::from(issue).description().to_string(),
    }
}

/// The entities `issue` names, by name, each a chip in the email: its daemon, its scans, its
/// credential, its site.
pub(crate) fn chips(issue: &Issue, sites: &[IssueSite]) -> Vec<IssueChip> {
    let chip = |label: &str, entity, id| IssueChip {
        label: label.to_string(),
        entity,
        id,
    };
    let site = |site_id: &Uuid| {
        sites
            .iter()
            .find(|s| s.id == *site_id)
            .map(|s| chip(&s.name, EntityDiscriminants::Site, s.id))
    };
    match issue {
        Issue::DaemonHealth {
            daemon_id,
            name,
            site_id,
            ..
        } => std::iter::once(chip(name, EntityDiscriminants::Daemon, *daemon_id))
            .chain(site(site_id))
            .collect(),
        Issue::RunWarnings {
            daemon_id,
            daemon_name,
            site_id,
            ..
        } => std::iter::once(chip(daemon_name, EntityDiscriminants::Daemon, *daemon_id))
            .chain(site(site_id))
            .collect(),
        Issue::FailedScans {
            daemon_id,
            daemon_name,
            scans,
            ..
        } => scans
            .iter()
            .map(|s| chip(&s.name, EntityDiscriminants::Discovery, s.scan_id))
            .chain(std::iter::once(chip(
                daemon_name,
                EntityDiscriminants::Daemon,
                *daemon_id,
            )))
            .collect(),
        Issue::TargetlessCredential {
            credential_id,
            name,
            ..
        }
        | Issue::CredentialUnansweredOnDaemonHost {
            credential_id,
            name,
            ..
        } => vec![chip(name, EntityDiscriminants::Credential, *credential_id)],
        Issue::SiteWithoutDaemon { site_id, .. }
        | Issue::UnconfirmedHosts { site_id, .. }
        | Issue::UnconfirmedSubnets { site_id, .. } => site(site_id).into_iter().collect(),
        // The hosts it names carry no names here; the subject line says how many.
        Issue::UncoveredIntegration { .. }
        // About the org or its server, which no chip opens.
        | Issue::MissingPaymentMethod { .. }
        | Issue::TrialEndingWithoutPayment { .. }
        | Issue::BillingPastDue { .. }
        | Issue::LicenseExpiring { .. }
        | Issue::LicenseGrace { .. }
        | Issue::LicenseInstanceLimit { .. }
        | Issue::LicenseServerSilent { .. }
        | Issue::AirGappedKeyExpiring { .. }
        | Issue::LicensedServerOutdated { .. }
        | Issue::UpgradeAvailable { .. }
        | Issue::EmailDeliveryFailing { .. }
        | Issue::PublicUrlNotSet { .. }
        | Issue::DefaultDatabasePassword { .. }
        | Issue::InsecureSessionCookies { .. }
        | Issue::ClientIpSourceNotSet { .. } => Vec::new(),
    }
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

        let lines = issues
            .iter()
            .map(|entry| {
                let issue = &entry.item;
                IssueLine {
                    name: IssueDiscriminants::from(issue).name(),
                    about: about(issue, sites),
                    sentence: sentence(issue, &daemons),
                    priority: issue.priority(),
                    chips: chips(issue, sites),
                    action: action_label(issue),
                    link: action_link(issue),
                }
            })
            .collect();
        Ok((lines, recipients(owners.first(), &installers)))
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

    /// Of the Account and Server Issues, only the server limit reaches the Issue email, reported
    /// stuck. The digest lists it and the billing Issues, and leaves out the Server ones.
    #[test]
    fn the_server_limit_alerts_and_billing_issues_reach_the_digest_only() {
        let entries = vec![
            IssueEntry::new(Issue::BillingPastDue {}),
            IssueEntry::new(Issue::TrialEndingWithoutPayment {
                trial_end: crate::server::shared::clock::now(),
            }),
            IssueEntry::new(Issue::MissingPaymentMethod {}),
            IssueEntry::new(Issue::DefaultDatabasePassword {}),
            IssueEntry::new(Issue::LicenseInstanceLimit {
                active: 3,
                limit: 2,
            }),
        ];
        let operations: Vec<IssueOperation> = entries.iter().map(stuck).collect();
        let now = crate::server::shared::clock::now();
        let alerted: Vec<IssueDiscriminants> = stuck_issues(&entries, &operations)
            .iter()
            .map(|e| IssueDiscriminants::from(&e.item))
            .collect();
        assert_eq!(alerted, [IssueDiscriminants::LicenseInstanceLimit]);

        let mut with_daemon = entries;
        with_daemon.push(daemon_issue(DaemonHealth::Outdated));
        let digest: Vec<IssueDiscriminants> = due_digest(&with_daemon, None, now)
            .iter()
            .map(|e| IssueDiscriminants::from(&e.item))
            .collect();
        assert_eq!(
            digest,
            [
                IssueDiscriminants::BillingPastDue,
                IssueDiscriminants::TrialEndingWithoutPayment,
                IssueDiscriminants::MissingPaymentMethod,
                IssueDiscriminants::LicenseInstanceLimit,
                IssueDiscriminants::DaemonHealth,
            ]
        );
    }

    /// Every type the Issue email lists is also in the digest.
    #[test]
    fn every_alerting_type_is_in_the_digest() {
        use strum::IntoEnumIterator;
        for issue_type in IssueDiscriminants::iter() {
            assert!(
                !issue_type.alerts() || issue_type.in_digest(),
                "{issue_type:?}"
            );
        }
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

    /// An emailed Issue's chips name its entities, each of a type the app opens: a failed scan's
    /// scans and daemon, a daemon's daemon and site.
    #[test]
    fn an_issue_names_its_entities_as_chips() {
        let entry = daemon_issue(DaemonHealth::Unreachable);
        let Issue::DaemonHealth { site_id, .. } = &entry.item else {
            unreachable!()
        };
        let sites = [IssueSite {
            id: *site_id,
            name: "Head office".to_string(),
        }];
        let types = |issue: &Issue| -> Vec<EntityDiscriminants> {
            chips(issue, &sites).iter().map(|c| c.entity).collect()
        };
        assert_eq!(
            types(&entry.item),
            [EntityDiscriminants::Daemon, EntityDiscriminants::Site]
        );
        assert_eq!(
            types(&failed_scans().item),
            [EntityDiscriminants::Discovery, EntityDiscriminants::Daemon]
        );
    }
}

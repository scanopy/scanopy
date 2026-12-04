//! How the Issue emails list Issues: the alert, listing the Issues due one, and the weekly digest
//! of the org's open Issues. Both go to the org's owner and the installer of each daemon an Issue
//! names. The alert lists the types that alert ([`IssueDiscriminants::alerts`]); the digest lists
//! every Issue open, so a type that doesn't alert, such as a billing Issue whose live warning is a
//! Stripe or trial email, still reaches the digest. A self-hosted server's own Issues (license
//! dates and limit, upgrades, server settings) are listed too: the server reads the license from
//! memory, the release from the router's cache, and the request and email facts it records on its
//! `server_instance` row. Scanopy Cloud lists none of the server Issues. `EmailService` drops an
//! alert to a user who turned off `issue_alerts`, and a digest to one who turned off
//! `issue_digest`.
//!
//! While SMTP fails, the digest that would list EmailDeliveryFailing fails too, so that Issue shows
//! only on the Issues tab and the bell until a send goes out.
//!
//! Each Issue reads as on its row: what is wrong and the entities it names, with a link to its
//! fix on the Issues tab. What the fix takes is shown where it happens.
//!
//! The email dispatcher (`email::dispatch`) sends both, after its claim saves the keys an alert
//! reported and the digest's date. The per-key `IssueOperation::Stuck` events stay the record
//! PostHog reads.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::items::IssueSite;
use super::types::{Issue, IssueDiscriminants, IssueEntry, IssueFixTarget};
use crate::server::{
    email::messages::{InlineImage, IssueChip, IssueLine},
    shared::{
        entities::EntityDiscriminants,
        types::metadata::{EntityMetadataProvider, TypeMetadataProvider},
    },
};

/// How long after one weekly digest the next is due.
const DIGEST_EVERY: chrono::Duration = chrono::Duration::days(7);

/// Whether the weekly digest is due at `now`: none has gone out, or the last went out
/// `DIGEST_EVERY` or longer ago. It sends only in a week with an Issue open.
pub(crate) fn digest_due(sent_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    sent_at.is_none_or(|at| now - at >= DIGEST_EVERY)
}

/// Who an Issue email goes to: the owner, then each installer, each user once.
pub(crate) fn recipients(
    owner: Option<Uuid>,
    installers: impl IntoIterator<Item = Uuid>,
) -> Vec<Uuid> {
    let mut to: Vec<Uuid> = Vec::new();
    for user_id in owner.into_iter().chain(installers) {
        if !to.contains(&user_id) {
            to.push(user_id);
        }
    }
    to
}

/// `entry` as the Issue emails list it: the name, sentence, category, priority, fix label and fix
/// target its row in the Issues tab shows, from the same resolvers.
pub(crate) fn issue_line(entry: &IssueEntry, sites: &[IssueSite]) -> IssueLine {
    let issue = &entry.item;
    IssueLine {
        name: issue.title(),
        about: about(issue, sites),
        sentence: issue.sentence(),
        deadline: issue.deadline(),
        priority: issue.priority(),
        category: issue.issue_category(),
        chips: chips(issue, sites),
        action: issue.fix_label(),
        link: fix_link(&entry.fix_target),
        tile: {
            let issue_type = IssueDiscriminants::from(issue);
            InlineImage::tile(issue_type.icon(), issue_type.color())
        },
    }
}

/// The email link to `target`: an app path on this server, or the page outside it as it is.
pub(crate) fn fix_link(target: &IssueFixTarget) -> String {
    match target {
        IssueFixTarget::App(path) => crate::server::email::messages::links::app_path(path),
        IssueFixTarget::External(url) => url.clone(),
    }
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
/// `None` for an Issue about the org or its server, which its name already says.
pub(crate) fn about(issue: &Issue, sites: &[IssueSite]) -> Option<String> {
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
    let about = match issue {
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
        // About the org or its server, with no entity to name.
        Issue::MissingPaymentMethod { .. }
        | Issue::TrialEndingWithoutPayment { .. }
        | Issue::BillingPastDue { .. }
        | Issue::LicenseExpiring { .. }
        | Issue::LicenseInstanceLimit { .. }
        | Issue::LicenseServerSilent { .. }
        | Issue::AirGappedKeyExpiring { .. }
        | Issue::UpgradeAvailable { .. }
        | Issue::EmailDeliveryFailing { .. }
        | Issue::PublicUrlNotSet { .. }
        | Issue::DefaultDatabasePassword { .. }
        | Issue::InsecureSessionCookies { .. }
        | Issue::ClientIpSourceNotSet { .. } => return None,
    };
    Some(about)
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
        | Issue::LicenseInstanceLimit { .. }
        | Issue::LicenseServerSilent { .. }
        | Issue::AirGappedKeyExpiring { .. }
        | Issue::UpgradeAvailable { .. }
        | Issue::EmailDeliveryFailing { .. }
        | Issue::PublicUrlNotSet { .. }
        | Issue::DefaultDatabasePassword { .. }
        | Issue::InsecureSessionCookies { .. }
        | Issue::ClientIpSourceNotSet { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::daemons::r#impl::api::DaemonHealth;
    use crate::{
        daemon::discovery::types::{base::DiscoveryTerminalReason, warnings::DiscoveryWarningCode},
        server::{credentials::r#impl::types::CredentialIntegration, issues::types::FailedScan},
    };

    fn daemon_issue(health: DaemonHealth) -> IssueEntry {
        IssueEntry::new(
            Issue::DaemonHealth {
                daemon_id: Uuid::new_v4(),
                name: "edge-01".to_string(),
                site_id: Uuid::new_v4(),
                health,
                sunset: None,
            },
            true,
        )
    }

    fn failed_scans() -> IssueEntry {
        IssueEntry::new(
            Issue::FailedScans {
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
            },
            true,
        )
    }

    /// The digest is due with none sent yet and once 7 days have passed since the last one.
    #[test]
    fn the_digest_is_due_weekly() {
        let now = crate::server::shared::clock::now();
        let days_ago = |days| Some(now - chrono::Duration::days(days));
        assert!(digest_due(None, now));
        assert!(!digest_due(days_ago(6), now));
        assert!(digest_due(days_ago(7), now));
    }

    /// The owner comes first, an installer who isn't the owner follows, and a user named twice
    /// gets one email.
    #[test]
    fn recipients_are_the_owner_and_each_installer_once() {
        let (owner, installer) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(
            recipients(Some(owner), [installer, owner, installer]),
            [owner, installer]
        );
        assert_eq!(recipients(None, [installer]), [installer]);
    }

    /// A fix label with an integration slot names the Issue's integration.
    #[test]
    fn a_create_credential_label_names_the_integration() {
        let integration = CredentialIntegration::Snmp;
        let uncovered = Issue::UncoveredIntegration {
            integration,
            host_ids: vec![Uuid::new_v4()],
            site_ids: vec![Uuid::new_v4()],
        };
        let label = uncovered.fix_label();
        assert!(label.contains(integration.name()), "{label}");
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
        let daemon = about(&entry.item, &sites).unwrap();
        assert!(daemon.contains("edge-01") && daemon.contains("Head office"));
        assert!(
            about(&failed_scans().item, &sites)
                .unwrap()
                .contains("Office LAN")
        );
        assert_eq!(about(&Issue::BillingPastDue {}, &sites), None);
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

    /// What the Issues row reads to show `issue` beside its type's metadata: the served metadata
    /// of the value that drives it, picked by the same field the UI picks it by.
    fn served_overrides(issue: &Issue) -> serde_json::Map<String, serde_json::Value> {
        let served = match issue {
            Issue::DaemonHealth { health, .. } => health.metadata(),
            Issue::FailedScans { reason, .. } => reason.metadata(),
            Issue::RunWarnings { code, .. } => code.metadata(),
            Issue::UncoveredIntegration { .. } => {
                DiscoveryWarningCode::IntegrationWithoutCredential.metadata()
            }
            _ => serde_json::Value::Null,
        };
        served.as_object().cloned().unwrap_or_default()
    }

    /// Every sample of every Issue type (each daemon status, scan ending and warning code that
    /// raises one) renders in the email with the name, sentence, category, priority and fix label
    /// the served metadata gives its row, and links where the row's button leads. The demo digest's
    /// "Scan left data missing" was the email reading the type where the row read the code.
    #[test]
    fn every_issue_email_card_matches_the_metadata_its_row_reads() {
        use crate::server::issues::types::{IssueActionDiscriminants, IssueSentencePart, fill};
        use crate::server::shared::types::metadata::HasId;
        use strum::IntoEnumIterator;

        for issue_type in IssueDiscriminants::iter() {
            let samples = issue_type.sample_issues();
            assert!(!samples.is_empty(), "{issue_type:?} has no sample");
            let served_type = issue_type.metadata();
            for issue in samples {
                let entry = IssueEntry::new(issue, false);
                let issue = &entry.item;
                let line = issue_line(&entry, &[]);
                let served = served_overrides(issue);
                let text = |key: &str| served.get(key).and_then(|v| v.as_str());

                let name = text("issue_name").unwrap_or(issue_type.name());
                assert_eq!(line.name, fill(name, &issue.title_params()), "{issue:?}");

                if issue.sentence_parts().first() == Some(&IssueSentencePart::Main) {
                    let main = text("issue_sentence").unwrap_or(issue_type.description());
                    assert!(
                        line.sentence.starts_with(main),
                        "{issue:?}: {}",
                        line.sentence
                    );
                }

                let category = text("issue_category").unwrap_or(issue_type.category());
                assert_eq!(line.category.id(), category, "{issue:?}");

                let priority = served
                    .get("issue_priority")
                    .unwrap_or(&served_type["priority"]);
                assert_eq!(&serde_json::json!(line.priority), priority, "{issue:?}");

                let fix = served.get("issue_fix").unwrap_or(&served_type["fix"]);
                let action = IssueActionDiscriminants::iter()
                    .find(|a| serde_json::json!(a) == fix["action"]["type"])
                    .expect("a served fix names an action");
                let label = fill(action.name(), &issue.title_params());
                assert_eq!(line.action, label, "{issue:?}");

                assert_eq!(line.link, fix_link(&entry.fix_target), "{issue:?}");
                for shown in [&line.name, &line.sentence, &line.action] {
                    assert!(!shown.contains('{'), "{issue:?}: {shown}");
                }
            }
        }
    }

    /// Every warning code that raises an Issue has a sample warning that reads back as itself, and
    /// a sentence of its own for the Issue row.
    #[test]
    fn every_issue_code_has_a_sample_and_a_sentence() {
        use crate::server::issues::types::{IssueOverrides, sample_warning};
        use strum::IntoEnumIterator;

        let codes: Vec<DiscoveryWarningCode> = DiscoveryWarningCode::iter()
            .filter(|c| c.is_setup_issue())
            .collect();
        let unread: Vec<_> = codes
            .iter()
            .filter(|code| sample_warning(**code).code() != **code)
            .collect();
        assert!(unread.is_empty(), "no sample reads back as {unread:?}");
        let silent: Vec<_> = codes
            .iter()
            .filter(|code| code.issue_sentence().is_none())
            .collect();
        assert!(silent.is_empty(), "no Issue sentence for {silent:?}");
    }
}

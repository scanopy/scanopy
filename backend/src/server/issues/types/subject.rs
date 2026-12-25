//! The entities an Issue names, which the Issues row and the Issue emails both show as chips.

use std::collections::HashMap;

use super::*;
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::shared::entities::EntityDiscriminants;

/// An entity an Issue names, with what to call it.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
pub struct IssueSubject {
    pub entity: EntityDiscriminants,
    /// The entity's id.
    pub id: Uuid,
    /// The name the chip shows for the entity.
    pub label: String,
}

/// The names of the hosts and credentials Issues name, which the Issue itself doesn't carry.
pub type SubjectNames = HashMap<Uuid, String>;

impl Issue {
    /// The entities the Issue names, in order, each with the name the Issue carries for it.
    /// `None` for a host or credential, whose name [`Self::subjects`] reads from [`SubjectNames`].
    pub fn subject_refs(&self) -> Vec<(EntityDiscriminants, Uuid, Option<String>)> {
        use EntityDiscriminants as E;
        let named = |entity, id: &Uuid, name: &str| (entity, *id, Some(name.to_string()));
        let hosts = |ids: &[Uuid]| {
            ids.iter()
                .map(|id| (E::Host, *id, None))
                .collect::<Vec<_>>()
        };
        match self {
            Issue::DaemonHealth {
                daemon_id, name, ..
            } => vec![named(E::Daemon, daemon_id, name)],
            Issue::ServerHealth {
                server_id, name, ..
            } => vec![named(E::Server, server_id, name)],
            Issue::UncoveredIntegration { host_ids, .. } => hosts(host_ids),
            Issue::TargetlessCredential {
                credential_id,
                name,
                ..
            } => vec![named(E::Credential, credential_id, name)],
            Issue::CredentialUnansweredOnDaemonHost {
                credential_id,
                name,
                daemon_host_ids,
                ..
            } => std::iter::once(named(E::Credential, credential_id, name))
                .chain(hosts(daemon_host_ids))
                .collect(),
            Issue::SiteWithoutDaemon { site_id, name, .. } => vec![named(E::Site, site_id, name)],
            // The credentials and hosts the warnings are about. A scan-level warning names
            // neither, and then the subject is the daemon whose scan it was.
            Issue::RunWarnings {
                daemon_id,
                daemon_name,
                warnings,
                ..
            } => {
                let mut credentials: Vec<Uuid> = Vec::new();
                let mut host_ids: Vec<Uuid> = Vec::new();
                for warning in warnings {
                    if let Some(id) = warning.credential_id()
                        && !credentials.contains(&id)
                    {
                        credentials.push(id);
                    }
                    for id in warning_hosts(warning) {
                        if !host_ids.contains(&id) {
                            host_ids.push(id);
                        }
                    }
                }
                let subjects: Vec<_> = credentials
                    .iter()
                    .map(|id| (E::Credential, *id, None))
                    .chain(hosts(&host_ids))
                    .collect();
                if subjects.is_empty() {
                    vec![named(E::Daemon, daemon_id, daemon_name)]
                } else {
                    subjects
                }
            }
            Issue::FailedScans {
                daemon_id,
                daemon_name,
                scans,
                ..
            } => scans
                .iter()
                .map(|s| named(E::Discovery, &s.scan_id, &s.name))
                .chain(std::iter::once(named(E::Daemon, daemon_id, daemon_name)))
                .collect(),
            // A count of a site's records, or the org or its server, which no chip opens: the
            // sentence says what it is about.
            Issue::UnconfirmedHosts { .. }
            | Issue::UnconfirmedSubnets { .. }
            | Issue::MissingPaymentMethod { .. }
            | Issue::TrialEndingWithoutPayment { .. }
            | Issue::TrialEndingWithQuote { .. }
            | Issue::BillingPastDue { .. }
            | Issue::LicenseExpiring { .. }
            | Issue::LicenseInstanceLimit { .. }
            | Issue::AirGappedKeyExpiring { .. }
            | Issue::AirGappedRenewalInvoice { .. }
            | Issue::UpgradeAvailable { .. }
            | Issue::EmailDeliveryFailing { .. }
            | Issue::PublicUrlNotSet { .. }
            | Issue::DefaultDatabasePassword { .. }
            | Issue::InsecureSessionCookies { .. }
            | Issue::ClientIpSourceNotSet { .. } => Vec::new(),
        }
    }

    /// The entities the Issue names, named. A host or credential `names` doesn't hold, one
    /// deleted since the scan that named it, is left out.
    pub fn subjects(&self, names: &SubjectNames) -> Vec<IssueSubject> {
        self.subject_refs()
            .into_iter()
            .filter_map(|(entity, id, label)| {
                let label = label.or_else(|| names.get(&id).cloned())?;
                Some(IssueSubject { entity, id, label })
            })
            .collect()
    }
}

/// The hosts a warning is about: the device it concerns, then the records an ambiguous neighbor
/// matched, which its fix offers to merge.
fn warning_hosts(warning: &DiscoveryWarning) -> Vec<Uuid> {
    let candidates = match warning {
        DiscoveryWarning::LldpNeighbourAmbiguous(neighbour) => neighbour.candidate_host_ids.clone(),
        _ => Vec::new(),
    };
    warning.host_id().into_iter().chain(candidates).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::types::warnings::DiscoveryWarningCode;
    use crate::server::issues::types::sample_warning;

    fn run_warnings(code: DiscoveryWarningCode) -> (Issue, Uuid) {
        let daemon_id = Uuid::new_v4();
        let issue = Issue::RunWarnings {
            daemon_id,
            daemon_name: "edge-01".to_string(),
            site_id: Uuid::new_v4(),
            discovery_id: Uuid::new_v4(),
            scan_ids: Vec::new(),
            code,
            warnings: vec![sample_warning(code)],
        };
        (issue, daemon_id)
    }

    /// A credential warning names the credential it is about, as the row does, not the daemon
    /// whose scan raised it. The demo digest named the daemon and its site.
    #[test]
    fn a_credential_warning_names_its_credential() {
        let (issue, _) = run_warnings(DiscoveryWarningCode::CredentialTargetNotResponding);
        let credential_id = issue
            .subject_refs()
            .first()
            .map(|(_, id, _)| *id)
            .expect("names an entity");
        let names = SubjectNames::from([(credential_id, "SNMP core".to_string())]);
        let subjects = issue.subjects(&names);
        assert_eq!(subjects[0].entity, EntityDiscriminants::Credential);
        assert_eq!(subjects[0].label, "SNMP core");
        assert!(
            subjects
                .iter()
                .all(|s| s.entity != EntityDiscriminants::Daemon)
        );
    }

    /// A warning about the scan itself names no device, so the subject is the daemon.
    #[test]
    fn a_scan_warning_names_the_daemon() {
        let (issue, daemon_id) = run_warnings(DiscoveryWarningCode::ScanTimeLimit);
        let subjects = issue.subjects(&SubjectNames::new());
        assert_eq!(
            subjects,
            [IssueSubject {
                entity: EntityDiscriminants::Daemon,
                id: daemon_id,
                label: "edge-01".to_string(),
            }]
        );
    }

    /// A host deleted since the scan that named it has no name to show, so it is left out.
    #[test]
    fn an_unnamed_host_is_left_out() {
        let kept = Uuid::new_v4();
        let issue = Issue::UncoveredIntegration {
            integration: crate::server::credentials::r#impl::types::CredentialIntegration::Snmp,
            host_ids: vec![kept, Uuid::new_v4()],
            site_ids: vec![Uuid::new_v4()],
        };
        let names = SubjectNames::from([(kept, "core-switch".to_string())]);
        let ids: Vec<Uuid> = issue.subjects(&names).iter().map(|s| s.id).collect();
        assert_eq!(ids, [kept]);
    }
}

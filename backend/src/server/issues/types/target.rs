//! Where an Issue's fix happens: a path in the app, which the Issues row follows and the Issue
//! emails link to, or a page outside it.

use super::*;

/// Where an Issue's fix button leads.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", content = "url")]
pub enum IssueFixTarget {
    /// An app-relative path: the fragment names the tab, `modal` the dialog to open over it, and
    /// the rest its list or prefill params (`?modal=credential-editor&id=…#credentials`). The row
    /// follows it with `followAppPath`, and the email prefixes the server's address.
    #[schema(title = "App")]
    App(String),
    /// A page outside the app: a docs section, the license portal or the bug tracker.
    #[schema(title = "External")]
    External(String),
}

/// Where a daemon that isn't connecting is fixed: its troubleshooting dialog, over the tab that
/// asked. That is Issues for its DaemonHealth Issue and, for the org's first daemon, Setup, which
/// can name it before any Issue is open.
pub fn troubleshoot_daemon_path(daemon_id: Uuid, tab: &str) -> String {
    format!("?modal=daemon-troubleshoot&id={daemon_id}#{tab}")
}

/// Where a license-plan org's server is set up and its install read. Its ServerHealth Issue and,
/// for the org's first server, the InstallServer step both lead here.
pub fn server_setup_path(server_id: Uuid) -> String {
    format!("?modal=server-setup&id={server_id}#servers")
}

/// Where a self-hosted server's license fixes happen.
pub const LICENSE_PORTAL_URL: &str = "https://app.scanopy.net/?modal=settings&tab=billing";

impl Issue {
    /// Where this Issue's fix button leads. `cloud` says whether this server is Scanopy Cloud,
    /// where a license is managed under Settings; a self-hosted server's is managed on the portal.
    pub fn fix_target(&self, cloud: bool) -> IssueFixTarget {
        use IssueAction as A;
        use IssueFixTarget::{App, External};
        let fix = self.fix();
        let docs_page = || External(fix.docs_url.unwrap_or_default().to_string());
        let daemon = self.daemon_id();
        let tab_or =
            |tab: &str, path: Option<String>| App(path.unwrap_or_else(|| format!("#{tab}")));
        let credential = |tab: Option<&str>| {
            tab_or(
                "credentials",
                self.credential_id().map(|id| match tab {
                    Some(tab) => format!("?modal=credential-editor&id={id}&tab={tab}#credentials"),
                    None => format!("?modal=credential-editor&id={id}#credentials"),
                }),
            )
        };
        let scan_setting = |tab: &str| match self.scan_id() {
            Some(id) => App(format!(
                "?modal=discovery-editor&id={id}&tab={tab}#discovery-scans"
            )),
            None => self.run_target(),
        };
        let create_daemon = || App("?modal=create-daemon#daemons".to_string());
        match fix.action {
            A::OpenDaemon => tab_or(
                "daemons",
                daemon.map(|id| format!("?modal=daemon-editor&id={id}#daemons")),
            ),
            A::TroubleshootConnection => tab_or(
                "daemons",
                daemon.map(|id| troubleshoot_daemon_path(id, "issues")),
            ),
            A::TroubleshootLicenseCheckIn => App("?modal=server-troubleshoot#issues".to_string()),
            A::OpenServer => App(match self {
                Issue::ServerHealth { server_id, .. } => server_setup_path(*server_id),
                _ => "#servers".to_string(),
            }),
            A::UpgradeDaemon | A::UpgradeDaemonBeforeSunset => tab_or(
                "daemons",
                daemon.map(|id| format!("?modal=upgrade-daemon&id={id}#daemons")),
            ),
            A::WakeDaemon => tab_or(
                "discovery-scans",
                daemon.map(|id| format!("?daemon_ids={id}#discovery-scans")),
            ),
            A::InstallDaemonOnSite => match self {
                Self::SiteWithoutDaemon { site_id, .. } => {
                    App(format!("?modal=create-daemon&sites={site_id}#daemons"))
                }
                _ => create_daemon(),
            },
            A::InstallDaemonOnHypervisor
            | A::InstallDaemonOnBridge
            | A::InstallDaemonOnHost
            | A::InstallDaemonOnSubnet => create_daemon(),
            A::CreateCredential => match self {
                Self::UncoveredIntegration {
                    integration,
                    host_ids,
                    site_ids,
                } => App(format!(
                    "?modal=credential-editor&integration={}&{}#credentials",
                    integration.id(),
                    onto(*integration, host_ids, site_ids)
                )),
                _ => App("?modal=credential-editor#credentials".to_string()),
            },
            A::AssignCredentialTargets => credential(Some("assignments")),
            A::ReassignCredential => match self {
                Self::CredentialUnansweredOnDaemonHost {
                    credential_id,
                    integration,
                    daemon_host_ids,
                    host_ids,
                    site_ids,
                    ..
                } => {
                    let mut path =
                        format!("?modal=credential-editor&id={credential_id}&tab=assignments");
                    if !host_ids.is_empty() {
                        path.push_str(&format!(
                            "&integration={}&{}",
                            integration.id(),
                            onto(*integration, host_ids, site_ids)
                        ));
                    }
                    if !daemon_host_ids.is_empty() {
                        path.push_str(&format!("&unassignHosts={}", join(daemon_host_ids)));
                    }
                    App(format!("{path}#credentials"))
                }
                _ => credential(Some("assignments")),
            },
            A::RetryScan => match self {
                Self::FailedScans { scans, .. } => {
                    let ids: Vec<Uuid> = scans.iter().map(|s| s.scan_id).collect();
                    // The Issues tab starts the scans still failing as it reads the link.
                    App(format!("?retry_scans={}#issues", join(&ids)))
                }
                _ => App("#discovery-scans".to_string()),
            },
            A::RescheduleScan => scan_setting("schedule"),
            A::RaiseMaxDuration | A::LowerArpCutoff => scan_setting("performance"),
            A::AddSubnetToScan | A::NarrowScan | A::RemoveSubnetFromScan => scan_setting("targets"),
            A::ReviewUnconfirmedHosts => review_inferred("hosts", self.site_ids().first()),
            A::ReviewUnconfirmedSubnets => review_inferred("subnets", self.site_ids().first()),
            A::AddPaymentMethod => App("?modal=payment-method".to_string()),
            A::OpenBilling => App("?modal=settings&tab=billing".to_string()),
            A::ManageLicenseServers if cloud => App("#servers".to_string()),
            A::RenewLicense | A::ManageLicenseServers | A::DownloadLicenseKey => {
                if cloud {
                    App("?modal=settings&tab=billing".to_string())
                } else {
                    External(LICENSE_PORTAL_URL.to_string())
                }
            }
            A::UpgradeServer if cloud => App(match self {
                Issue::ServerHealth { server_id, .. } => {
                    format!("?modal=server-upgrade&id={server_id}#servers")
                }
                _ => "#servers".to_string(),
            }),
            A::UpgradeServer
            | A::SetServerEnv { .. }
            | A::RaiseFdLimit
            | A::OpenDaemonConfigGuide => docs_page(),
            A::ReportBug => self.report_bug_target(),
            A::TroubleshootDevice | A::OpenScanRun => self.run_target(),
            A::ResolveAssumedRange => self.resolve_target(),
            A::ResolveUnconfirmedHost => self.resolve_target(),
            A::MergeDuplicateHosts => self.merge_target(),
            A::ChangeCredentialTarget | A::CheckCredentialTarget => credential(Some("assignments")),
            A::CheckCredentialAddress
            | A::CheckCredentialPort
            | A::UpdateCredentialSecret
            | A::ReenterCredential
            | A::SetCredentialDaemonOs
            | A::ChooseSshLogin
            | A::CheckSnmpCredential => credential(Some("credential")),
            A::OpenCredential => credential(None),
            A::OpenConnectedPort => self.port_target(),
        }
    }

    /// The run that raised a run warning, on the History tab.
    fn run_target(&self) -> IssueFixTarget {
        match self {
            Self::RunWarnings { discovery_id, .. } => IssueFixTarget::App(format!(
                "?modal=discovery-history-detail&id={discovery_id}#discovery-history"
            )),
            Self::FailedScans { scans, .. } => match scans.first() {
                Some(scan) => IssueFixTarget::App(format!(
                    "?modal=discovery-history-detail&id={}#discovery-history",
                    scan.run_id
                )),
                None => IssueFixTarget::App("#discovery-history".to_string()),
            },
            _ => IssueFixTarget::App("#discovery-history".to_string()),
        }
    }

    /// The bug report dialog over the Issues tab, which shows the command for the run's daemon log
    /// before it opens the bug tracker. An Issue with no run opens the bug tracker directly.
    fn report_bug_target(&self) -> IssueFixTarget {
        let run_id = match self {
            Self::RunWarnings { discovery_id, .. } => Some(*discovery_id),
            Self::FailedScans { scans, .. } => scans.first().map(|s| s.run_id),
            _ => None,
        };
        match (self.daemon_id(), run_id) {
            (Some(daemon_id), Some(run_id)) => IssueFixTarget::App(format!(
                "?modal=report-bug&daemon={daemon_id}&run={run_id}#issues"
            )),
            _ => IssueFixTarget::External(docs::BUG_REPORT.to_string()),
        }
    }

    /// The switch port a connected-device warning names: the port itself, the switch's
    /// interfaces when it names several ports on one switch, else the Hosts list of the switches.
    fn port_target(&self) -> IssueFixTarget {
        let Self::RunWarnings { warnings, .. } = self else {
            return IssueFixTarget::App("#hosts".to_string());
        };
        let mut ports: Vec<(Uuid, Option<Uuid>)> = Vec::new();
        for warning in warnings {
            if let DiscoveryWarning::ConnectedDevicePortDown(w)
            | DiscoveryWarning::ConnectedDeviceNotLearned(w)
            | DiscoveryWarning::ConnectedDeviceDiscovered(w) = warning
                && let Some(host_id) = w.host_id
                && !ports.contains(&(host_id, w.interface_id))
            {
                ports.push((host_id, w.interface_id));
            }
        }
        let mut switches: Vec<Uuid> = Vec::new();
        for (host_id, _) in &ports {
            if !switches.contains(host_id) {
                switches.push(*host_id);
            }
        }
        match (ports.as_slice(), switches.as_slice()) {
            ([(host_id, Some(interface_id))], _) => IssueFixTarget::App(format!(
                "?modal=host-editor&id={host_id}&tab=interfaces&subEntityId={interface_id}#hosts"
            )),
            (_, [host_id]) => IssueFixTarget::App(format!(
                "?modal=host-editor&id={host_id}&tab=interfaces#hosts"
            )),
            (_, []) => IssueFixTarget::App("#hosts".to_string()),
            (_, many) => IssueFixTarget::App(format!(
                "?{}#hosts",
                many.iter()
                    .map(|id| format!("ids={id}"))
                    .collect::<Vec<_>>()
                    .join("&")
            )),
        }
    }

    /// The assumed ranges or unconfirmed hosts a run warning names: one resolves in its own dialog,
    /// and several are the list, where each is settled on its own.
    fn resolve_target(&self) -> IssueFixTarget {
        let mut ranges: Vec<Uuid> = Vec::new();
        let mut hosts: Vec<Uuid> = Vec::new();
        if let Self::RunWarnings { warnings, .. } = self {
            for warning in warnings {
                match warning {
                    DiscoveryWarning::ProvisionalSubnetInferred(w) => ranges.extend(w.subnet_id),
                    DiscoveryWarning::UnconfirmedHostInferred(w) => hosts.extend(w.host_id),
                    _ => {}
                }
            }
        }
        IssueFixTarget::App(match (ranges.as_slice(), hosts.as_slice()) {
            ([id], _) => format!("?modal=provisional-range&id={id}#subnets"),
            (_, [id]) => format!("?modal=unconfirmed-host&id={id}#hosts"),
            ([], _) => "#hosts".to_string(),
            _ => "#subnets".to_string(),
        })
    }

    /// The host records a neighbour's identifier matched: one group merges in its own dialog,
    /// keeping the oldest record, and several are the Hosts list filtered to them.
    fn merge_target(&self) -> IssueFixTarget {
        let mut groups: Vec<Vec<Uuid>> = Vec::new();
        if let Self::RunWarnings { warnings, .. } = self {
            for warning in warnings {
                if let DiscoveryWarning::LldpNeighbourAmbiguous(w) = warning
                    && w.candidate_host_ids.len() >= 2
                {
                    let mut sorted = w.candidate_host_ids.clone();
                    sorted.sort();
                    if !groups.iter().any(|g| {
                        let mut other = g.clone();
                        other.sort();
                        other == sorted
                    }) {
                        groups.push(w.candidate_host_ids.clone());
                    }
                }
            }
        }
        IssueFixTarget::App(match groups.as_slice() {
            [] => "#hosts".to_string(),
            [group] => format!(
                "?modal=host-merge&id={}&subEntityId={}#hosts",
                group[1], group[0]
            ),
            many => {
                let mut ids: Vec<Uuid> = Vec::new();
                for id in many.iter().flatten() {
                    if !ids.contains(id) {
                        ids.push(*id);
                    }
                }
                let ids: Vec<String> = ids.iter().map(|id| format!("ids={id}")).collect();
                format!("?{}#hosts", ids.join("&"))
            }
        })
    }

    /// The credential this Issue is about: its own, or a run warning's first.
    fn credential_id(&self) -> Option<Uuid> {
        match self {
            Self::TargetlessCredential { credential_id, .. }
            | Self::CredentialUnansweredOnDaemonHost { credential_id, .. } => Some(*credential_id),
            Self::RunWarnings { warnings, .. } => warnings.iter().find_map(|w| w.credential_id()),
            _ => None,
        }
    }

    /// The scan whose settings this Issue's fix changes: a run warning's scan, or the newest
    /// failed scan.
    fn scan_id(&self) -> Option<Uuid> {
        match self {
            Self::RunWarnings { scan_ids, .. } => scan_ids.first().copied(),
            Self::FailedScans { scans, .. } => scans.first().map(|s| s.scan_id),
            _ => None,
        }
    }

    /// The scans whose next finished run clears this Issue, once its cause is fixed. Empty when no
    /// scan is known to, as for a warning whose scan was deleted.
    pub fn cleared_by_scans(&self) -> Vec<Uuid> {
        match self {
            Self::RunWarnings { scan_ids, .. } => scan_ids.clone(),
            Self::FailedScans { scans, .. } => scans.iter().map(|s| s.scan_id).collect(),
            _ => Vec::new(),
        }
    }
}

fn join(ids: &[Uuid]) -> String {
    ids.iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// The create flow's assignment for a credential of `integration`: the sites, when its credentials
/// can apply to a whole site, else the hosts it was found on.
fn onto(integration: CredentialIntegration, host_ids: &[Uuid], site_ids: &[Uuid]) -> String {
    if integration.applies_to_sites() {
        format!("sites={}", join(site_ids))
    } else {
        format!("hosts={}", join(host_ids))
    }
}

/// A list filtered to the Inferred source on one site, which is exactly that site's unconfirmed
/// rows.
fn review_inferred(tab: &str, site_id: Option<&Uuid>) -> IssueFixTarget {
    IssueFixTarget::App(match site_id {
        Some(site_id) => format!("?sources=Inferred&site_ids={site_id}#{tab}"),
        None => format!("?sources=Inferred#{tab}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Issue that asks for a bug report opens the report dialog on the run that raised it,
    /// so the dialog can show the command for that run's daemon log.
    #[test]
    fn a_bug_report_target_carries_the_daemon_and_run() {
        let issues: Vec<Issue> = [
            IssueDiscriminants::FailedScans,
            IssueDiscriminants::RunWarnings,
        ]
        .into_iter()
        .flat_map(IssueDiscriminants::sample_issues)
        .filter(|issue| issue.fix().action == IssueAction::ReportBug)
        .collect();
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, Issue::FailedScans { .. }))
        );
        for issue in issues {
            let (daemon_id, run_id) = match &issue {
                Issue::FailedScans {
                    daemon_id, scans, ..
                } => (*daemon_id, scans[0].run_id),
                Issue::RunWarnings {
                    daemon_id,
                    discovery_id,
                    ..
                } => (*daemon_id, *discovery_id),
                other => panic!("unexpected Issue {other:?}"),
            };
            assert_eq!(
                issue.fix_target(true),
                IssueFixTarget::App(format!(
                    "?modal=report-bug&daemon={daemon_id}&run={run_id}#issues"
                )),
                "{issue:?}"
            );
        }
    }

    /// A FailedScans Issue whose scan list is empty has no run to report on, so it opens the bug
    /// tracker.
    #[test]
    fn a_bug_report_without_a_run_opens_the_bug_tracker() {
        let issue = Issue::FailedScans {
            daemon_id: Uuid::new_v4(),
            daemon_name: "edge-01".to_string(),
            site_id: Uuid::new_v4(),
            reason: DiscoveryTerminalReason::SessionStoppedResponding,
            scans: Vec::new(),
        };
        assert_eq!(
            issue.fix_target(true),
            IssueFixTarget::External(docs::BUG_REPORT.to_string())
        );
    }
}

//! An Issue's identity, its list entry, and the sweep's record of it.

use super::*;

/// One Issue's identity across sweeps and page loads.
#[derive(
    Serialize,
    Deserialize,
    ToSchema,
    Clone,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    EnumDiscriminants,
)]
#[strum_discriminants(derive(strum::VariantNames, strum::AsRefStr))]
#[serde(tag = "type")]
pub enum IssueKey {
    /// An Issue about one entity: a daemon's health, a credential, a site, an integration's hosts.
    #[schema(title = "Entity")]
    Entity {
        issue_type: IssueDiscriminants,
        /// The daemon, credential or site the Issue concerns.
        entity_id: Uuid,
    },
    /// An integration found on hosts with no credential of it. There is one per integration,
    /// whichever hosts it was found on.
    #[schema(title = "UncoveredIntegration")]
    UncoveredIntegration {
        /// The integration a credential would add.
        integration: CredentialIntegration,
    },
    /// One warning code from a daemon's latest runs.
    #[schema(title = "RunWarning")]
    RunWarning {
        /// The daemon whose latest runs raised the warning.
        daemon_id: Uuid,
        code: DiscoveryWarningCode,
    },
    /// A daemon's scans whose latest runs ended the same way short of finishing.
    #[schema(title = "FailedScans")]
    FailedScans {
        /// The daemon that ran the scans.
        daemon_id: Uuid,
        reason: DiscoveryTerminalReason,
    },
    /// An Issue about the org or its server as a whole, of which there is at most one per type:
    /// its billing, the server's license, a server setting.
    #[schema(title = "Org")]
    Org { issue_type: IssueDiscriminants },
}

impl IssueKey {
    /// The type of the Issue this key identifies.
    pub fn issue_type(&self) -> IssueDiscriminants {
        match self {
            Self::Entity { issue_type, .. } | Self::Org { issue_type } => *issue_type,
            Self::UncoveredIntegration { .. } => IssueDiscriminants::UncoveredIntegration,
            Self::RunWarning { .. } => IssueDiscriminants::RunWarnings,
            Self::FailedScans { .. } => IssueDiscriminants::FailedScans,
        }
    }
}

/// One Issues list row as the API serves it: the Issue, with its identity and its sites.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug)]
pub struct IssueEntry {
    /// The Issue's identity: the same Issue on the next load has the same key.
    pub key: IssueKey,
    /// The sites the Issue is about, which the list can be narrowed to. Empty for an Issue about
    /// the whole org, which shows whatever sites are picked.
    pub site_ids: Vec<Uuid>,
    /// The date something stops working unless the Issue is fixed. Set exactly for a Deadline
    /// Issue ([`Issue::deadline`]).
    pub deadline: Option<DateTime<Utc>>,
    /// Where the Issue's fix button leads, which the Issue emails link to as well
    /// ([`Issue::fix_target`]).
    pub fix_target: IssueFixTarget,
    /// The values of the `{named}` slots the Issue's name carries ([`Issue::title`]).
    pub title_params: IssueParams,
    /// What the Issue says, in order ([`Issue::sentence_parts`]). The row renders each part
    /// through its translated metadata; the email joins their English.
    pub sentence_parts: Vec<IssueSentencePart>,
    /// The entities the Issue names, which the row and the email show as chips
    /// ([`Issue::subjects`]).
    pub subjects: Vec<IssueSubject>,
    pub item: Issue,
}

impl IssueEntry {
    /// `item` as the list serves it. `cloud`: this server is Scanopy Cloud ([`Issue::fix_target`]).
    /// `names`: the hosts and credentials the Issue may name ([`Issue::subjects`]).
    pub fn new(item: Issue, cloud: bool, names: &SubjectNames) -> Self {
        Self {
            key: item.key(),
            site_ids: item.site_ids(),
            deadline: item.deadline(),
            fix_target: item.fix_target(cloud),
            title_params: item.title_params(),
            sentence_parts: item.sentence_parts(),
            subjects: item.subjects(names),
            item,
        }
    }
}

/// An Issue the sweep saw open, and since when.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct OpenIssue {
    pub key: IssueKey,
    pub open_since: DateTime<Utc>,
}

impl OpenIssue {
    /// Whether it alerts at `priority` once open this long: its type alerts and the priority's
    /// [`IssuePriority::stuck_after`] has passed.
    pub(crate) fn past_threshold(&self, priority: IssuePriority, now: DateTime<Utc>) -> bool {
        self.key.issue_type().alerts()
            && priority
                .stuck_after()
                .is_some_and(|stuck_after| now - self.open_since >= stuck_after)
    }
}

/// An Issue the sweep reported stuck. It stays on the reported list while open, so it is reported
/// once however long it stays open at that priority, and for that priority's
/// [`IssuePriority::reemail_after`] once it clears, so a reopen inside that window isn't
/// reported again. An open Issue that turns more urgent is reported again at its new priority.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReportedIssue {
    pub key: IssueKey,
    /// The priority it was last reported at.
    pub priority: IssuePriority,
    /// When the Issue last cleared. `None` while it is open.
    #[serde(default)]
    pub resolved_at: Option<DateTime<Utc>>,
    /// The window a Deadline Issue was last alerted in. `None` for any other priority, and for a
    /// Deadline Issue reported before windows were recorded, which [`Self::deadline_window`]
    /// reads as Approaching.
    #[serde(default)]
    pub deadline_window: Option<DeadlineWindow>,
}

impl ReportedIssue {
    /// The window a Deadline Issue was last alerted in. A row stored before windows were
    /// recorded was alerted on first sight, so it reads as Approaching: the 3-day alert is still
    /// due.
    pub fn deadline_window(&self) -> DeadlineWindow {
        self.deadline_window.unwrap_or(DeadlineWindow::Approaching)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row stored before windows were recorded has no `deadline_window`, still reads, and
    /// counts as Approaching.
    #[test]
    fn a_reported_row_without_a_window_reads_as_approaching() {
        let reported = ReportedIssue {
            key: IssueKey::Entity {
                issue_type: IssueDiscriminants::DaemonHealth,
                entity_id: Uuid::nil(),
            },
            priority: IssuePriority::Deadline,
            resolved_at: None,
            deadline_window: Some(DeadlineWindow::Imminent),
        };
        let mut stored = serde_json::to_value(&reported).unwrap();
        stored.as_object_mut().unwrap().remove("deadline_window");
        let read: ReportedIssue = serde_json::from_value(stored).unwrap();
        assert_eq!(read.deadline_window, None);
        assert_eq!(read.deadline_window(), DeadlineWindow::Approaching);
    }
}

//! The Issues the caller sees, counted, which the Bell, the landing tab and entity chips read.

use super::*;

/// The Issues the caller sees, counted by priority, with each one's key and the entities it names.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug)]
pub struct IssueSummary {
    /// The Issues the caller sees, on every site.
    pub count: u64,
    /// The count of each priority, most urgent first. Every priority is listed, a zero included.
    pub counts_by_priority: Vec<IssuePriorityCount>,
    /// The most urgent priority with an open Issue. `None` with no Issues.
    pub top_priority: Option<IssuePriority>,
    /// The sites those Issues are on, which the Issues list can be narrowed to.
    pub site_ids: Vec<Uuid>,
    /// Each Issue the caller sees.
    pub open: Vec<OpenIssueSummary>,
}

/// How many of the caller's Issues have one priority.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
pub struct IssuePriorityCount {
    pub priority: IssuePriority,
    /// How many open Issues the caller sees at this priority.
    pub count: u64,
}

/// One Issue as the summary lists it: enough to mark the entities it names.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug)]
pub struct OpenIssueSummary {
    pub key: IssueKey,
    pub issue_type: IssueDiscriminants,
    pub priority: IssuePriority,
    /// The entities whose page holds the Issue's fix ([`Issue::fix_entity_ids`]).
    pub fix_entity_ids: Vec<Uuid>,
    /// The date something stops working, for a Deadline Issue ([`Issue::deadline`]).
    pub deadline: Option<DateTime<Utc>>,
    /// The status of a DaemonHealth Issue, which names it ([`Issue::daemon_health`]).
    pub health: Option<DaemonHealth>,
}

impl IssueSummary {
    /// The summary of `entries`, already cut to what the caller may read.
    pub fn of(entries: &[IssueEntry]) -> Self {
        use strum::IntoEnumIterator;
        let open: Vec<OpenIssueSummary> = entries
            .iter()
            .map(|entry| OpenIssueSummary {
                key: entry.key.clone(),
                issue_type: IssueDiscriminants::from(&entry.item),
                priority: entry.item.priority(),
                fix_entity_ids: entry.item.fix_entity_ids(),
                deadline: entry.deadline,
                health: entry.item.daemon_health(),
            })
            .collect();
        let counts_by_priority: Vec<IssuePriorityCount> = IssuePriority::iter()
            .map(|priority| IssuePriorityCount {
                priority,
                count: open.iter().filter(|o| o.priority == priority).count() as u64,
            })
            .collect();
        let mut site_ids: Vec<Uuid> = Vec::new();
        for site_id in entries.iter().flat_map(|entry| &entry.site_ids) {
            if !site_ids.contains(site_id) {
                site_ids.push(*site_id);
            }
        }
        Self {
            count: open.len() as u64,
            top_priority: open.iter().map(|o| o.priority).min(),
            counts_by_priority,
            site_ids,
            open,
        }
    }
}

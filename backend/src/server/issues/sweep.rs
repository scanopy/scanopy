//! The hourly Issue sweep, over every org: reports each Issue when it opens and when it clears,
//! with how long it stayed open. An Issue open past its priority's [`IssuePriority::stuck_after`]
//! is due an alert ([`stuck`]), once per stay plus its priority's [`IssuePriority::reemail_after`]
//! cooldown. The email dispatcher (`email::dispatch`) claims the alert, which records it reported
//! and publishes Stuck, and sends it with the weekly digest when that is due too.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use email_address::EmailAddress;

use super::service::IssueService;
use super::types::{
    DeadlineWindow, IssueEntry, IssueKey, IssueOperation, IssuePriority, OpenIssue, ReportedIssue,
};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::types::base::{BillingPlan, PlanStatus},
    organizations::r#impl::base::{OrgNotifications, Organization},
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::UpdateReason,
        },
        services::traits::{CrudService, EventBusService},
        storage::filter::StorableFilter,
    },
};

impl IssueService {
    /// Sweep every org's Issues at `now`. Returns the events published. One org's failure is
    /// logged and the sweep moves on.
    pub async fn sweep_all(&self, now: DateTime<Utc>) -> Result<usize> {
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;
        let mut published = 0;
        for org in organizations {
            let organization_id = org.id;
            match self.sweep_org(org, now).await {
                Ok(count) => published += count,
                Err(e) => tracing::warn!(
                    organization_id = %organization_id,
                    error = %e,
                    "Issue sweep failed for an organization"
                ),
            }
        }
        Ok(published)
    }

    /// Every org is swept, on every plan. A license-plan org on Scanopy Cloud lists its billing
    /// Issues only ([`IssueService::gather`]), so its Cloud sweep records those, and its digest
    /// lists them; its own server sweeps the rest.
    async fn sweep_org(&self, org: Organization, now: DateTime<Utc>) -> Result<usize> {
        let ctx = self.gather(&org, None).await?;
        let listed = listed(&Self::list(&ctx));
        let Some(mut locked) = self.organization_service.lock_for_update(org.id).await? else {
            return Ok(0);
        };
        let before = locked.org.base.notifications.clone();
        let operations = sweep(&mut locked.org.base.notifications, &listed, now);
        if locked.org.base.notifications == before {
            locked.release().await?;
        } else {
            locked
                .save(
                    AuthenticatedEntity::System,
                    UpdateReason::OrganizationNotificationRecorded,
                )
                .await?;
        }

        let count = operations.len();
        for operation in operations {
            self.organization_service
                .event_bus()
                .publish(Event::new(
                    OrgScope {
                        organization_id: org.id,
                    },
                    operation,
                    AuthenticatedEntity::System,
                ))
                .await;
        }
        Ok(count)
    }
}

/// Each listed Issue's key, at its priority now.
pub(crate) fn listed(entries: &[IssueEntry]) -> BTreeMap<IssueKey, IssuePriority> {
    entries
        .iter()
        .map(|entry| (entry.key.clone(), entry.item.priority()))
        .collect()
}

/// Each listed Issue's date, for the ones that have one ([`IssueEntry::deadline`]).
pub(crate) fn deadlines(entries: &[IssueEntry]) -> BTreeMap<IssueKey, DateTime<Utc>> {
    entries
        .iter()
        .filter_map(|entry| Some((entry.key.clone(), entry.deadline?)))
        .collect()
}

/// The org's plan and trial, which Stuck reports carry.
pub(crate) struct Account {
    pub plan: BillingPlan,
    /// When the trial ends, on a trialing org.
    pub trial_end: Option<DateTime<Utc>>,
}

impl Account {
    pub(crate) fn of(org: &Organization) -> Self {
        Self {
            plan: org.base.plan,
            trial_end: match (org.base.plan_status, org.base.trial_end_date) {
                (Some(PlanStatus::Trialing), Some(trial_end)) => Some(trial_end),
                _ => None,
            },
        }
    }
}

/// An open Issue due an alert, at the priority it is reported at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StuckIssue {
    pub key: IssueKey,
    pub priority: IssuePriority,
    /// The window a Deadline Issue is alerted in. `None` for any other priority.
    pub window: Option<DeadlineWindow>,
    pub hours_open: u32,
}

impl StuckIssue {
    /// The Stuck report the alert's claim publishes.
    pub(crate) fn operation(
        &self,
        account: &Account,
        owner_email: Option<EmailAddress>,
    ) -> IssueOperation {
        IssueOperation::Stuck {
            key: self.key.clone(),
            priority: self.priority,
            hours_open: self.hours_open,
            plan: account.plan,
            trial_end: account.trial_end,
            owner_email,
        }
    }
}

/// What was last reported of `key`, if anything was.
fn reported<'a>(notifications: &'a OrgNotifications, key: &IssueKey) -> Option<&'a ReportedIssue> {
    notifications.issues_reported.iter().find(|r| r.key == *key)
}

/// The open keys due an alert at `now`: each open key past its priority's `stuck_after` and not
/// reported. A reported key whose priority is now more urgent than the one it was reported at is
/// due again once its new priority's `stuck_after` has passed since it opened; at the same or a
/// lower priority it isn't. A type that doesn't alert ([`IssueDiscriminants::alerts`]) is never
/// due. [`record_stuck`] records what an alert reported.
///
/// A Deadline Issue alerts by the [`DeadlineWindow`] its date in `deadlines` is in: never while
/// Distant, and again when its window is more urgent than the one it was last alerted in. One
/// with no date counts as Approaching.
///
/// [`IssueDiscriminants::alerts`]: super::types::IssueDiscriminants::alerts
pub(crate) fn stuck(
    notifications: &OrgNotifications,
    listed: &BTreeMap<IssueKey, IssuePriority>,
    deadlines: &BTreeMap<IssueKey, DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Vec<StuckIssue> {
    let mut due = Vec::new();
    for open in &notifications.issues_open {
        let Some(&priority) = listed.get(&open.key) else {
            continue;
        };
        if !open.past_threshold(priority, now) {
            continue;
        }
        let window = (priority == IssuePriority::Deadline).then(|| {
            deadlines
                .get(&open.key)
                .map_or(DeadlineWindow::Approaching, |deadline| {
                    DeadlineWindow::of(*deadline, now)
                })
        });
        if window == Some(DeadlineWindow::Distant) {
            continue;
        }
        let due_again = |reported: &ReportedIssue| {
            // More urgent than when it was reported: a daemon on standby that went unreachable.
            priority < reported.priority
                // A date that moved into a closer window since its last alert.
                || (priority == reported.priority
                    && window.is_some_and(|window| window < reported.deadline_window()))
        };
        if reported(notifications, &open.key).is_none_or(due_again) {
            due.push(StuckIssue {
                key: open.key.clone(),
                priority,
                window,
                hours_open: (now - open.open_since).num_hours().max(0) as u32,
            });
        }
    }
    due
}

/// Whether an open Issue can be due an alert at `now`, by the stored keys alone. `false` means
/// [`stuck`] finds none whatever priority each Issue has now, so its Issues needn't be read.
pub(crate) fn may_be_stuck(notifications: &OrgNotifications, now: DateTime<Utc>) -> bool {
    notifications.issues_open.iter().any(|open| {
        // The most urgent an Issue of the type gets.
        let priority = open.key.issue_type().priority();
        open.past_threshold(priority, now)
            && reported(notifications, &open.key).is_none_or(|reported| {
                reported.priority > priority || reported.priority == IssuePriority::Deadline
            })
    })
}

/// Record `stuck` as reported, each at its priority.
pub(crate) fn record_stuck(notifications: &mut OrgNotifications, stuck: &[StuckIssue]) {
    for issue in stuck {
        match notifications
            .issues_reported
            .iter_mut()
            .find(|r| r.key == issue.key)
        {
            Some(reported) => {
                reported.priority = issue.priority;
                reported.deadline_window = issue.window;
            }
            None => notifications.issues_reported.push(ReportedIssue {
                key: issue.key.clone(),
                priority: issue.priority,
                resolved_at: None,
                deadline_window: issue.window,
            }),
        }
    }
}

/// Advance `notifications` to the keys `listed` now, and return what to report:
/// - Resolved for each open key no longer listed, at its type's priority, since the Issue is no
///   longer listed to read it from. A reported key gets its `resolved_at`.
/// - Opened for each listed key not yet open. A reported key reopening is open again.
///
/// A reported key is dropped once it has been resolved for its reported priority's
/// `reemail_after`, so its next stay is due an alert again.
pub(crate) fn sweep(
    notifications: &mut OrgNotifications,
    listed: &BTreeMap<IssueKey, IssuePriority>,
    now: DateTime<Utc>,
) -> Vec<IssueOperation> {
    let hours_open = |open_since: DateTime<Utc>| (now - open_since).num_hours().max(0) as u32;
    let mut operations = Vec::new();

    let (still_open, cleared): (Vec<OpenIssue>, Vec<OpenIssue>) =
        std::mem::take(&mut *notifications.issues_open)
            .into_iter()
            .partition(|open| listed.contains_key(&open.key));
    for open in cleared {
        if let Some(reported) = notifications
            .issues_reported
            .iter_mut()
            .find(|r| r.key == open.key)
        {
            reported.resolved_at = Some(now);
        }
        operations.push(IssueOperation::Resolved {
            priority: open.key.issue_type().priority(),
            hours_open: hours_open(open.open_since),
            key: open.key,
        });
    }
    *notifications.issues_open = still_open;

    notifications.issues_reported.retain(|reported| {
        reported
            .resolved_at
            .is_none_or(|at| now - at < reported.priority.reemail_after())
    });

    for (key, priority) in listed {
        if !notifications.issues_open.iter().any(|o| &o.key == key) {
            notifications.issues_open.push(OpenIssue {
                key: key.clone(),
                open_since: now,
            });
            if let Some(reported) = notifications
                .issues_reported
                .iter_mut()
                .find(|r| &r.key == key)
            {
                reported.resolved_at = None;
            }
            operations.push(IssueOperation::Opened {
                key: key.clone(),
                priority: *priority,
            });
        }
    }
    operations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        daemon::discovery::types::{base::DiscoveryTerminalReason, warnings::DiscoveryWarningCode},
        server::{
            billing::plans::get_enterprise_plan,
            daemons::r#impl::api::DaemonHealth,
            issues::types::{Issue, IssueDiscriminants, IssueOperationDiscriminants},
        },
    };
    use chrono::Duration;
    use strum::{IntoDiscriminant, IntoEnumIterator};
    use uuid::Uuid;

    use IssueOperationDiscriminants::{Opened, Resolved, Stuck};

    /// [`may_be_stuck`] reads the type's priority, so an Issue that came due earlier than its type
    /// would be missed.
    #[test]
    fn no_issue_is_more_urgent_than_its_type() {
        for item_type in IssueDiscriminants::iter().filter(|t| t.alerts()) {
            for issue in item_type.sample_issues() {
                let (own, of_type) = (issue.priority(), item_type.priority());
                assert!(own >= of_type, "{issue:?}");
                let waits =
                    |priority: IssuePriority| priority.stuck_after().unwrap_or(Duration::MAX);
                assert!(waits(own) >= waits(of_type), "{issue:?}");
            }
        }
    }

    /// A key of each priority's type-level cooldown: FailedScans (Critical), RunWarnings
    /// (Degraded), TargetlessCredential (Improvement).
    fn failed_scans() -> IssueKey {
        IssueKey::FailedScans {
            daemon_id: Uuid::nil(),
            reason: DiscoveryTerminalReason::SessionSilent,
        }
    }

    fn run_warning() -> IssueKey {
        IssueKey::RunWarning {
            daemon_id: Uuid::nil(),
            code: DiscoveryWarningCode::ScanTimeLimit,
        }
    }

    fn targetless() -> IssueKey {
        IssueKey::Entity {
            issue_type: IssueDiscriminants::TargetlessCredential,
            entity_id: Uuid::nil(),
        }
    }

    fn daemon(entity_id: Uuid) -> IssueKey {
        IssueKey::Entity {
            issue_type: IssueDiscriminants::DaemonHealth,
            entity_id,
        }
    }

    /// Runs the sweep against one org's bookkeeping, starting at `start`.
    struct Org {
        notifications: OrgNotifications,
        start: DateTime<Utc>,
        trialing: bool,
    }

    impl Org {
        fn new() -> Self {
            Self {
                notifications: OrgNotifications::default(),
                start: crate::server::shared::clock::now(),
                trialing: false,
            }
        }

        /// The operations the sweep `hours` after the start reports, with `listed` open at the
        /// priority of each key's type.
        fn at(&mut self, hours: i64, listed: &[IssueKey]) -> Vec<IssueOperationDiscriminants> {
            let listed: Vec<(IssueKey, IssuePriority)> = listed
                .iter()
                .map(|k| (k.clone(), k.issue_type().priority()))
                .collect();
            self.at_priority(hours, &listed)
        }

        fn at_priority(
            &mut self,
            hours: i64,
            listed: &[(IssueKey, IssuePriority)],
        ) -> Vec<IssueOperationDiscriminants> {
            self.sweep_at(hours, listed)
                .iter()
                .map(|op| op.discriminant())
                .collect()
        }

        /// The sweep's operations, then a Stuck for each key due an alert, which the alert's claim
        /// records and publishes.
        fn sweep_at(
            &mut self,
            hours: i64,
            listed: &[(IssueKey, IssuePriority)],
        ) -> Vec<IssueOperation> {
            let now = self.start + Duration::hours(hours);
            let account = Account {
                plan: get_enterprise_plan(),
                trial_end: self.trialing.then(|| now + Duration::days(10)),
            };
            let listed = listed.iter().cloned().collect();
            let mut operations = sweep(&mut self.notifications, &listed, now);
            let due = stuck(&self.notifications, &listed, &BTreeMap::new(), now);
            assert!(due.is_empty() || may_be_stuck(&self.notifications, now));
            record_stuck(&mut self.notifications, &due);
            operations.extend(due.iter().map(|issue| issue.operation(&account, None)));
            operations
        }
    }

    /// A Critical or Deadline Issue is reported stuck on the sweep that first sees it, a Degraded one
    /// a day after it opened, and an Improvement never.
    #[test]
    fn each_priority_is_reported_stuck_at_its_threshold() {
        let mut org = Org::new();
        assert_eq!(org.at(0, &[failed_scans()]), [Opened, Stuck]);

        let mut org = Org::new();
        let sunset = [(daemon(Uuid::new_v4()), IssuePriority::Deadline)];
        assert_eq!(org.at_priority(0, &sunset), [Opened, Stuck]);

        let mut org = Org::new();
        assert_eq!(org.at(0, &[run_warning()]), [Opened]);
        assert!(org.at(23, &[run_warning()]).is_empty());
        assert_eq!(org.at(24, &[run_warning()]), [Stuck]);

        let mut org = Org::new();
        assert_eq!(org.at(0, &[targetless()]), [Opened]);
        assert!(org.at(24 * 30, &[targetless()]).is_empty());
        assert!(org.notifications.issues_reported.is_empty());
    }

    /// A daemon has one health Issue whatever its status, so a parked daemon that turns from Not
    /// checking in or Standby to Restart needed opens no Issue and sends no second alert.
    #[test]
    fn a_daemon_that_turns_restart_needed_keeps_its_issue_and_alert() {
        let daemon_id = Uuid::new_v4();
        let issue = |health: DaemonHealth| {
            let issue = Issue::DaemonHealth {
                daemon_id,
                name: "parked".to_string(),
                site_id: Uuid::nil(),
                health,
                sunset: None,
            };
            (issue.key(), issue.priority())
        };
        for before in [DaemonHealth::NotCheckingIn, DaemonHealth::Standby] {
            let mut org = Org::new();
            org.at_priority(0, &[issue(before)]);
            org.at_priority(24, &[issue(before)]);
            assert_eq!(org.notifications.issues_reported.len(), 1, "{before:?}");
            for hours in [25, 24 * 30] {
                let reports = org.at_priority(hours, &[issue(DaemonHealth::RestartNeeded)]);
                assert!(
                    reports.is_empty(),
                    "{before:?} after {hours} h: {reports:?}"
                );
            }
        }
    }

    /// An Issue stays due an alert until a claim records it: a pass that deferred the alert finds
    /// it due on the next one.
    #[test]
    fn an_unclaimed_alert_stays_due() {
        let mut org = Org::new();
        let listed: BTreeMap<IssueKey, IssuePriority> =
            [(failed_scans(), IssuePriority::Critical)].into();
        sweep(&mut org.notifications, &listed, org.start);
        let first = stuck(&org.notifications, &listed, &BTreeMap::new(), org.start);
        let later = org.start + Duration::hours(1);
        assert_eq!(
            stuck(&org.notifications, &listed, &BTreeMap::new(), later).len(),
            1
        );
        record_stuck(&mut org.notifications, &first);
        assert!(stuck(&org.notifications, &listed, &BTreeMap::new(), later).is_empty());
    }

    /// An Issue that stays open is reported once however long it stays.
    #[test]
    fn a_stuck_issue_is_reported_once_while_it_stays_open() {
        let mut org = Org::new();
        org.at(0, &[failed_scans()]);
        assert!(org.at(1, &[failed_scans()]).is_empty());
        assert!(org.at(24 * 10, &[failed_scans()]).is_empty());
    }

    /// Stuck fires on every org, carrying the trial end only on a trial.
    #[test]
    fn stuck_fires_off_a_trial_with_no_trial_end() {
        for trialing in [false, true] {
            let mut org = Org::new();
            org.trialing = trialing;
            let operations = org.sweep_at(0, &[(failed_scans(), IssuePriority::Critical)]);
            assert!(matches!(
                operations.as_slice(),
                [IssueOperation::Opened { .. }, IssueOperation::Stuck { trial_end, .. }]
                    if trial_end.is_some() == trialing
            ));
        }
    }

    /// A reopen inside the priority's cooldown isn't reported again, and stays covered while it is
    /// open. A reopen after the cooldown is.
    #[test]
    fn a_reopen_inside_the_cooldown_is_not_reported_again() {
        // Critical: 24 hours.
        let mut org = Org::new();
        org.at(0, &[failed_scans()]);
        assert_eq!(org.at(2, &[]), [Resolved]);
        assert_eq!(org.at(10, &[failed_scans()]), [Opened]);
        assert!(org.at(40, &[failed_scans()]).is_empty());
        assert_eq!(org.at(41, &[]), [Resolved]);
        assert_eq!(org.at(66, &[failed_scans()]), [Opened, Stuck]);

        // Degraded: 7 days.
        let mut org = Org::new();
        org.at(0, &[run_warning()]);
        org.at(24, &[run_warning()]);
        assert_eq!(org.at(25, &[]), [Resolved]);
        org.at(26, &[run_warning()]);
        assert!(org.at(60, &[run_warning()]).is_empty());
        org.at(61, &[]);
        assert_eq!(org.at(61 + 24 * 7, &[run_warning()]), [Opened]);
        assert_eq!(org.at(62 + 24 * 8, &[run_warning()]), [Stuck]);

        // A daemon's cooldown is the one of the priority it was reported at: a Deadline row has
        // none, so a reopen is a new sunset and is reported again.
        let mut org = Org::new();
        let sunset = [(daemon(Uuid::new_v4()), IssuePriority::Deadline)];
        assert_eq!(org.at_priority(0, &sunset), [Opened, Stuck]);
        org.at_priority(1, &[]);
        assert_eq!(org.at_priority(2, &sunset), [Opened, Stuck]);
    }

    /// An open, reported Issue that turns more urgent is reported again at its new priority, once
    /// that priority's threshold has passed since it opened, and then takes that priority's
    /// cooldown.
    #[test]
    fn an_issue_that_turns_more_urgent_is_reported_again() {
        let key = daemon(Uuid::new_v4());
        let standby = [(key.clone(), IssuePriority::Degraded)];
        let unreachable = [(key.clone(), IssuePriority::Critical)];
        let mut org = Org::new();
        assert_eq!(org.at_priority(0, &standby), [Opened]);
        assert_eq!(org.at_priority(24, &standby), [Stuck]);
        let operations = org.sweep_at(30, &unreachable);
        assert!(matches!(
            operations.as_slice(),
            [IssueOperation::Stuck {
                priority: IssuePriority::Critical,
                ..
            }]
        ));
        assert!(org.at_priority(31, &unreachable).is_empty());
        assert_eq!(
            org.notifications.issues_reported[0].priority,
            IssuePriority::Critical
        );
        // Critical's cooldown, not Degraded's: a reopen two days later is reported again.
        org.at_priority(32, &[]);
        assert_eq!(org.at_priority(32 + 48, &unreachable), [Opened, Stuck]);

        // The new priority's threshold counts from when the Issue opened: an Improvement row that
        // turns Degraded 12 hours in is reported once it has been open 24 hours.
        let mut org = Org::new();
        let outdated = [(key.clone(), IssuePriority::Improvement)];
        org.at_priority(0, &outdated);
        assert_eq!(org.at_priority(12, &standby), Vec::new());
        assert_eq!(org.at_priority(24, &standby), [Stuck]);
    }

    /// A reported Issue at the same or a lower priority isn't reported again.
    #[test]
    fn an_issue_at_the_same_or_a_lower_priority_is_not_reported_again() {
        let key = daemon(Uuid::new_v4());
        let mut org = Org::new();
        assert_eq!(
            org.at_priority(0, &[(key.clone(), IssuePriority::Critical)]),
            [Opened, Stuck]
        );
        assert!(
            org.at_priority(30, &[(key.clone(), IssuePriority::Degraded)])
                .is_empty()
        );
        assert!(
            org.at_priority(31, &[(key.clone(), IssuePriority::Critical)])
                .is_empty()
        );
        assert_eq!(
            org.notifications.issues_reported[0].priority,
            IssuePriority::Critical
        );
    }

    /// An Account Issue opens and resolves like any other, and is never reported stuck.
    #[test]
    fn an_issue_that_does_not_email_is_never_reported_stuck() {
        let key = IssueKey::Org {
            issue_type: IssueDiscriminants::BillingPastDue,
        };
        let mut org = Org::new();
        assert_eq!(org.at(0, std::slice::from_ref(&key)), [Opened]);
        assert!(org.at(24 * 10, std::slice::from_ref(&key)).is_empty());
        assert!(org.notifications.issues_reported.is_empty());
        assert_eq!(org.at(24 * 11, &[]), [Resolved]);
    }

    #[test]
    fn an_issue_that_clears_is_resolved_with_its_hours_open() {
        let mut org = Org::new();
        org.at(0, &[targetless()]);
        let operations = org.sweep_at(5, &[]);
        assert!(matches!(
            operations.as_slice(),
            [IssueOperation::Resolved { hours_open: 5, key, priority: IssuePriority::Improvement }]
                if *key == targetless()
        ));
        assert!(org.notifications.issues_open.is_empty());
    }

    /// Each key keeps its own clock: a second Issue opening later is reported a day after it
    /// opened, not with the first.
    #[test]
    fn each_issue_is_timed_from_when_it_opened() {
        let mut org = Org::new();
        let other = IssueKey::RunWarning {
            daemon_id: Uuid::new_v4(),
            code: DiscoveryWarningCode::ScanTimeLimit,
        };
        org.at(0, &[run_warning()]);
        assert_eq!(org.at(24, &[run_warning(), other.clone()]), [Opened, Stuck]);
        assert_eq!(org.at(48, &[run_warning(), other]), [Stuck]);
    }

    /// A billing Issue is recorded open and resolved like any other, and never reported stuck:
    /// the live warning is the Stripe and trial emails'.
    #[test]
    fn a_billing_issue_opens_and_resolves_and_is_never_stuck() {
        let mut org = Org::new();
        let trial = IssueKey::Org {
            issue_type: IssueDiscriminants::TrialEndingWithoutPayment,
        };
        assert_eq!(org.at(0, std::slice::from_ref(&trial)), [Opened]);
        assert!(org.at(72, std::slice::from_ref(&trial)).is_empty());
        assert_eq!(org.at(73, &[]), [Resolved]);
    }

    /// The server limit, the one Account Issue that alerts, is reported stuck after a day, being
    /// Degraded.
    #[test]
    fn the_server_limit_is_reported_stuck_after_a_day() {
        let mut org = Org::new();
        let limit = IssueKey::Org {
            issue_type: IssueDiscriminants::LicenseInstanceLimit,
        };
        assert_eq!(org.at(0, std::slice::from_ref(&limit)), [Opened]);
        assert!(org.at(23, std::slice::from_ref(&limit)).is_empty());
        assert_eq!(org.at(24, std::slice::from_ref(&limit)), [Stuck]);
    }

    /// A sweep's key lands as single-level metadata fields, so PostHog breaks down on them.
    #[test]
    fn a_stuck_event_sends_its_key_as_flat_fields() {
        let daemon_id = Uuid::new_v4();
        let operation = IssueOperation::Stuck {
            key: IssueKey::RunWarning {
                daemon_id,
                code: DiscoveryWarningCode::ScanTimeLimit,
            },
            priority: IssuePriority::Degraded,
            hours_open: 24,
            plan: get_enterprise_plan(),
            trial_end: None,
            owner_email: Some(EmailAddress::new_unchecked("owner@example.test")),
        };
        let sent = serde_json::to_value(operation.metadata()).unwrap();
        assert_eq!(sent["type"], "Stuck");
        assert_eq!(sent["issue_type"], "RunWarnings");
        assert_eq!(sent["daemon_id"], daemon_id.to_string());
        assert!(sent["warning_code"].is_string());
        assert_eq!(sent["priority"], "Degraded");
        assert!(sent["plan"]["type"].is_string());
        assert!(sent.get("trial_end").is_none());
        assert_eq!(sent["owner_email"], "owner@example.test");
        assert_eq!(sent["hours_open"], 24);
    }

    /// Bookkeeping holding an entry a newer build wrote still reads its other open Issues, so the
    /// next sweep reports none of them Opened again, and the newer entry is written back.
    #[test]
    fn an_entry_from_a_newer_build_reopens_nothing() {
        let mut org = Org::new();
        assert_eq!(
            org.at(0, &[run_warning(), failed_scans()]),
            [Opened, Opened, Stuck]
        );

        let newer =
            serde_json::json!({ "key": { "type": "FromANewerBuild" }, "open_since": org.start });
        let mut stored = serde_json::to_value(&org.notifications).unwrap();
        stored["issues_open"]
            .as_array_mut()
            .unwrap()
            .push(newer.clone());
        stored["hosts"] = serde_json::json!("FromANewerBuild");
        org.notifications = serde_json::from_value(stored).unwrap();

        assert!(org.at(1, &[run_warning(), failed_scans()]).is_empty());
        let written = serde_json::to_value(&org.notifications).unwrap();
        assert!(written["issues_open"].as_array().unwrap().contains(&newer));
    }
}

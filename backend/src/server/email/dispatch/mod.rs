//! The email dispatcher: one hourly pass sends every scheduled email, highest priority first, and
//! each user at most one of them per pass. Each email works out from current state and its own
//! stored marker whether it is due ([`due`]). The pass claims a due email under the org's lock,
//! which moves its marker, then sends it. An email deferred because its recipient was already
//! served stays due, since its marker hasn't moved, and goes out on a later pass.
//!
//! Emails that answer a user action or a webhook are [`Delivery::Immediate`] and don't come
//! through here.

pub mod due;
mod render;
mod service;

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use strum::EnumIter;
use uuid::Uuid;

use crate::server::{
    issues::types::{DeadlineWindow, IssueKey, IssuePriority},
    organizations::r#impl::base::{LimitNotificationLevel, OrgNotifications},
};

pub use service::EmailDispatchService;

/// When an email goes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Answers a user action or a webhook: sent when it happens.
    Immediate,
    /// Sent by the dispatcher, at this variant's priority.
    Scheduled(ScheduledEmail),
}

/// Emails the dispatcher sends. Declaration order is priority, highest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, EnumIter)]
pub enum ScheduledEmail {
    /// An alert listing a Critical or Security Issue, or a Deadline Issue whose date is Imminent.
    UrgentIssueAlert,
    TermsUpdate,
    AirGapKeyExpiring,
    /// 7 days before a trial with a way to pay ends and its first charge.
    TrialConverting,
    /// 30 days before an annual subscription or license renews.
    AnnualRenewalReminder,
    /// An alert listing Degraded Issues, and Deadline Issues whose date is Approaching, only.
    IssueAlert,
    PlanLimitReached,
    IssueDigest,
    SetupDigest,
    PlanLimitApproaching,
}

impl ScheduledEmail {
    /// The alert for Issues at these priorities, each Deadline Issue with its window: urgent when
    /// any is Critical or Security, or a Deadline Issue is Imminent. A Deadline Issue with no
    /// window counts as Approaching.
    pub fn for_alert(
        issues: impl IntoIterator<Item = (IssuePriority, Option<DeadlineWindow>)>,
    ) -> Self {
        issues
            .into_iter()
            .map(|(priority, window)| match priority {
                IssuePriority::Critical | IssuePriority::Security => Self::UrgentIssueAlert,
                IssuePriority::Deadline if window == Some(DeadlineWindow::Imminent) => {
                    Self::UrgentIssueAlert
                }
                IssuePriority::Deadline | IssuePriority::Degraded | IssuePriority::Improvement => {
                    Self::IssueAlert
                }
            })
            .min()
            .unwrap_or(Self::IssueAlert)
    }

    fn is_issue_alert(self) -> bool {
        matches!(self, Self::UrgentIssueAlert | Self::IssueAlert)
    }
}

/// A resource a plan limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
pub enum LimitResource {
    Hosts,
    Sites,
    Seats,
}

impl LimitResource {
    /// How the plan-limit emails name it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hosts => "hosts",
            Self::Sites => "sites",
            Self::Seats => "seats",
        }
    }

    /// The level of the last plan-limit email the org was sent for it.
    pub fn marker(self, notifications: &mut OrgNotifications) -> &mut LimitNotificationLevel {
        match self {
            Self::Hosts => &mut notifications.hosts,
            Self::Sites => &mut notifications.sites,
            Self::Seats => &mut notifications.seats,
        }
    }
}

/// What a claim records, so the email isn't due again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Covers {
    /// Issue alert keys, recorded in `issues_reported`, and whether the weekly digest goes with
    /// them, recorded in `issue_digest_sent_at`. An alert due with the digest goes out as one
    /// digest that carries it.
    Issues { alert: Vec<IssueKey>, digest: bool },
    /// `setup_digest_sent_at`.
    SetupDigest,
    /// A user's `terms_notice_version`.
    TermsVersion(NaiveDate),
    /// `airgap_expiry_notified_through`.
    PaidThrough(DateTime<Utc>),
    /// `renewal_reminder_sent_for`: the renewal date the reminder named.
    RenewalDate(DateTime<Utc>),
    /// `trial_notice_sent_for`: the trial end the first-charge notice named.
    TrialEnd(DateTime<Utc>),
    /// One of `hosts`, `sites` or `seats`.
    PlanLimit(LimitResource, LimitNotificationLevel),
}

impl Covers {
    /// The day the customer is billed, for a notice of a coming charge.
    fn charge_date(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::PaidThrough(at) | Self::RenewalDate(at) | Self::TrialEnd(at) => Some(*at),
            Self::Issues { .. }
            | Self::SetupDigest
            | Self::TermsVersion(_)
            | Self::PlanLimit(..) => None,
        }
    }

    /// For a notice of a coming charge, the marker that records it and the date it is set to.
    fn date_marker<'a>(
        &self,
        notifications: &'a mut OrgNotifications,
    ) -> Option<(&'a mut Option<DateTime<Utc>>, DateTime<Utc>)> {
        match self {
            Self::PaidThrough(at) => Some((&mut notifications.airgap_expiry_notified_through, *at)),
            Self::RenewalDate(at) => Some((&mut notifications.renewal_reminder_sent_for, *at)),
            Self::TrialEnd(at) => Some((&mut notifications.trial_notice_sent_for, *at)),
            Self::Issues { .. }
            | Self::SetupDigest
            | Self::TermsVersion(_)
            | Self::PlanLimit(..) => None,
        }
    }
}

/// One email due now, to its recipients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub email: ScheduledEmail,
    pub organization_id: Uuid,
    /// User ids. Empty for an Issue email to an org with no owner and no installer, which the
    /// pass still claims, so its markers and Stuck reports move.
    pub recipients: Vec<Uuid>,
    pub covers: Covers,
}

/// The order a pass sends `candidates` in: highest priority first, ties in the order given. An
/// org's Issue alert and its Issue digest merge into one digest at the alert's priority, to the
/// recipients of both.
pub fn queue(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut queued: Vec<Candidate> = Vec::with_capacity(candidates.len());
    let mut digests: Vec<Candidate> = Vec::new();
    for candidate in candidates {
        if candidate.email == ScheduledEmail::IssueDigest {
            digests.push(candidate);
        } else {
            queued.push(candidate);
        }
    }
    for digest in digests {
        let alert = queued.iter_mut().find(|candidate| {
            candidate.email.is_issue_alert() && candidate.organization_id == digest.organization_id
        });
        match alert {
            Some(alert) => {
                if let Covers::Issues { digest: merged, .. } = &mut alert.covers {
                    *merged = true;
                }
                for recipient in digest.recipients {
                    if !alert.recipients.contains(&recipient) {
                        alert.recipients.push(recipient);
                    }
                }
            }
            None => queued.push(digest),
        }
    }
    queued.sort_by_key(|candidate| candidate.email);
    queued
}

/// Whether `candidate` waits for a later pass: one of its recipients already got a scheduled
/// email this pass.
pub fn deferred(candidate: &Candidate, served: &HashSet<Uuid>) -> bool {
    candidate
        .recipients
        .iter()
        .any(|recipient| served.contains(recipient))
}

/// Proof that a send happens inside a dispatch pass: only the dispatcher constructs one, and
/// `EmailService::send_scheduled` takes it. It holds the users served this pass.
pub struct DispatchPass {
    served: HashSet<Uuid>,
}

impl DispatchPass {
    fn new() -> Self {
        Self {
            served: HashSet::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        email::messages::{
            AirgapExpiring, AnnualRenewalReminder, ComingCharge, Email, IssueAlert, IssueDigest,
            IssueLine, PlanLimitApproaching, PlanLimitReached, SetupDigest, SetupLine, TermsUpdate,
            TrialConverting, links,
        },
        issues::{
            sweep::{record_stuck, stuck, sweep},
            types::{IssueDiscriminants, ReportedIssue},
        },
        release_notes::terms::{TermsCatalog, tests::terms_file},
    };
    use chrono::Duration;
    use std::collections::BTreeMap;
    use strum::IntoEnumIterator;

    fn candidate(email: ScheduledEmail, org: Uuid, recipients: &[Uuid]) -> Candidate {
        let covers = match email {
            ScheduledEmail::UrgentIssueAlert | ScheduledEmail::IssueAlert => Covers::Issues {
                alert: Vec::new(),
                digest: false,
            },
            ScheduledEmail::IssueDigest => Covers::Issues {
                alert: Vec::new(),
                digest: true,
            },
            ScheduledEmail::SetupDigest => Covers::SetupDigest,
            ScheduledEmail::TermsUpdate => {
                Covers::TermsVersion(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap())
            }
            ScheduledEmail::AirGapKeyExpiring => {
                Covers::PaidThrough(crate::server::shared::clock::now())
            }
            ScheduledEmail::AnnualRenewalReminder => {
                Covers::RenewalDate(crate::server::shared::clock::now())
            }
            ScheduledEmail::TrialConverting => {
                Covers::TrialEnd(crate::server::shared::clock::now())
            }
            ScheduledEmail::PlanLimitReached => {
                Covers::PlanLimit(LimitResource::Hosts, LimitNotificationLevel::Reached)
            }
            ScheduledEmail::PlanLimitApproaching => {
                Covers::PlanLimit(LimitResource::Hosts, LimitNotificationLevel::Approaching)
            }
        };
        Candidate {
            email,
            organization_id: org,
            recipients: recipients.to_vec(),
            covers,
        }
    }

    /// One pass, with every send going out: what each recipient gets, in order.
    fn pass(candidates: Vec<Candidate>) -> (Vec<Candidate>, Vec<Candidate>) {
        let mut served = HashSet::new();
        let (mut sent, mut waiting) = (Vec::new(), Vec::new());
        for candidate in queue(candidates) {
            if deferred(&candidate, &served) {
                waiting.push(candidate);
            } else {
                served.extend(candidate.recipients.iter().copied());
                sent.push(candidate);
            }
        }
        (sent, waiting)
    }

    /// The highest priority goes first whatever order the sources gave, and a user already
    /// served this pass waits for the next one.
    #[test]
    fn one_email_per_user_per_pass_highest_priority_first() {
        let (org, owner, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (sent, waiting) = pass(vec![
            candidate(ScheduledEmail::PlanLimitApproaching, org, &[owner]),
            candidate(ScheduledEmail::TermsUpdate, org, &[other]),
            candidate(ScheduledEmail::AirGapKeyExpiring, org, &[owner]),
            candidate(ScheduledEmail::TermsUpdate, org, &[owner]),
        ]);
        let emails = |list: &[Candidate]| list.iter().map(|c| c.email).collect::<Vec<_>>();
        assert_eq!(
            emails(&sent),
            [ScheduledEmail::TermsUpdate, ScheduledEmail::TermsUpdate]
        );
        assert_eq!(
            emails(&waiting),
            [
                ScheduledEmail::AirGapKeyExpiring,
                ScheduledEmail::PlanLimitApproaching
            ]
        );

        // Nothing moved the deferred emails' markers, so the next pass finds them due and sends
        // the higher one.
        let (sent, waiting) = pass(waiting);
        assert_eq!(emails(&sent), [ScheduledEmail::AirGapKeyExpiring]);
        assert_eq!(emails(&waiting), [ScheduledEmail::PlanLimitApproaching]);
    }

    /// A Setup digest and an Issue digest due together for one owner go out one per pass, the
    /// Issue digest first.
    #[test]
    fn the_issue_digest_goes_before_the_setup_digest() {
        let (org, owner) = (Uuid::new_v4(), Uuid::new_v4());
        let (sent, waiting) = pass(vec![
            candidate(ScheduledEmail::SetupDigest, org, &[owner]),
            candidate(ScheduledEmail::IssueDigest, org, &[owner]),
        ]);
        assert_eq!(sent[0].email, ScheduledEmail::IssueDigest);
        assert_eq!(waiting[0].email, ScheduledEmail::SetupDigest);
    }

    /// An org's alert and digest due together become one digest at the alert's priority, to the
    /// recipients of both. Another org's digest stays apart.
    #[test]
    fn an_alert_and_a_digest_merge_per_org() {
        let (org, other_org) = (Uuid::new_v4(), Uuid::new_v4());
        let (owner, installer, other_owner) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let queued = queue(vec![
            candidate(ScheduledEmail::IssueDigest, org, &[owner, installer]),
            candidate(ScheduledEmail::IssueDigest, other_org, &[other_owner]),
            candidate(ScheduledEmail::IssueAlert, org, &[owner]),
        ]);
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].email, ScheduledEmail::IssueAlert);
        assert_eq!(queued[0].recipients, [owner, installer]);
        assert_eq!(
            queued[0].covers,
            Covers::Issues {
                alert: Vec::new(),
                digest: true
            }
        );
        assert_eq!(queued[1].organization_id, other_org);
    }

    /// An alert is urgent when any Issue it lists is: a Critical one, or a Deadline one whose date
    /// is Imminent.
    #[test]
    fn an_alert_takes_its_most_urgent_issue() {
        use DeadlineWindow::{Approaching, Imminent};
        assert_eq!(
            ScheduledEmail::for_alert([
                (IssuePriority::Degraded, None),
                (IssuePriority::Critical, None)
            ]),
            ScheduledEmail::UrgentIssueAlert
        );
        assert_eq!(
            ScheduledEmail::for_alert([
                (IssuePriority::Degraded, None),
                (IssuePriority::Deadline, Some(Approaching))
            ]),
            ScheduledEmail::IssueAlert
        );
        assert_eq!(
            ScheduledEmail::for_alert([(IssuePriority::Deadline, Some(Imminent))]),
            ScheduledEmail::UrgentIssueAlert
        );
    }

    /// Each scheduled email's message states that same variant as its delivery, so no email
    /// takes another email's place in the order.
    #[test]
    fn every_scheduled_email_states_its_own_variant() {
        let line = |priority| IssueLine {
            name: "Daemon needs attention".to_string(),
            about: Some("edge-01".to_string()),
            sentence: String::new(),
            deadline: None,
            priority,
            category: crate::server::issues::types::IssueCategory::Daemons,
            chips: Vec::new(),
            action: "Fix".to_string(),
            link: links::APP_ISSUES.to_string(),
            tile: None,
        };
        let critical = [line(IssuePriority::Critical)];
        let degraded = [line(IssuePriority::Degraded)];
        let catalog = TermsCatalog::from_files([terms_file("2026-12-01", "2026-10-20")]);
        let update = catalog.sending_on(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap())[0];
        let step = [SetupLine {
            name: "Install a daemon",
            description: "Scans your network.",
            action: "Install a daemon",
            link: links::app_path("#daemons"),
            tile: None,
        }];
        let charge = ComingCharge {
            plan: crate::server::billing::plans::get_self_hosted_standard_plan(),
            bills_by_invoice: false,
            expected_at: crate::server::shared::clock::now(),
            upcoming: None,
        };
        for scheduled in ScheduledEmail::iter() {
            let delivery = match scheduled {
                ScheduledEmail::UrgentIssueAlert => IssueAlert { issues: &critical }.delivery(),
                ScheduledEmail::IssueAlert => IssueAlert { issues: &degraded }.delivery(),
                ScheduledEmail::IssueDigest => IssueDigest {
                    attention: &[],
                    issues: &critical,
                }
                .delivery(),
                ScheduledEmail::TermsUpdate => TermsUpdate { update }.delivery(),
                ScheduledEmail::AirGapKeyExpiring => AirgapExpiring {
                    plan: charge.plan,
                    paid_through: crate::server::shared::clock::now(),
                    renewal: Some(charge.clone()),
                }
                .delivery(),
                ScheduledEmail::TrialConverting => TrialConverting {
                    charge: charge.clone(),
                    can_extend: false,
                    license: None,
                }
                .delivery(),
                ScheduledEmail::AnnualRenewalReminder => AnnualRenewalReminder {
                    charge: charge.clone(),
                }
                .delivery(),
                ScheduledEmail::PlanLimitReached => PlanLimitReached {
                    first_name: None,
                    resource: LimitResource::Hosts,
                    current_count: 10,
                    limit: 10,
                    plan: crate::server::billing::plans::get_free_plan(),
                    has_overage: false,
                }
                .delivery(),
                ScheduledEmail::PlanLimitApproaching => PlanLimitApproaching {
                    first_name: None,
                    resource: LimitResource::Hosts,
                    current_count: 8,
                    limit: 10,
                    plan: crate::server::billing::plans::get_free_plan(),
                    has_overage: false,
                }
                .delivery(),
                ScheduledEmail::SetupDigest => SetupDigest {
                    steps: &step,
                    steps_left: 1,
                    license_server: false,
                }
                .delivery(),
            };
            assert_eq!(delivery, Delivery::Scheduled(scheduled));
        }
    }

    /// One org's bookkeeping for a Deadline Issue whose date is `deadline`: each `alert_at` runs
    /// the sweep and the alert selection at `now`, and records what it would send.
    struct DeadlineOrg {
        notifications: OrgNotifications,
        listed: BTreeMap<IssueKey, IssuePriority>,
        deadlines: BTreeMap<IssueKey, DateTime<Utc>>,
    }

    impl DeadlineOrg {
        fn new(deadline: DateTime<Utc>) -> Self {
            let key = IssueKey::Entity {
                issue_type: IssueDiscriminants::DaemonHealth,
                entity_id: Uuid::nil(),
            };
            Self {
                notifications: OrgNotifications::default(),
                listed: [(key.clone(), IssuePriority::Deadline)].into(),
                deadlines: [(key, deadline)].into(),
            }
        }

        /// The alert due at `now`, recorded as its claim would.
        fn alert_at(&mut self, now: DateTime<Utc>) -> Option<ScheduledEmail> {
            sweep(&mut self.notifications, &self.listed, now);
            let due = stuck(&self.notifications, &self.listed, &self.deadlines, now);
            record_stuck(&mut self.notifications, &due);
            (!due.is_empty())
                .then(|| ScheduledEmail::for_alert(due.iter().map(|i| (i.priority, i.window))))
        }
    }

    /// A Deadline Issue alerts as its date nears: nothing while it is further out than 14 days
    /// (the weekly digest lists every open Issue), an alert at 14 days, and an urgent one at 3.
    #[test]
    fn a_deadline_alerts_at_fourteen_days_then_urgently_at_three() {
        let start = crate::server::shared::clock::now();
        let mut org = DeadlineOrg::new(start + Duration::days(20));
        let day = |n: i64| start + Duration::days(n);
        assert_eq!(org.alert_at(day(0)), None);
        assert_eq!(org.alert_at(day(6)), Some(ScheduledEmail::IssueAlert));
        assert_eq!(org.alert_at(day(10)), None);
        assert_eq!(
            org.alert_at(day(17)),
            Some(ScheduledEmail::UrgentIssueAlert)
        );
        assert_eq!(org.alert_at(day(19)), None);
    }

    /// An Issue first seen inside 3 days of its date sends one urgent alert.
    #[test]
    fn a_deadline_first_seen_a_day_out_alerts_once_urgently() {
        let start = crate::server::shared::clock::now();
        let mut org = DeadlineOrg::new(start + Duration::days(1));
        assert_eq!(org.alert_at(start), Some(ScheduledEmail::UrgentIssueAlert));
        assert_eq!(org.alert_at(start + Duration::hours(12)), None);
    }

    /// A row reported before windows were recorded reads as Approaching: inside 3 days of its date
    /// it gets one urgent alert, and none before.
    #[test]
    fn a_row_reported_without_a_window_gets_one_urgent_alert() {
        let start = crate::server::shared::clock::now();
        let mut org = DeadlineOrg::new(start + Duration::days(5));
        sweep(&mut org.notifications, &org.listed, start);
        let key = org.listed.keys().next().unwrap().clone();
        org.notifications.issues_reported.push(ReportedIssue {
            key,
            priority: IssuePriority::Deadline,
            resolved_at: None,
            deadline_window: None,
        });
        assert_eq!(org.alert_at(start + Duration::days(1)), None);
        assert_eq!(
            org.alert_at(start + Duration::days(3)),
            Some(ScheduledEmail::UrgentIssueAlert)
        );
        assert_eq!(org.alert_at(start + Duration::days(4)), None);
    }
}

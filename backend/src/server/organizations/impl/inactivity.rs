//! When an inactive organization on Scanopy Cloud is warned and deleted.
//!
//! An organization is inactive once none of its users has signed in for [`INACTIVITY_PERIOD`].
//! Every user is emailed [`FIRST_NOTICE_DAYS`] and then [`FINAL_NOTICE_DAYS`] before deletion,
//! and any sign-in cancels it. Each date counts from the notice actually sent, so a sweep that
//! was down or an email that failed delays deletion instead of skipping a notice.

use chrono::{DateTime, Duration, Months, Utc};
use serde::{Deserialize, Serialize};

use super::base::Organization;
use crate::server::billing::types::base::PlanStatus;

/// How long without a sign-in before an organization is deleted.
pub const INACTIVITY_PERIOD: Months = Months::new(24);
/// The first notice goes this many days before deletion, and deletion is never sooner than this
/// many days after it.
pub const FIRST_NOTICE_DAYS: i64 = 30;
/// The final notice goes this many days before deletion, and deletion is never sooner than this
/// many days after it.
pub const FINAL_NOTICE_DAYS: i64 = 7;

/// The deletion notices sent for one stretch of inactivity, kept in the organization's
/// `notifications`. Cleared when a user signs in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct InactivityNotices {
    /// The organization's last sign-in when the first notice went out. A later sign-in moves the
    /// organization's last sign-in off it, which cancels the deletion.
    pub last_login_at: DateTime<Utc>,
    pub first_sent_at: DateTime<Utc>,
    pub final_sent_at: Option<DateTime<Utc>>,
}

impl InactivityNotices {
    /// When the organization is deleted: [`INACTIVITY_PERIOD`] after its last sign-in, but never
    /// sooner than each notice's lead time after that notice went out.
    pub fn deletion_at(&self) -> DateTime<Utc> {
        let after_first = self.first_sent_at + Duration::days(FIRST_NOTICE_DAYS);
        let after_final = self
            .final_sent_at
            .map(|sent| sent + Duration::days(FINAL_NOTICE_DAYS));
        inactive_at(self.last_login_at)
            .max(after_first)
            .max(after_final.unwrap_or(after_first))
    }
}

/// Which deletion notice an email is.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum InactivityNotice {
    /// [`FIRST_NOTICE_DAYS`] before deletion.
    First,
    /// [`FINAL_NOTICE_DAYS`] before deletion.
    Final,
}

/// Why a pending inactivity deletion was called off.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum InactivityDeletionCancelReason {
    /// A user signed in.
    SignedIn,
    /// The organization moved to a plan that is never deleted for inactivity.
    PlanChanged,
}

/// What the inactivity sweep does next for one organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InactivityStep {
    /// Nothing is due yet.
    Wait,
    /// A user signed in since the notices went out: clear them.
    Cancel,
    /// Email `notice` to every user, naming `deletion_at`.
    SendNotice {
        notice: InactivityNotice,
        deletion_at: DateTime<Utc>,
    },
    /// Both notices have had their lead time: delete the organization.
    Delete,
}

/// [`INACTIVITY_PERIOD`] after `last_login_at`.
pub fn inactive_at(last_login_at: DateTime<Utc>) -> DateTime<Utc> {
    last_login_at
        .checked_add_months(INACTIVITY_PERIOD)
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}

/// The step due at `now` for an organization whose last sign-in is `last_login_at` and which has
/// been sent `notices`.
pub fn next_inactivity_step(
    last_login_at: DateTime<Utc>,
    notices: Option<&InactivityNotices>,
    now: DateTime<Utc>,
) -> InactivityStep {
    let Some(notices) = notices else {
        let inactive_at = inactive_at(last_login_at);
        return if now >= inactive_at - Duration::days(FIRST_NOTICE_DAYS) {
            InactivityStep::SendNotice {
                notice: InactivityNotice::First,
                deletion_at: inactive_at.max(now + Duration::days(FIRST_NOTICE_DAYS)),
            }
        } else {
            InactivityStep::Wait
        };
    };
    if notices.last_login_at != last_login_at {
        return InactivityStep::Cancel;
    }
    let deletion_at = notices.deletion_at();
    match notices.final_sent_at {
        None if now >= deletion_at - Duration::days(FINAL_NOTICE_DAYS) => {
            InactivityStep::SendNotice {
                notice: InactivityNotice::Final,
                deletion_at: deletion_at.max(now + Duration::days(FINAL_NOTICE_DAYS)),
            }
        }
        Some(_) if now >= deletion_at => InactivityStep::Delete,
        _ => InactivityStep::Wait,
    }
}

impl Organization {
    /// Whether the organization's plan lets it be deleted for inactivity: Free, which has no
    /// subscription, or a Stripe-managed plan whose subscription ended (a lapsed license; a
    /// cancelled cloud plan moves to Free). Every other plan and status is kept, including any
    /// added later.
    pub fn eligible_for_inactivity_deletion(&self) -> bool {
        let plan = self.base.plan;
        plan.is_free()
            || (plan.is_stripe_managed() && self.base.plan_status == Some(PlanStatus::Cancelled))
    }

    /// Record that `notice` went out at `now` for the organization's last sign-in
    /// `last_login_at`.
    pub fn record_inactivity_notice(
        &mut self,
        notice: InactivityNotice,
        last_login_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) {
        let notices = &mut self.base.notifications.inactivity_notices;
        match (notice, notices.as_mut()) {
            (InactivityNotice::Final, Some(sent)) => sent.final_sent_at = Some(now),
            _ => {
                *notices = Some(InactivityNotices {
                    last_login_at,
                    first_sent_at: now,
                    final_sent_at: None,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::types::base::BillingPlan;
    use strum::IntoEnumIterator;

    fn at(day: i64) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2027-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
            + Duration::days(day)
    }

    fn first(last_login_at: DateTime<Utc>, sent: DateTime<Utc>) -> InactivityNotices {
        InactivityNotices {
            last_login_at,
            first_sent_at: sent,
            final_sent_at: None,
        }
    }

    #[test]
    fn the_first_notice_is_due_thirty_days_before_the_inactivity_period_ends() {
        let login = at(0);
        let inactive = inactive_at(login);
        let notice_due = inactive - Duration::days(FIRST_NOTICE_DAYS);

        assert_eq!(
            next_inactivity_step(login, None, notice_due - Duration::seconds(1)),
            InactivityStep::Wait
        );
        assert_eq!(
            next_inactivity_step(login, None, notice_due),
            InactivityStep::SendNotice {
                notice: InactivityNotice::First,
                deletion_at: inactive,
            }
        );
    }

    #[test]
    fn the_final_notice_and_deletion_follow_on_schedule() {
        let login = at(0);
        let inactive = inactive_at(login);
        let mut notices = first(login, inactive - Duration::days(FIRST_NOTICE_DAYS));
        let final_due = inactive - Duration::days(FINAL_NOTICE_DAYS);

        assert_eq!(
            next_inactivity_step(login, Some(&notices), final_due - Duration::seconds(1)),
            InactivityStep::Wait
        );
        assert_eq!(
            next_inactivity_step(login, Some(&notices), final_due),
            InactivityStep::SendNotice {
                notice: InactivityNotice::Final,
                deletion_at: inactive,
            }
        );

        notices.final_sent_at = Some(final_due);
        assert_eq!(
            next_inactivity_step(login, Some(&notices), inactive - Duration::seconds(1)),
            InactivityStep::Wait
        );
        assert_eq!(
            next_inactivity_step(login, Some(&notices), inactive),
            InactivityStep::Delete
        );
    }

    /// A sweep that was down, or a notice whose emails all failed, sends late. Deletion then
    /// waits the full lead time after the notice that actually went out.
    #[test]
    fn a_late_notice_pushes_deletion_back() {
        let login = at(0);
        let inactive = inactive_at(login);

        let late_first = inactive + Duration::days(10);
        assert_eq!(
            next_inactivity_step(login, None, late_first),
            InactivityStep::SendNotice {
                notice: InactivityNotice::First,
                deletion_at: late_first + Duration::days(FIRST_NOTICE_DAYS),
            }
        );
        let mut notices = first(login, late_first);
        assert_eq!(
            notices.deletion_at(),
            late_first + Duration::days(FIRST_NOTICE_DAYS)
        );
        assert_eq!(
            next_inactivity_step(login, Some(&notices), late_first + Duration::days(29)),
            InactivityStep::SendNotice {
                notice: InactivityNotice::Final,
                deletion_at: late_first + Duration::days(36),
            },
            "a final notice sent one day before the date moves it to seven days out"
        );

        let late_final = late_first + Duration::days(29);
        notices.final_sent_at = Some(late_final);
        let deletion = late_final + Duration::days(FINAL_NOTICE_DAYS);
        assert_eq!(notices.deletion_at(), deletion);
        assert_eq!(
            next_inactivity_step(login, Some(&notices), deletion - Duration::seconds(1)),
            InactivityStep::Wait
        );
        assert_eq!(
            next_inactivity_step(login, Some(&notices), deletion),
            InactivityStep::Delete
        );
    }

    #[test]
    fn a_sign_in_after_a_notice_cancels_the_deletion() {
        let login = at(0);
        let notices = first(
            login,
            inactive_at(login) - Duration::days(FIRST_NOTICE_DAYS),
        );
        let later = at(700);
        assert_eq!(
            next_inactivity_step(later, Some(&notices), at(731)),
            InactivityStep::Cancel
        );
        assert_eq!(
            next_inactivity_step(later, None, at(731)),
            InactivityStep::Wait,
            "the new sign-in starts a fresh inactivity period"
        );
    }

    /// A live subscription, a paused or cancelling one included, keeps the organization, and so
    /// does the demo plan. Free and a lapsed license are deleted when inactive.
    #[test]
    fn a_live_subscription_or_the_demo_plan_is_never_eligible() {
        let live = [
            PlanStatus::Active,
            PlanStatus::Trialing,
            PlanStatus::PastDue,
            PlanStatus::Paused,
            PlanStatus::PendingCancellation,
        ];
        let statuses = std::iter::once(None).chain(PlanStatus::iter().map(Some));
        for plan in BillingPlan::iter() {
            for status in statuses.clone() {
                let mut org = Organization::default();
                org.base.plan = plan;
                org.base.plan_status = status;
                // Free has no subscription, so whatever status it carries is not a live one.
                if org.eligible_for_inactivity_deletion() {
                    assert!(
                        !plan.is_demo()
                            && (plan.is_free() || !status.is_some_and(|s| live.contains(&s))),
                        "{plan:?} with {status:?}"
                    );
                }
            }
        }

        let mut free = Organization::default();
        free.base.plan = crate::server::billing::plans::get_free_plan();
        assert!(free.eligible_for_inactivity_deletion());

        let mut lapsed = Organization::default();
        lapsed.base.plan = BillingPlan::iter()
            .find(|plan| plan.license_plan().is_some())
            .expect("a license plan");
        lapsed.base.plan_status = Some(PlanStatus::Cancelled);
        assert!(lapsed.eligible_for_inactivity_deletion());
    }

    #[test]
    fn recording_a_notice_starts_or_completes_the_pair() {
        let mut org = Organization::default();
        org.record_inactivity_notice(InactivityNotice::First, at(0), at(700));
        org.record_inactivity_notice(InactivityNotice::Final, at(0), at(723));
        assert_eq!(
            org.base.notifications.inactivity_notices,
            Some(InactivityNotices {
                last_login_at: at(0),
                first_sent_at: at(700),
                final_sent_at: Some(at(723)),
            })
        );
    }
}

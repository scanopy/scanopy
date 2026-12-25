//! Which emails are due for one organization.

use super::*;

impl EmailDispatchService {
    /// The terms updates being sent at `now`. None on a self-hosted server, whose users have no
    /// agreement with Scanopy.
    pub(super) fn terms_updates(&self, now: DateTime<Utc>) -> Vec<&'static TermsUpdate> {
        if self.deployment_type.is_self_hosted() {
            return Vec::new();
        }
        self.terms.sending_on(now.date_naive())
    }

    /// What the emails read from `org`'s row and its `limits` alone are due to tell its owner at
    /// `now`.
    pub(super) fn owner_notices(
        &self,
        org: &Organization,
        limits: &[LimitCount],
        now: DateTime<Utc>,
    ) -> Vec<(ScheduledEmail, Covers)> {
        let mut stored = org.base.notifications.clone();
        // A self-hosted server has no Stripe subscription of its own to announce a charge for.
        let on_cloud = !self.deployment_type.is_self_hosted();
        let mut notices = Vec::new();
        for (email, covers) in [
            (
                ScheduledEmail::AirGapKeyExpiring,
                org.airgap_key_expiring(now).map(Covers::PaidThrough),
            ),
            (
                ScheduledEmail::AnnualRenewalReminder,
                org.annual_renewal_due(now)
                    .filter(|_| on_cloud)
                    .map(Covers::RenewalDate),
            ),
            (
                ScheduledEmail::TrialConverting,
                org.trial_converting(now)
                    .filter(|_| on_cloud)
                    .map(Covers::TrialEnd),
            ),
        ] {
            if let Some(covers) = covers
                && let Some((marker, at)) = covers.date_marker(&mut stored)
                && *marker != Some(at)
            {
                notices.push((email, covers));
            }
        }
        for limit in limits {
            let level = limit_level(limit.count, limit.limit);
            let email = match level {
                LimitNotificationLevel::Reached => ScheduledEmail::PlanLimitReached,
                LimitNotificationLevel::Approaching => ScheduledEmail::PlanLimitApproaching,
                LimitNotificationLevel::None => continue,
            };
            if level > *limit.resource.marker(&mut stored) {
                notices.push((email, Covers::PlanLimit(limit.resource, level)));
            }
        }
        notices
    }

    /// Every email due for the org at `now`, from the snapshot and the markers it holds.
    pub(super) fn due(&self, snapshot: &OrgSnapshot, now: DateTime<Utc>) -> Vec<Candidate> {
        let org = &snapshot.org;
        let notifications = &org.base.notifications;
        let alert = stuck(notifications, &snapshot.listed, &snapshot.deadlines, now);
        let candidate = |email, recipients, covers| Candidate {
            email,
            organization_id: org.id,
            recipients,
            covers,
        };
        let mut due = Vec::new();
        for email in ScheduledEmail::iter() {
            match email {
                ScheduledEmail::UrgentIssueAlert | ScheduledEmail::IssueAlert => {
                    if alert.is_empty()
                        || ScheduledEmail::for_alert(
                            alert.iter().map(|issue| (issue.priority, issue.window)),
                        ) != email
                    {
                        continue;
                    }
                    let keys: Vec<IssueKey> = alert.iter().map(|issue| issue.key.clone()).collect();
                    let recipients = snapshot.issue_recipients(
                        snapshot
                            .issues
                            .iter()
                            .filter(|entry| keys.contains(&entry.key)),
                    );
                    due.push(candidate(
                        email,
                        recipients,
                        Covers::Issues {
                            alert: keys,
                            digest: false,
                        },
                    ));
                }
                ScheduledEmail::IssueDigest => {
                    if snapshot.issues.is_empty()
                        || !digest_due(notifications.issue_digest_sent_at, now)
                    {
                        continue;
                    }
                    due.push(candidate(
                        email,
                        snapshot.issue_recipients(snapshot.issues.iter()),
                        Covers::Issues {
                            alert: Vec::new(),
                            digest: true,
                        },
                    ));
                }
                ScheduledEmail::TermsUpdate => {
                    for update in self.terms_updates(now) {
                        for user in snapshot.users.iter().filter(|user| terms_due(user, update)) {
                            due.push(candidate(
                                email,
                                vec![user.id],
                                Covers::TermsVersion(update.effective),
                            ));
                        }
                    }
                }
                ScheduledEmail::AirGapKeyExpiring
                | ScheduledEmail::AnnualRenewalReminder
                | ScheduledEmail::TrialConverting
                | ScheduledEmail::PlanLimitReached
                | ScheduledEmail::PlanLimitApproaching => {
                    let Some(owner) = snapshot.owner else {
                        continue;
                    };
                    for (_, covers) in snapshot.owner_notices.iter().filter(|(e, _)| *e == email) {
                        due.push(candidate(email, vec![owner], covers.clone()));
                    }
                }
                ScheduledEmail::SetupDigest => {
                    if let Some(owner) = snapshot.owner
                        && let Some(setup) = &snapshot.setup
                        && !setup.steps.is_empty()
                    {
                        due.push(candidate(email, vec![owner], Covers::SetupDigest));
                    }
                }
            }
        }
        due
    }
}

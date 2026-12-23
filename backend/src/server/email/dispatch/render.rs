//! A claimed email, built once per pass, and addressed to each recipient. An Issue email lists
//! only the Issues its recipient may read, as the Issues tab does.

use chrono::{DateTime, Utc};

use super::LimitResource;
use crate::server::{
    billing::types::base::BillingPlan,
    email::messages::{
        AirgapExpiring, AnnualRenewalReminder, ChargeAmount, ConvertingLicense, Email,
        EmailCategory, IssueAlert, IssueDigest, IssueLine, PlanLimitApproaching, PlanLimitReached,
        SetupDigest, SetupLine, TermsUpdate, TrialConverting,
    },
    issues::types::Issue,
    release_notes::terms::TermsUpdate as Update,
    users::r#impl::base::User,
};

/// One Issue an Issue email can list: its line, the Issue a reader is checked against, and whether
/// the claimed alert reports it.
pub(super) struct RenderedIssue<'a> {
    pub line: IssueLine,
    pub issue: &'a Issue,
    pub in_alert: bool,
}

/// An email built from what a claim recorded, before it is addressed.
pub(super) enum Rendered<'a> {
    Issues {
        issues: Vec<RenderedIssue<'a>>,
        digest: bool,
    },
    Terms(&'a Update),
    AirGap {
        plan: BillingPlan,
        key_expires: String,
        renews_at: DateTime<Utc>,
        charge: ChargeAmount,
        bills_by_invoice: bool,
    },
    Renewal {
        plan: BillingPlan,
        renews_at: DateTime<Utc>,
        charge: ChargeAmount,
        bills_by_invoice: bool,
    },
    TrialConverting {
        plan: BillingPlan,
        converts_at: DateTime<Utc>,
        charge: ChargeAmount,
        bills_by_invoice: bool,
        can_extend: bool,
        license: Option<ConvertingLicense>,
    },
    Limit {
        reached: bool,
        resource: LimitResource,
        count: u64,
        limit: u64,
        plan: BillingPlan,
        has_overage: bool,
    },
    Setup {
        steps: &'a [SetupLine],
        steps_left: usize,
        license_server: bool,
    },
}

/// The Issues one recipient's email lists: the alert's, the rest, and all of them.
#[derive(Default)]
pub(super) struct IssueLists {
    attention: Vec<IssueLine>,
    rest: Vec<IssueLine>,
    all: Vec<IssueLine>,
}

impl Rendered<'_> {
    /// The Issue lines `readable` admits, for an Issue email. Empty for any other email, which
    /// lists no Issue.
    pub(super) fn issue_lists(&self, readable: impl Fn(&Issue) -> bool) -> IssueLists {
        let Self::Issues { issues, .. } = self else {
            return IssueLists::default();
        };
        let mut lists = IssueLists::default();
        for issue in issues.iter().filter(|issue| readable(issue.issue)) {
            if issue.in_alert {
                lists.attention.push(issue.line.clone());
            } else {
                lists.rest.push(issue.line.clone());
            }
            lists.all.push(issue.line.clone());
        }
        lists
    }

    /// The email `user` gets, with `lists` the Issues they may read. `None` for an Issue email
    /// that would list none: an alert whose Issues they can't read, or a digest of none. A digest
    /// that carries an alert goes plain to a user who turned off Issue alerts, so they still get
    /// the digest they asked for.
    pub(super) fn email_for<'s>(
        &'s self,
        user: &User,
        lists: &'s IssueLists,
    ) -> Option<Box<dyn Email + 's>> {
        Some(match self {
            Self::Issues { digest: false, .. } => {
                if lists.attention.is_empty() {
                    return None;
                }
                Box::new(IssueAlert {
                    issues: &lists.attention,
                })
            }
            Self::Issues { digest: true, .. } => {
                if lists.all.is_empty() {
                    return None;
                }
                if lists.attention.is_empty()
                    || !user.base.email_settings.allows(EmailCategory::IssueAlerts)
                {
                    Box::new(IssueDigest {
                        attention: &[],
                        issues: &lists.all,
                    })
                } else {
                    Box::new(IssueDigest {
                        attention: &lists.attention,
                        issues: &lists.rest,
                    })
                }
            }
            Self::Terms(update) => Box::new(TermsUpdate { update }),
            Self::AirGap {
                plan,
                key_expires,
                renews_at,
                charge,
                bills_by_invoice,
            } => Box::new(AirgapExpiring {
                plan: *plan,
                key_expires,
                renews_at: *renews_at,
                charge: charge.clone(),
                bills_by_invoice: *bills_by_invoice,
            }),
            Self::Renewal {
                plan,
                renews_at,
                charge,
                bills_by_invoice,
            } => Box::new(AnnualRenewalReminder {
                plan: *plan,
                renews_at: *renews_at,
                charge: charge.clone(),
                bills_by_invoice: *bills_by_invoice,
            }),
            Self::TrialConverting {
                plan,
                converts_at,
                charge,
                bills_by_invoice,
                can_extend,
                license,
            } => Box::new(TrialConverting {
                plan: *plan,
                converts_at: *converts_at,
                charge: charge.clone(),
                bills_by_invoice: *bills_by_invoice,
                can_extend: *can_extend,
                license: *license,
            }),
            Self::Limit {
                reached: true,
                resource,
                count,
                limit,
                plan,
                has_overage,
            } => Box::new(PlanLimitReached {
                first_name: None,
                resource: *resource,
                current_count: *count,
                limit: *limit,
                plan: *plan,
                has_overage: *has_overage,
            }),
            Self::Limit {
                reached: false,
                resource,
                count,
                limit,
                plan,
                has_overage,
            } => Box::new(PlanLimitApproaching {
                first_name: None,
                resource: *resource,
                current_count: *count,
                limit: *limit,
                plan: *plan,
                has_overage: *has_overage,
            }),
            Self::Setup {
                steps,
                steps_left,
                license_server,
            } => Box::new(SetupDigest {
                steps,
                steps_left: *steps_left,
                license_server: *license_server,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        auth::{
            access::{AccessSet, Assignment},
            middleware::auth::AuthenticatedEntity,
        },
        email::messages::links,
        issues::types::IssuePriority,
        shared::storage::traits::Storable,
        users::r#impl::{base::UserBase, permissions::UserOrgPermissions},
    };
    use email_address::EmailAddress;
    use uuid::Uuid;

    fn rendered<'a>(issues: &'a [Issue], digest: bool) -> Rendered<'a> {
        Rendered::Issues {
            issues: issues
                .iter()
                .map(|issue| RenderedIssue {
                    line: IssueLine {
                        name: issue.title(),
                        about: None,
                        sentence: String::new(),
                        deadline: None,
                        priority: IssuePriority::Degraded,
                        category: issue.issue_category(),
                        chips: Vec::new(),
                        action: String::new(),
                        link: links::APP_ISSUES.to_string(),
                        tile: None,
                    },
                    issue,
                    in_alert: true,
                })
                .collect(),
            digest,
        }
    }

    /// A user holding `role`, on `site_ids` (every site for an Owner), in an org of `all_sites`.
    fn reader(
        role: UserOrgPermissions,
        site_ids: &[Uuid],
        all_sites: &[Uuid],
    ) -> AuthenticatedEntity {
        AuthenticatedEntity::User {
            user_id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            permissions: role,
            access: AccessSet::new(role, &Assignment::for_person(role, site_ids), all_sites),
            email: EmailAddress::new_unchecked("someone@example.test"),
            email_verified: true,
            terms_accepted_at: None,
        }
    }

    fn titles(lists: &IssueLists) -> Vec<String> {
        lists.all.iter().map(|line| line.name.clone()).collect()
    }

    /// An installer scoped to one site is sent that site's Issues and no Billing Issue; the owner
    /// is sent all of them.
    #[test]
    fn each_recipient_gets_the_issues_they_can_read() {
        let (site_a, site_b) = (Uuid::new_v4(), Uuid::new_v4());
        let site_issue = |site_id| Issue::SiteWithoutDaemon {
            site_id,
            name: "Branch".to_string(),
        };
        let issues = [
            site_issue(site_a),
            site_issue(site_b),
            Issue::BillingPastDue {},
        ];
        let email = rendered(&issues, true);
        let sites = [site_a, site_b];

        let installer = reader(UserOrgPermissions::Member, &[site_a], &sites);
        let lists = email.issue_lists(|issue| issue.readable_by(&installer));
        assert_eq!(lists.all.len(), 1);
        assert_eq!(titles(&lists), [issues[0].title()]);

        let owner = reader(UserOrgPermissions::Owner, &[], &sites);
        let lists = email.issue_lists(|issue| issue.readable_by(&owner));
        assert_eq!(lists.all.len(), issues.len());
    }

    /// A recipient who can read none of an email's Issues is sent nothing.
    #[test]
    fn a_recipient_who_can_read_none_gets_no_email() {
        let issues = [Issue::BillingPastDue {}];
        let installer = reader(UserOrgPermissions::Member, &[Uuid::new_v4()], &[]);
        let user = User::new(UserBase::default());
        for digest in [false, true] {
            let email = rendered(&issues, digest);
            let lists = email.issue_lists(|issue| issue.readable_by(&installer));
            assert!(email.email_for(&user, &lists).is_none());
        }
    }
}

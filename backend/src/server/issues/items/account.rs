//! The Account Issues' conditions: the org's billing on Scanopy Cloud, a license-plan org's own
//! server as Cloud sees it from its check-ins, and the server's license and release on a
//! self-hosted server. They replace the banners that didn't block the app, and
//! each condition is the one its banner showed on.

use chrono::{DateTime, Duration, Utc};

use super::IssueContext;
use crate::server::{
    billing::types::base::PlanStatus,
    github::latest_release::{AvailableUpgrade, upgrade_available},
    issues::types::Issue,
    license::{online::InstanceUsage, types::LicenseStatus},
    organizations::r#impl::base::Organization,
    release_notes::catalog::CHANGELOG_URL,
};

/// How many days before its user-visible expiry a license key is reported expiring.
const LICENSE_EXPIRING_DAYS: i64 = 7;

/// How many days before a Cloud plan's trial ends without a way to pay it is reported. The org
/// drops to Free when it ends. A license plan's trial is reported for its whole length, since the
/// server locks when it ends.
const TRIAL_ENDING_DAYS: i64 = 3;

/// The org's billing, as the Account Issues read it.
#[derive(Debug, Clone, Default)]
pub struct BillingFacts {
    /// This server is Scanopy Cloud, the only deployment that bills. Elsewhere `plan_status` and
    /// `can_pay` stay at whatever an earlier Stripe-enabled run left, so nothing reads them.
    pub cloud: bool,
    /// The org's plan is billed through Stripe ([`BillingPlan::is_stripe_managed`]).
    ///
    /// [`BillingPlan::is_stripe_managed`]: crate::server::billing::types::base::BillingPlan::is_stripe_managed
    pub stripe_managed: bool,
    /// The org's plan is a self-hosted license plan, whose server runs on the org's own machine.
    /// On Scanopy Cloud its Issues are the billing ones only.
    pub license_plan: bool,
    pub plan_status: Option<PlanStatus>,
    /// A card on file, or billing by invoice ([`Organization::can_pay`]).
    pub can_pay: bool,
    /// When the trial ends, if one is running.
    pub trial_end: Option<DateTime<Utc>>,
    /// When the subscription next renews, as Stripe last reported it.
    pub renews_at: Option<DateTime<Utc>>,
    /// A quote is out that the org hasn't accepted, so it is arranging payment by invoice. Only
    /// an org on a license plan can have one.
    pub pending_quote: bool,
}

/// What Scanopy Cloud knows of a license-plan org's own server, from its key's check-ins.
#[derive(Debug, Clone, Default)]
pub struct CloudLicenseFacts {
    /// The servers the key runs on against how many it covers: the count Settings > License
    /// shows.
    pub instances: InstanceUsage,
    /// The key's last check-in, once it is 7 days old and a check-in is still expected
    /// ([`Organization::license_silent_since`]).
    pub silent_since: Option<DateTime<Utc>>,
    /// The highest release a server reported at a check-in.
    pub server_version: Option<semver::Version>,
    /// The end of an air-gapped key's paid period, inside the 14 days its expiry email warns
    /// in ([`Organization::airgap_key_expiring`]).
    pub airgap_valid_through: Option<DateTime<Utc>>,
    /// The release Scanopy Cloud runs, the newest one out: the release email goes to license
    /// holders when Cloud starts running it.
    pub latest_release: Option<semver::Version>,
}

impl BillingFacts {
    /// `org`'s billing on a server that bills when `cloud`, before any quote is read.
    pub fn of(org: &Organization, cloud: bool) -> Self {
        Self {
            cloud,
            stripe_managed: org.base.plan.is_stripe_managed(),
            license_plan: org.base.plan.license_plan().is_some(),
            plan_status: org.base.plan_status,
            can_pay: org.can_pay(),
            trial_end: org.base.trial_end_date,
            renews_at: org.base.next_renewal_at,
            pending_quote: false,
        }
    }

    /// The card prompts' shared condition: a Stripe plan on a live subscription with no way to
    /// pay. A quote out is the other way being arranged.
    pub fn may_need_a_card(&self) -> bool {
        self.cloud
            && self.stripe_managed
            && matches!(
                self.plan_status,
                Some(PlanStatus::Trialing | PlanStatus::Active | PlanStatus::PastDue)
            )
            && !self.can_pay
    }

    /// A license-plan org on Scanopy Cloud, which reads its account's Issues and nothing else.
    pub fn account_only(&self) -> bool {
        self.cloud && self.license_plan
    }

    fn trialing_without_payment(&self) -> bool {
        self.cloud && self.plan_status == Some(PlanStatus::Trialing) && !self.can_pay
    }
}

/// The server's license, as the Account Issues read it. Present only on a licensed self-hosted
/// server, and only for a request: the sweep reads no server state.
#[derive(Debug, Clone)]
pub struct LicenseFacts {
    pub status: LicenseStatus,
    /// How many servers the key runs on against how many it covers, as of the last check-in.
    /// Online keys only.
    pub instances: Option<InstanceUsage>,
}

/// A Stripe plan on a live subscription with no way to pay. A trial without one is
/// [`trial_ending_items`]'s, and a past-due subscription is [`past_due_items`]'.
pub(super) fn missing_payment_items(ctx: &IssueContext) -> Vec<Issue> {
    let billing = &ctx.billing;
    let shows = billing.may_need_a_card()
        && !billing.pending_quote
        && !billing.trialing_without_payment()
        && billing.plan_status != Some(PlanStatus::PastDue);
    // A live subscription always carries its renewal date; without one there is no deadline to
    // report.
    match billing.renews_at {
        Some(renews_at) if shows => vec![Issue::MissingPaymentMethod { renews_at }],
        _ => Vec::new(),
    }
}

/// A trial with no way to pay: for its whole length on a license plan, and in its last
/// [`TRIAL_ENDING_DAYS`] days, counted in whole days rounded up, on a Cloud plan.
pub(super) fn trial_ending_items(ctx: &IssueContext) -> Vec<Issue> {
    let billing = &ctx.billing;
    let Some(trial_end) = billing.trial_end else {
        return Vec::new();
    };
    let left = trial_end - ctx.now;
    let days_left = if left <= Duration::zero() {
        0
    } else {
        // Whole days, rounded up: 2 days and an hour is 3.
        (left.num_seconds() + 86_399) / 86_400
    };
    if billing.trialing_without_payment()
        && !billing.pending_quote
        && (billing.license_plan || days_left <= TRIAL_ENDING_DAYS)
    {
        vec![Issue::TrialEndingWithoutPayment { trial_end }]
    } else {
        Vec::new()
    }
}

pub(super) fn past_due_items(ctx: &IssueContext) -> Vec<Issue> {
    if ctx.billing.cloud && ctx.billing.plan_status == Some(PlanStatus::PastDue) {
        vec![Issue::BillingPastDue {}]
    } else {
        Vec::new()
    }
}

/// The key's paid period and hard expiry, for a valid key.
fn license_dates(status: &LicenseStatus) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let LicenseStatus::Valid(claims) = status else {
        return None;
    };
    Some((
        status.valid_through()?,
        DateTime::from_timestamp(claims.exp, 0)?,
    ))
}

/// A valid key outside its grace period whose user-visible expiry date is at most
/// [`LICENSE_EXPIRING_DAYS`] away. The date counts from its midnight UTC, as the UI shows it.
pub(super) fn license_expiring_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(license) = &ctx.license else {
        return Vec::new();
    };
    let LicenseStatus::Valid(claims) = &license.status else {
        return Vec::new();
    };
    if license.status.in_grace_period_at(ctx.now.timestamp()) {
        return Vec::new();
    }
    let Some(intended) = DateTime::from_timestamp(claims.intended_exp, 0) else {
        return Vec::new();
    };
    let intended_day = intended
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|midnight| midnight.and_utc());
    let approaching = intended_day.is_some_and(|day| {
        let until = day - ctx.now;
        until >= Duration::zero() && until <= Duration::days(LICENSE_EXPIRING_DAYS)
    });
    match license_dates(&license.status) {
        Some((valid_through, lockout_at)) if approaching => vec![Issue::LicenseExpiring {
            valid_through,
            lockout_at,
        }],
        _ => Vec::new(),
    }
}

/// A valid key past its user-visible expiry and not yet past its hard one.
pub(super) fn license_grace_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(license) = &ctx.license else {
        return Vec::new();
    };
    if !license.status.in_grace_period_at(ctx.now.timestamp()) {
        return Vec::new();
    }
    match license_dates(&license.status) {
        Some((valid_through, lockout_at)) => vec![Issue::LicenseGrace {
            valid_through,
            lockout_at,
        }],
        None => Vec::new(),
    }
}

/// A key active on more production servers than it covers, or else more non-production ones.
/// On a self-hosted server, from its last check-in, and not for an invalid key, whose server is
/// locked and says so. On Scanopy Cloud, from the check-ins Cloud recorded for a license-plan
/// org, where its servers are deleted to free a slot.
pub(super) fn instance_limit_items(ctx: &IssueContext) -> Vec<Issue> {
    let usage = match &ctx.license {
        Some(license) if matches!(license.status, LicenseStatus::Invalid(_)) => None,
        Some(license) => license.instances,
        None => ctx.cloud_license.as_ref().map(|facts| facts.instances),
    };
    let Some(usage) = usage else {
        return Vec::new();
    };
    let over = |active: u32, limit: Option<u32>| {
        limit
            .filter(|&limit| active > limit)
            .map(|limit| Issue::LicenseInstanceLimit { active, limit })
    };
    over(usage.active, usage.limit)
        .or_else(|| over(usage.non_production_active, usage.non_production_limit))
        .into_iter()
        .collect()
}

/// A license-plan org's online key no server has checked in with for 7 days, read on Scanopy
/// Cloud. The next check-in clears it.
pub(super) fn server_silent_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(facts) = &ctx.cloud_license else {
        return Vec::new();
    };
    facts
        .silent_since
        .map(|last_check_in_at| Issue::LicenseServerSilent {
            last_check_in_at,
            server_version: facts.server_version.as_ref().map(ToString::to_string),
        })
        .into_iter()
        .collect()
}

/// A license-plan org's air-gapped key in the 14 days before its paid period ends, read on
/// Scanopy Cloud.
pub(super) fn airgap_expiring_items(ctx: &IssueContext) -> Vec<Issue> {
    ctx.cloud_license
        .as_ref()
        .and_then(|facts| facts.airgap_valid_through)
        .map(|valid_through| Issue::AirGappedKeyExpiring { valid_through })
        .into_iter()
        .collect()
}

/// A license-plan org's server that reported an older release than the one Scanopy Cloud runs,
/// compared the way a self-hosted server compares its release check's answer.
pub(super) fn server_outdated_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(facts) = &ctx.cloud_license else {
        return Vec::new();
    };
    let (Some(running), Some(latest)) = (&facts.server_version, &facts.latest_release) else {
        return Vec::new();
    };
    if !upgrade_available(running, latest) {
        return Vec::new();
    }
    vec![Issue::LicensedServerOutdated {
        server_version: running.clone(),
        version: latest.clone(),
        release_notes_url: format!("{CHANGELOG_URL}/v{latest}"),
    }]
}

/// A newer release than this server's, which a self-hosted server learns from its release check.
pub(super) fn upgrade_items(ctx: &IssueContext) -> Vec<Issue> {
    ctx.available_upgrade
        .iter()
        .map(
            |AvailableUpgrade {
                 version,
                 release_notes_url,
             }| Issue::UpgradeAvailable {
                version: version.clone(),
                release_notes_url: release_notes_url.clone(),
            },
        )
        .collect()
}

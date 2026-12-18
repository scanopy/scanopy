//! The Account Issues' conditions: the org's billing on Scanopy Cloud, a license-plan org's
//! servers as Cloud records them, and the server's license and release on a
//! self-hosted server. They replace the banners that didn't block the app, and
//! each condition is the one its banner showed on.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::IssueContext;
use crate::server::{
    billing::types::base::PlanStatus,
    github::latest_release::AvailableUpgrade,
    issues::types::Issue,
    license::{online::InstanceUsage, types::LicenseStatus},
    organizations::r#impl::base::Organization,
    servers::r#impl::health::ServerHealth,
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

/// A license-plan org's server as the Issues list reads it, on Scanopy Cloud.
#[derive(Debug, Clone)]
pub struct IssueServer {
    pub id: Uuid,
    pub name: String,
    pub health: ServerHealth,
    /// When the server's last entitlement runs out: the date recorded at its check-in, else the
    /// org's paid-through date plus the buffer and grace days.
    pub lockout_at: Option<DateTime<Utc>>,
    /// When the setup form created the server.
    pub created_at: DateTime<Utc>,
}

/// What Scanopy Cloud knows of a license-plan org's servers.
#[derive(Debug, Clone, Default)]
pub struct CloudLicenseFacts {
    /// Every server the org set up or that checked in with its key.
    pub servers: Vec<IssueServer>,
    /// Whether the org's InstallServer Setup step is done without reading its servers
    /// ([`Organization::install_server_step_done`]). Until a server runs, the step shows the first
    /// server's state in place of its ServerHealth Issue.
    pub install_server_step_done: bool,
    /// The end of an air-gapped key's paid period, inside the 14 days its expiry email warns
    /// in ([`Organization::airgap_key_expiring`]).
    pub airgap_valid_through: Option<DateTime<Utc>>,
    /// The org pays by sent invoice, so its renewal invoice is sent when the air-gapped key runs
    /// out, and the renewed key runs until 30 days after that invoice's due date.
    pub bills_by_invoice: bool,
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
/// server, for a request and the sweep alike.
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

/// A trial with no way to pay and no quote out: for its whole length on a license plan, and in
/// its last [`TRIAL_ENDING_DAYS`] days, counted in whole days rounded up, on a Cloud plan.
pub(super) fn trial_ending_items(ctx: &IssueContext) -> Vec<Issue> {
    trial_end_without_payment(ctx)
        .filter(|_| !ctx.billing.pending_quote)
        .map(|trial_end| Issue::TrialEndingWithoutPayment { trial_end })
        .into_iter()
        .collect()
}

/// [`trial_ending_items`] with a quote out, whose fix is accepting the quote on Billing.
pub(super) fn trial_ending_with_quote_items(ctx: &IssueContext) -> Vec<Issue> {
    trial_end_without_payment(ctx)
        .filter(|_| ctx.billing.pending_quote)
        .map(|trial_end| Issue::TrialEndingWithQuote { trial_end })
        .into_iter()
        .collect()
}

/// When a trial with no way to pay ends, while the trial-ending Issues show it.
fn trial_end_without_payment(ctx: &IssueContext) -> Option<DateTime<Utc>> {
    let billing = &ctx.billing;
    let trial_end = billing.trial_end?;
    let left = trial_end - ctx.now;
    let days_left = if left <= Duration::zero() {
        0
    } else {
        // Whole days, rounded up: 2 days and an hour is 3.
        (left.num_seconds() + 86_399) / 86_400
    };
    (billing.trialing_without_payment() && (billing.license_plan || days_left <= TRIAL_ENDING_DAYS))
        .then_some(trial_end)
}

pub(super) fn past_due_items(ctx: &IssueContext) -> Vec<Issue> {
    if ctx.billing.cloud && ctx.billing.plan_status == Some(PlanStatus::PastDue) {
        vec![Issue::BillingPastDue {}]
    } else {
        Vec::new()
    }
}

/// A valid key whose expiry is at most [`LICENSE_EXPIRING_DAYS`] away, or already passed while its
/// grace period runs. The expiry counts from its midnight UTC, as the UI shows it.
pub(super) fn license_expiring_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(license) = &ctx.license else {
        return Vec::new();
    };
    let LicenseStatus::Valid(claims) = &license.status else {
        return Vec::new();
    };
    let (Some(expires_at), Some(lockout_at)) = (
        DateTime::from_timestamp(claims.intended_exp, 0),
        DateTime::from_timestamp(claims.exp, 0),
    ) else {
        return Vec::new();
    };
    let in_grace = license.status.in_grace_period_at(ctx.now.timestamp());
    let approaching = expires_at
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .is_some_and(|midnight| {
            let until = midnight.and_utc() - ctx.now;
            until >= Duration::zero() && until <= Duration::days(LICENSE_EXPIRING_DAYS)
        });
    if in_grace || approaching {
        vec![Issue::LicenseExpiring {
            expires_at,
            lockout_at,
        }]
    } else {
        Vec::new()
    }
}

/// A key active on more production servers than it covers, or else more non-production ones, on
/// a self-hosted server, from its last check-in. Not for an invalid key, whose server is locked
/// and says so. Scanopy Cloud raises a ServerHealth Issue on each server past the limit instead.
pub(super) fn instance_limit_items(ctx: &IssueContext) -> Vec<Issue> {
    let usage = match &ctx.license {
        Some(license) if matches!(license.status, LicenseStatus::Invalid(_)) => None,
        Some(license) => license.instances,
        None => None,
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

/// How long a server set up in the form may go without finishing its install before it raises an
/// Issue: the setup sweep's Stuck threshold. A failed install raises one at once.
const INSTALL_GRACE: chrono::Duration = chrono::Duration::hours(24);

/// A license-plan org's server whose status needs someone to act, read on Scanopy Cloud.
pub(super) fn server_health_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(facts) = &ctx.cloud_license else {
        return Vec::new();
    };
    // The org's first server, before any has run, shows its state on the InstallServer step.
    let pending = ServerHealth::pending_first_server(
        facts.install_server_step_done,
        facts.servers.iter().map(|s| (s.id, s.created_at, s.health)),
    );
    facts
        .servers
        .iter()
        .filter(|server| server.health.needs_action() && pending != Some(server.id))
        .filter(|server| {
            !matches!(
                server.health,
                ServerHealth::Installing | ServerHealth::AwaitingConnection
            ) || ctx.now - server.created_at >= INSTALL_GRACE
        })
        .map(|server| Issue::ServerHealth {
            server_id: server.id,
            name: server.name.clone(),
            health: server.health,
            lockout_at: (server.health == ServerHealth::NotCheckingIn)
                .then_some(server.lockout_at)
                .flatten(),
        })
        .collect()
}

/// A license-plan org's air-gapped key in the 14 days before its paid period ends, read on
/// Scanopy Cloud.
pub(super) fn airgap_expiring_items(ctx: &IssueContext) -> Vec<Issue> {
    ctx.cloud_license
        .as_ref()
        .filter(|facts| !facts.bills_by_invoice)
        .and_then(|facts| facts.airgap_valid_through)
        .map(|valid_through| Issue::AirGappedKeyExpiring { valid_through })
        .into_iter()
        .collect()
}

/// [`airgap_expiring_items`] for an org that pays by invoice.
pub(super) fn airgap_renewal_invoice_items(ctx: &IssueContext) -> Vec<Issue> {
    ctx.cloud_license
        .as_ref()
        .filter(|facts| facts.bills_by_invoice)
        .and_then(|facts| facts.airgap_valid_through)
        .map(|valid_through| Issue::AirGappedRenewalInvoice { valid_through })
        .into_iter()
        .collect()
}

/// A newer release than the server runs, which a self-hosted server learns from its release check.
/// Scanopy Cloud raises a ServerHealth Issue on each outdated server instead.
pub(super) fn upgrade_items(ctx: &IssueContext) -> Vec<Issue> {
    if let Some(AvailableUpgrade {
        version,
        release_notes_url,
    }) = &ctx.available_upgrade
    {
        let Ok(server_version) = semver::Version::parse(crate::server::openapi::SERVER_VERSION)
        else {
            return Vec::new();
        };
        return vec![Issue::UpgradeAvailable {
            server_version,
            version: version.clone(),
            release_notes_url: release_notes_url.clone(),
        }];
    }
    Vec::new()
}

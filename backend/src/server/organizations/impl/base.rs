use chrono::{DateTime, Utc};
use semver::Version;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt::Display;
use strum::{Display, IntoStaticStr};
use strum_macros::EnumIter;
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use super::stored_list::StoredList;
use crate::server::shared::types::api::{
    deserialize_lenient_option, deserialize_lenient_or_default,
};
use crate::server::{
    billing::types::base::{BillingPlan, PlanStatus},
    license::{online::InstanceUsage, operation::LicenseOperation},
    organizations::r#impl::intent::SignupIntent,
    servers::{
        r#impl::slots::InstanceLimits,
        service::{CheckIn, RecordedCheckIn},
    },
    setup::types::SetupItemDiscriminants,
    shared::{
        entities::ChangeTriggersTopologyStaleness,
        types::{
            Color, Icon,
            metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
        },
    },
};

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Default,
    EnumIter,
    ToSchema,
    IntoStaticStr,
    Display,
)]
/// Declaration order is the order the signup step lists the options in.
#[serde(rename_all = "lowercase")]
pub enum UseCase {
    #[serde(rename = "internal_it", alias = "company")]
    InternalIt,
    Msp,
    Homelab,
    #[default]
    Other,
}

/// The use cases a signup can pick. `UseCase::Other` is no longer offered, but orgs that stored it
/// keep it, so `UseCase` still holds it and this type leaves it out: a signup request naming
/// "other" fails to deserialize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OnboardingUseCase {
    #[serde(rename = "internal_it")]
    InternalIt,
    Msp,
    Homelab,
}

impl From<OnboardingUseCase> for UseCase {
    fn from(use_case: OnboardingUseCase) -> Self {
        match use_case {
            OnboardingUseCase::InternalIt => UseCase::InternalIt,
            OnboardingUseCase::Msp => UseCase::Msp,
            OnboardingUseCase::Homelab => UseCase::Homelab,
        }
    }
}

impl TryFrom<UseCase> for OnboardingUseCase {
    type Error = ();

    fn try_from(use_case: UseCase) -> Result<Self, ()> {
        match use_case {
            UseCase::InternalIt => Ok(OnboardingUseCase::InternalIt),
            UseCase::Msp => Ok(OnboardingUseCase::Msp),
            UseCase::Homelab => Ok(OnboardingUseCase::Homelab),
            UseCase::Other => Err(()),
        }
    }
}

impl UseCase {
    /// Whether the signup step offers this use case.
    pub fn is_offered(&self) -> bool {
        OnboardingUseCase::try_from(*self).is_ok()
    }

    /// The Setup items only an org with this use case lists. They sit after the daemon, the first
    /// scan and the topology, as an intent's do: an MSP names its clients.
    pub fn setup_items(self) -> &'static [SetupItemDiscriminants] {
        match self {
            Self::Msp => &[SetupItemDiscriminants::ClientTags],
            Self::InternalIt | Self::Homelab | Self::Other => &[],
        }
    }
}

impl HasId for UseCase {
    /// The stored value, which the signup step's options are keyed by.
    fn id(&self) -> &'static str {
        match self {
            UseCase::Homelab => "homelab",
            UseCase::InternalIt => "internal_it",
            UseCase::Msp => "msp",
            UseCase::Other => "other",
        }
    }
}

impl EntityMetadataProvider for UseCase {
    fn color(&self) -> Color {
        match self {
            UseCase::InternalIt => Color::Blue,
            UseCase::Msp => Color::Purple,
            UseCase::Homelab => Color::Green,
            UseCase::Other => Color::Gray,
        }
    }

    fn icon(&self) -> Icon {
        match self {
            UseCase::InternalIt => Icon::Building2,
            UseCase::Msp => Icon::Users,
            UseCase::Homelab => Icon::House,
            UseCase::Other => Icon::MessageCircle,
        }
    }
}

/// The signup step's wording: whose network the org documents.
impl TypeMetadataProvider for UseCase {
    fn name(&self) -> &'static str {
        match self {
            UseCase::InternalIt => "My employer's",
            UseCase::Msp => "My clients'",
            UseCase::Homelab => "My own",
            UseCase::Other => "Something else",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            UseCase::InternalIt => "I work in IT or operations at a company, school or public body",
            UseCase::Msp => "I manage networks for other organizations",
            UseCase::Homelab => "A home network or lab",
            UseCase::Other => "",
        }
    }

    /// `offered` is false for a use case only stored orgs hold, so the signup step leaves it out
    /// while an org that has it still displays.
    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "offered": self.is_offered() })
    }
}

/// Deserialize UseCase from an Option<String>, mapping null to UseCase::Other.
fn deserialize_use_case_from_option<'de, D>(deserializer: D) -> Result<UseCase, D::Error>
where
    D: Deserializer<'de>,
{
    let opt: Option<String> = Option::deserialize(deserializer)?;
    match opt.as_deref() {
        Some("homelab") => Ok(UseCase::Homelab),
        Some("internal_it") | Some("company") => Ok(UseCase::InternalIt),
        Some("msp") => Ok(UseCase::Msp),
        Some("other") => Ok(UseCase::Other),
        _ => Ok(UseCase::Other),
    }
}

/// How far an org's count of one resource is into its plan's limit, and so the last plan-limit
/// email it was sent for that resource. Declaration order is severity.
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub enum LimitNotificationLevel {
    #[default]
    None,
    Approaching,
    Reached,
}

/// Per-organization notification bookkeeping stored in the `notifications`
/// JSONB column: the plan-limit and license ratchets, and the Setup and Issue sweeps'
/// bookkeeping. Internal (never on the API). A list keeps the entries this build can't parse
/// ([`StoredList`]), and a field whose type can gain variants reads one it can't parse as its
/// default, so a value from a newer build never empties the Setup and Issue bookkeeping.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, Hash)]
pub struct OrgNotifications {
    #[serde(default, deserialize_with = "deserialize_lenient_or_default")]
    pub hosts: LimitNotificationLevel,
    #[serde(default, deserialize_with = "deserialize_lenient_or_default")]
    pub sites: LimitNotificationLevel,
    #[serde(default, deserialize_with = "deserialize_lenient_or_default")]
    pub seats: LimitNotificationLevel,
    /// The `license_paid_through` an air-gapped organization has already been
    /// warned about. The warning goes out once per licence period; a renewal
    /// moves the date, so the next period's warning sends. `None` until the
    /// first one.
    #[serde(default)]
    pub airgap_expiry_notified_through: Option<DateTime<Utc>>,
    /// The renewal date the annual renewal reminder last named. It goes out once per renewal; a
    /// renewal moves `next_renewal_at`, so the next year's reminder sends. `None` until the first.
    #[serde(default)]
    pub renewal_reminder_sent_for: Option<DateTime<Utc>>,
    /// The trial end the first-charge notice last named. It goes out once per trial end, so an
    /// extended trial gets a new notice. `None` until the first.
    #[serde(default)]
    pub trial_notice_sent_for: Option<DateTime<Utc>>,
    /// The failed payment last reported, and emailed. Stripe can send the same failure again,
    /// which reports nothing. `None` until the first.
    #[serde(default, deserialize_with = "deserialize_lenient_option")]
    pub failed_payment_reported: Option<crate::server::billing::types::base::FailedPayment>,
    /// The `license_checkin_at` already reported as the last check-in before a
    /// silence. Reported once per silence; the next check-in moves
    /// `license_checkin_at` off it, which re-arms the report and marks the key
    /// as resumed. `None` until the first silence.
    #[serde(default)]
    pub license_silence_reported_for: Option<DateTime<Utc>>,
    /// Whether the org's online key is reported as running on more server
    /// instances than it covers. Set when a check-in first finds it over the
    /// limit and cleared once it is back within, so the report goes out once
    /// per overrun.
    #[serde(default)]
    pub license_over_instance_limit: bool,
    /// The steps the hourly Setup sweep last saw open on the org's Setup list, each with
    /// when the sweep first saw it. A step that clears leaves the list.
    #[serde(default)]
    pub setup_items_open: StoredList<crate::server::setup::types::OpenSetupItem>,
    /// The steps already reported as stuck. Never pruned, so each step is reported once per org.
    #[serde(default)]
    pub setup_items_reported: StoredList<crate::server::setup::types::SetupItemDiscriminants>,
    /// The Issues the hourly Issue sweep last saw open, each with when the sweep first saw it. An
    /// Issue that clears leaves the list.
    #[serde(default)]
    pub issues_open: StoredList<crate::server::issues::types::OpenIssue>,
    /// The Issues reported as stuck, kept while open and for their priority's re-email cooldown
    /// after they clear.
    #[serde(default)]
    pub issues_reported: StoredList<crate::server::issues::types::ReportedIssue>,
    /// When the email dispatcher last claimed the weekly Issue digest. The next one is due 7 days
    /// later, on a dispatch pass that finds an Issue open. `None` until the first one.
    #[serde(default)]
    pub issue_digest_sent_at: Option<DateTime<Utc>>,
    /// When the email dispatcher last claimed the weekly Setup digest. The next one is due 7 days
    /// later, while a step it lists is still open. `None` until the first one.
    #[serde(default)]
    pub setup_digest_sent_at: Option<DateTime<Utc>>,
    /// The deletion notices sent while none of the org's users has signed in. `None` until the
    /// first notice, and again once a user signs in.
    #[serde(default, deserialize_with = "deserialize_lenient_option")]
    pub inactivity_notices: Option<super::inactivity::InactivityNotices>,
}

#[derive(
    Debug, Clone, Serialize, Validate, Deserialize, Default, PartialEq, Eq, Hash, ToSchema,
)]
pub struct OrganizationBase {
    /// Stripe customer ID - internal, not exposed to API
    #[serde(skip)]
    pub stripe_customer_id: Option<String>,
    /// Human-facing name for this organization.
    #[validate(length(min = 0, max = 100))]
    pub name: String,
    /// The plan this organization is on.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only, required)]
    pub plan: BillingPlan,
    /// Current billing state of that plan.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only, required)]
    pub plan_status: Option<PlanStatus>,
    /// The Setup item types the org has finished or dismissed.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored",
        serialize_with = "super::stored_list::serialize_known"
    )]
    #[schema(read_only, required, value_type = Vec<SetupItemDiscriminants>)]
    pub setup: StoredList<SetupItemDiscriminants>,
    /// Whether a payment method is on file.
    #[serde(default)]
    #[schema(read_only)]
    pub has_payment_method: bool,
    /// Whether the subscription is billed by sent invoice, against a purchase
    /// order. Such an org has no card, so this is the other half of "can this
    /// org pay?" — see [`Organization::can_pay`].
    #[serde(default)]
    #[schema(read_only)]
    pub bills_by_invoice: bool,
    /// When the free trial ends, if one is running.
    #[serde(default)]
    #[schema(read_only)]
    pub trial_end_date: Option<DateTime<Utc>>,
    /// Most recent `Paused` billing event's timestamp; powers the 6-month
    /// rolling pause cooldown.
    #[serde(default)]
    #[schema(read_only)]
    pub last_paused_at: Option<DateTime<Utc>>,
    /// Whether the org has used its one-time trial-extend perk.
    #[serde(default)]
    #[schema(read_only)]
    pub trial_extended_used: bool,
    /// Most recent downgrade event timestamp (paid→cheaper, or paid→cancelled);
    /// powers the 14-day downgrade banner.
    #[serde(default)]
    #[schema(read_only)]
    pub last_downgrade_at: Option<DateTime<Utc>>,
    /// Plan downgraded from at `last_downgrade_at`; pairs with the timestamp
    /// so the banner can render "you downgraded from Pro".
    #[serde(default)]
    #[schema(read_only)]
    pub last_downgrade_from_plan: Option<BillingPlan>,
    /// Most recent save-offer-discount application. NULL = never. Drives the
    /// once-per-org eligibility check in `apply_discount_save_offer` and
    /// hides the Discount panel on the cancel modal for any return visit.
    #[serde(default)]
    #[schema(read_only)]
    pub last_discount_at: Option<DateTime<Utc>>,
    /// Percent off the currently-active save-offer discount applies. Read
    /// live by the BillingTab chip so a future coupon swap renders the new
    /// value without a code change.
    #[serde(default)]
    #[schema(read_only)]
    pub discount_save_offer_percent_off: Option<i64>,
    /// When the currently-active save-offer discount window expires. The
    /// BillingTab chip renders only while `> now()`; expiry needs no
    /// cleanup job.
    #[serde(default)]
    #[schema(read_only)]
    pub discount_save_offer_active_until: Option<DateTime<Utc>>,
    /// Stripe `subscription.items.data[0].current_period_end`, mirrored on
    /// every billing event that re-anchors the period (checkout, trial start
    /// / end, plan change, renewal, pause/resume, reactivate). Cleared by
    /// SubscriptionCancelled. Powers the "Next renewal on …" line in
    /// BillingPlanModal; the UI interprets the value based on plan_status
    /// (hide for paused/cancelled/past_due where the stored value can be
    /// stale or meaningless).
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub next_renewal_at: Option<DateTime<Utc>>,
    /// Latest entitlement an online license key fetched from Scanopy Cloud.
    /// Instance-level: every org row holds the same value. It works as an
    /// offline key until it expires, so it is never read from or written to
    /// the API.
    #[serde(skip)]
    pub license_entitlement: Option<String>,
    /// When Scanopy Cloud last answered this instance's license check-in.
    #[serde(skip)]
    pub license_entitlement_at: Option<DateTime<Utc>>,
    /// Per-org notification bookkeeping ([`OrgNotifications`]).
    #[serde(default, skip_serializing)]
    pub notifications: OrgNotifications,
    /// Use case selection (homelab, company, msp, other)
    #[serde(default, deserialize_with = "deserialize_use_case_from_option")]
    pub use_case: UseCase,
    /// What the signup typed for "Something else" as the use case. `None` for any other use
    /// case, and for orgs created before it was asked.
    #[serde(default)]
    pub use_case_other: Option<String>,
    /// What the signup wants Scanopy to do. `None` when never asked (orgs created before the
    /// question, invites); empty when the signup skipped it.
    #[serde(default)]
    pub intents: Option<Vec<SignupIntent>>,
    /// What the signup typed for "Something else" as an intent.
    #[serde(default)]
    pub intent_other: Option<String>,
    /// When the org's self-hosted license is paid through: the trial end
    /// during a self-hosted trial, then the end of the last paid invoice's
    /// service period. While a sent invoice is unpaid, its due date plus a
    /// grace window. License keys and entitlements expire 7 days later.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub license_paid_through: Option<DateTime<Utc>>,
    /// Last time a self-hosted server fetched an entitlement with this org's
    /// online license key.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub license_checkin_at: Option<DateTime<Utc>>,
    /// Version embedded in online license keys - internal, not exposed to API.
    /// Rotating the key increments it, retiring every earlier key.
    #[serde(skip)]
    pub license_key_version: i64,
    /// `iat` embedded in this org's online license key. Held so re-minting
    /// returns a byte-identical key rather than a new string each time; set on
    /// first issue and moved on rotation. Not key material.
    #[serde(skip)]
    pub license_key_issued_at: Option<DateTime<Utc>>,
    /// Which license key this org currently has issued - internal, not exposed
    /// to API. `None` reads as online. Switching retires the previous key.
    #[serde(skip)]
    pub license_key_type: Option<crate::server::license::types::LicenseKeyType>,
    /// Highest server version a check-in with this org's online key has
    /// reported - internal, not exposed to API. Several servers can share a
    /// key, so it only ever rises. `None` until a server new enough to send
    /// its version checks in.
    #[serde(skip)]
    pub license_server_version: Option<Version>,
    /// Start of the earliest license period an open send-invoice invoice
    /// bills for - internal, not exposed to API. Set by `InvoiceIssued`,
    /// cleared when that invoice is paid or voided. While it is set,
    /// `license_paid_through` holds the invoice's provisional date, which an
    /// air-gapped key minted once the subscription is past due does not reach
    /// ([`Organization::air_gapped_key_paid_through`]).
    #[serde(skip)]
    pub license_unpaid_from: Option<DateTime<Utc>>,
    /// The date this org's air-gapped key stays current until, or `None` when
    /// it holds an online key or that date has passed.
    ///
    /// Computed on read from `license_key_type`, `license_paid_through` and
    /// `license_unpaid_from`, never stored. It carries the one fact the UI needs, that the org cannot
    /// change plan yet, without exposing `license_key_type`, which stays
    /// internal. See [`Organization::air_gapped_key_current_until`].
    #[serde(default)]
    #[schema(read_only)]
    pub air_gapped_key_current_until: Option<DateTime<Utc>>,
}

#[derive(
    Debug, Clone, Validate, Serialize, Deserialize, PartialEq, Eq, Hash, Default, ToSchema,
)]
pub struct Organization {
    /// Server-assigned unique identifier.
    #[serde(default)]
    #[schema(read_only, required)]
    pub id: Uuid,
    /// When this record was first created.
    #[serde(default)]
    #[schema(read_only, required)]
    pub created_at: DateTime<Utc>,
    /// When this record was last modified.
    #[serde(default)]
    #[schema(read_only, required)]
    pub updated_at: DateTime<Utc>,
    #[serde(flatten)]
    #[validate(nested)]
    pub base: OrganizationBase,
}

impl Organization {
    /// Whether the org has finished or dismissed this Setup item type.
    pub fn has_setup(&self, item_type: SetupItemDiscriminants) -> bool {
        self.base.setup.contains(&item_type)
    }

    /// Whether a license-plan org's InstallServer step is done without reading its servers:
    /// recorded, or its key has checked in.
    pub fn install_server_step_done(&self) -> bool {
        self.has_setup(SetupItemDiscriminants::InstallServer)
            || self.base.license_checkin_at.is_some()
    }

    /// Whether a server runs on the org's license key. An online key shows a server by its
    /// check-in. An offline key never checks in, so its org counts as running one.
    pub fn runs_a_licensed_server(&self) -> bool {
        self.base.license_checkin_at.is_some()
            || self.base.license_key_type
                == Some(crate::server::license::types::LicenseKeyType::Offline)
    }

    /// Whether the org has a way to pay its next invoice: a card on file, or a
    /// subscription billed by sent invoice. Payment prompts and the paths that
    /// check Stripe for a card both read this, so neither asks an
    /// invoice-billed customer for a card.
    pub fn can_pay(&self) -> bool {
        self.base.has_payment_method || self.base.bills_by_invoice
    }

    /// Whether the org's subscription has ended without a paid plan being
    /// chosen since. The org keeps the plan it lapsed from; the billing
    /// middleware, the discovery scheduler and daemon work handout all read
    /// this so a lapsed org is read-only in one consistent way.
    pub fn is_lapsed(&self) -> bool {
        self.base.plan.is_stripe_managed()
            && self.base.plan_status
                == Some(crate::server::billing::types::base::PlanStatus::Cancelled)
    }

    /// Whether the org holds a paid subscription now, in any state but lapsed: the one the plan
    /// picker changes in place rather than replacing.
    pub fn has_live_subscription(&self) -> bool {
        self.base.plan_status.is_some() && !self.base.plan.is_free() && !self.is_lapsed()
    }

    /// Whether the org can start a trial: it has never trialed and never held a paid
    /// subscription, cloud or license. A cloud plan that ended lands on Free with
    /// `last_downgrade_from_plan` set; a license plan that ended keeps its plan and a status.
    /// The plan picker, the first license key and the app's trial offers all follow this.
    pub fn trial_available(&self) -> bool {
        let held_paid_plan = (self.base.plan_status.is_some() && !self.base.plan.is_free())
            || self.base.last_downgrade_from_plan.is_some();
        self.base.trial_end_date.is_none() && !held_paid_plan
    }

    /// Whether the org is inside its trial at `now`. A trial with a cancellation scheduled is
    /// still a trial (Stripe keeps it `trialing`; we mirror `cancel_at` as `PendingCancellation`),
    /// so a plan switch keeps it running and still owes a card for a cloud plan.
    pub fn is_in_trial(&self, now: DateTime<Utc>) -> bool {
        use crate::server::billing::types::base::PlanStatus;
        matches!(
            self.base.plan_status,
            Some(PlanStatus::Trialing) | Some(PlanStatus::PendingCancellation)
        ) && self.base.trial_end_date.is_some_and(|end| end > now)
    }

    /// Whether the org gets no new discovery: it is lapsed, or it is a Scanopy Cloud org on a
    /// self-hosted license plan, whose app is closed beyond Settings and whose scans belong on
    /// its own server. Schedules and daemons stay configured, so landing on a live cloud plan
    /// resumes them. The discovery scheduler and daemon work handout both read this.
    pub fn discovery_paused(&self, deployment_type: crate::server::config::DeploymentType) -> bool {
        self.is_lapsed()
            || (!deployment_type.is_self_hosted() && self.base.plan.license_plan().is_some())
    }

    /// The org has been issued a license key. Every issue since 2026-09-16 sets the stamp (the
    /// first online mint, a switch of key type, a rotation). Keys minted before then left no
    /// stamp, so a stored key type, a rotated version or a check-in also shows one was issued.
    pub fn has_issued_license_key(&self) -> bool {
        self.base.license_key_issued_at.is_some()
            || self.base.license_key_type.is_some()
            || self.base.license_key_version > 0
            || self.base.license_checkin_at.is_some()
    }

    /// The paid-through date an air-gapped key minted now carries, given
    /// `unpaid_from`, the start of the earliest period an open invoice bills
    /// for. While an invoice is open, `license_paid_through` holds its
    /// provisional date (due date plus `INVOICE_PAYMENT_GRACE_DAYS`), the same
    /// date an online key's entitlement runs to, so an invoice that isn't
    /// overdue yet gets a key to that date. Once the subscription is past due,
    /// a key cannot be taken back after it is minted, so a new one stops where
    /// the unpaid period starts. The mint passes Stripe's value;
    /// [`Self::air_gapped_key_current_until`] and
    /// [`Self::airgap_key_expiring`] pass the row's `license_unpaid_from`.
    pub fn air_gapped_key_paid_through(
        &self,
        unpaid_from: Option<DateTime<Utc>>,
    ) -> Option<DateTime<Utc>> {
        match (self.base.license_paid_through, unpaid_from) {
            (Some(paid_through), Some(unpaid_from))
                if self.base.plan_status == Some(PlanStatus::PastDue) =>
            {
                Some(paid_through.min(unpaid_from))
            }
            (paid_through, _) => paid_through,
        }
    }

    /// The date an air-gapped key stays current until, when the org holds one.
    ///
    /// An air-gapped key validates offline and carries its own expiry, so
    /// while this is `Some` the organization is committed to the plan it
    /// bought: it cannot switch back to an online key, and it cannot move to
    /// another license plan ([`Self::air_gapped_plan_change_blocked_until`]).
    /// Both refusals read this, so the two rules cannot drift apart. It is the
    /// date the key itself carries, so an open invoice does not hold the org
    /// past its key.
    pub fn air_gapped_key_current_until(&self) -> Option<DateTime<Utc>> {
        let paid_through = self.air_gapped_key_paid_through(self.base.license_unpaid_from)?;
        (self.base.license_key_type == Some(crate::server::license::types::LicenseKeyType::Offline)
            && crate::server::shared::clock::now() < paid_through)
            .then_some(paid_through)
    }

    /// The date a move to `target` waits for, when the org's air-gapped key forbids it. The key
    /// holds the org to its license tier, so another license plan waits for the key to run out. A
    /// cloud plan does not: the key keeps working to the expiry it carries, and the cloud plan
    /// bills from the switch with no credit for the license time (`change_plan`).
    pub fn air_gapped_plan_change_blocked_until(
        &self,
        target: crate::server::billing::types::base::BillingPlan,
    ) -> Option<DateTime<Utc>> {
        self.air_gapped_key_current_until()
            .filter(|_| target.license_plan().is_some())
    }

    /// Whether a move to `target` leaves a current air-gapped key running on the customer's
    /// server: a move to a cloud plan. The key keeps the license term it was paid for, so the
    /// move credits none of it.
    pub fn keeps_air_gapped_term_on_move(
        &self,
        target: crate::server::billing::types::base::BillingPlan,
    ) -> bool {
        self.air_gapped_key_current_until().is_some() && target.license_plan().is_none()
    }

    /// Record a successful check-in at `at` from a server reporting
    /// `server_version`, and return the events it produces, decided from the
    /// state before the write:
    ///
    /// - `LicenseCheckInsResumed` when the previous check-in is the one a
    ///   silence was reported for.
    /// - `LicenseActivated` on the first check-in of the current key. Rotating
    ///   or switching moves `license_key_issued_at`, and a retired key is
    ///   refused before it gets here, so an earlier check-in belongs to a key
    ///   that no longer works.
    /// - `LicenseServerUpgraded` when the version beats every one reported
    ///   before. Skipped on a first activation, which already carries it.
    pub fn record_license_check_in(
        &mut self,
        at: DateTime<Utc>,
        server_version: Option<Version>,
    ) -> Vec<LicenseOperation> {
        let previous = self.base.license_checkin_at;
        let mut events = Vec::new();

        if let Some(previous) = previous
            && self.base.notifications.license_silence_reported_for == Some(previous)
        {
            events.push(LicenseOperation::LicenseCheckInsResumed {
                silent_days: (at - previous).num_days(),
            });
        }

        let activated = match (previous, self.base.license_key_issued_at) {
            (None, _) => true,
            (Some(previous), Some(issued_at)) => previous < issued_at,
            (Some(_), None) => false,
        };
        if activated {
            events.push(LicenseOperation::LicenseActivated {
                plan: Some(self.base.plan),
                server_version: server_version.clone(),
            });
        }

        if let Some(version) = server_version
            && self
                .base
                .license_server_version
                .as_ref()
                .is_none_or(|highest| version > *highest)
        {
            let from = self.base.license_server_version.replace(version.clone());
            if from.is_some() || !activated {
                events.push(LicenseOperation::LicenseServerUpgraded { from, to: version });
            }
        }

        self.base.license_checkin_at = Some(at);
        events
    }

    /// The `LicenseCheckInsStopped` report for an online key that has gone
    /// [`LICENSE_SILENCE_THRESHOLD_DAYS`] without checking in
    /// ([`Self::license_silent_since`]), marking it reported so the daily sweep
    /// sends it once per silence. `None` when no silence is due or it was
    /// already reported.
    pub fn report_license_silence(&mut self, now: DateTime<Utc>) -> Option<LicenseOperation> {
        let last_check_in_at = self.license_silent_since(now)?;
        if self.base.notifications.license_silence_reported_for == Some(last_check_in_at) {
            return None;
        }

        self.base.notifications.license_silence_reported_for = Some(last_check_in_at);
        Some(LicenseOperation::LicenseCheckInsStopped {
            last_check_in_at,
            server_version: self.base.license_server_version.clone(),
        })
    }

    /// An online key on a license plan whose subscription hasn't lapsed: one
    /// whose servers are expected to check in. An air-gapped key never does.
    pub fn expects_license_check_ins(&self) -> bool {
        use crate::server::license::types::LicenseKeyType;

        self.base.plan.license_plan().is_some()
            && self.base.license_key_type.unwrap_or_default() == LicenseKeyType::Online
            && !self.is_lapsed()
    }

    /// The org's online key is waiting for its first server: none has checked
    /// in with it, though one is expected to.
    pub fn awaits_first_license_check_in(&self) -> bool {
        self.expects_license_check_ins() && self.base.license_checkin_at.is_none()
    }

    /// When a license minted now runs out and its server turns read-only: the paid-through date
    /// plus the buffer and grace days, the `exp` an entitlement or key carries. `None` with no
    /// paid-through date.
    pub fn license_lockout_at(&self) -> Option<DateTime<Utc>> {
        use crate::server::license::mint::{GRACE_PERIOD_DAYS, PAID_THROUGH_BUFFER_DAYS};

        self.base.license_paid_through.map(|paid_through| {
            paid_through + chrono::Duration::days(PAID_THROUGH_BUFFER_DAYS + GRACE_PERIOD_DAYS)
        })
    }

    /// When the org's online key last checked in, once that is
    /// [`LICENSE_SILENCE_THRESHOLD_DAYS`] or more before `now` and a check-in
    /// is still expected: before the license's expiry, after which the server
    /// stopping is the license ending rather than an uninstall. `None` while it
    /// checks in, and for a key no server has used.
    pub fn license_silent_since(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let last_check_in_at = self.base.license_checkin_at?;
        let expires_at = self.license_lockout_at()?;
        let silent =
            now - last_check_in_at >= chrono::Duration::days(LICENSE_SILENCE_THRESHOLD_DAYS);
        (self.expects_license_check_ins() && now < expires_at && silent).then_some(last_check_in_at)
    }

    /// The end of the paid period of the org's air-gapped key, when it falls
    /// within [`AIRGAP_EXPIRY_WARNING_DAYS`] after `now`: the window the
    /// air-gapped expiry email warns in. `None` off a license plan and for an
    /// online key. Read through [`Self::air_gapped_key_paid_through`], so an
    /// open renewal invoice does not move the warning past the key's end.
    pub fn airgap_key_expiring(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        use crate::server::license::types::LicenseKeyType;

        let paid_through = self.air_gapped_key_paid_through(self.base.license_unpaid_from)?;
        let window = now..now + chrono::Duration::days(AIRGAP_EXPIRY_WARNING_DAYS);
        (self.base.plan.license_plan().is_some()
            && self.base.license_key_type == Some(LicenseKeyType::Offline)
            && window.contains(&paid_through))
        .then_some(paid_through)
    }

    /// The renewal date of an active annual subscription or license that renews within
    /// [`RENEWAL_REMINDER_DAYS`] after `now`: the window the renewal reminder goes out in. `None`
    /// for a monthly plan, a plan with no Stripe subscription, and a subscription that isn't
    /// active or paused (trialing, cancelled, set to cancel or past due). Whether a paused one
    /// is charged depends on when its pause ends, which the dispatcher reads from Stripe.
    pub fn annual_renewal_due(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        use crate::server::billing::types::base::BillingRate;

        let renews_at = self.base.next_renewal_at?;
        let in_window =
            renews_at > now && renews_at <= now + chrono::Duration::days(RENEWAL_REMINDER_DAYS);
        (in_window
            && self.base.plan.is_stripe_managed()
            && self.base.plan.config().rate == BillingRate::Year
            && matches!(
                self.base.plan_status,
                Some(PlanStatus::Active | PlanStatus::Paused)
            ))
        .then_some(renews_at)
    }

    /// Whether the subscription goes on to its next charge: not set to cancel, not over, and not a
    /// trial with no way to pay.
    pub fn expects_renewal(&self) -> bool {
        match self.base.plan_status {
            Some(PlanStatus::PendingCancellation | PlanStatus::Cancelled) => false,
            Some(PlanStatus::Trialing) => self.can_pay(),
            _ => true,
        }
    }

    /// The end of a trial that converts to a paid subscription within [`TRIAL_NOTICE_DAYS`]
    /// calendar days after `now`: the window the first-charge notice goes out in. `None` with no
    /// way to pay, which ends the trial without a charge, and once a cancellation is scheduled.
    pub fn trial_converting(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let trial_end = self.base.trial_end_date?;
        let days_left = (trial_end.date_naive() - now.date_naive()).num_days();
        (trial_end > now
            && days_left <= TRIAL_NOTICE_DAYS
            && self.base.plan_status == Some(PlanStatus::Trialing)
            && self.base.plan.is_stripe_managed()
            && self.can_pay())
        .then_some(trial_end)
    }
}

impl Organization {
    /// How many production and non-production servers the org's online key
    /// covers, from its plan.
    pub fn license_instance_limits(&self) -> InstanceLimits {
        self.base.plan.license_instance_limits()
    }

    /// Record what an instance's check-in found, returning its events:
    /// `LicenseInstanceLimitExceeded` when it starts an overrun (see
    /// [`Self::record_license_instance_usage`]), then `LicenseCheckedIn`,
    /// which every check-in gets, entitled or refused.
    pub fn record_license_instance_check_in(
        &mut self,
        check_in: &CheckIn,
        recorded: RecordedCheckIn,
    ) -> Vec<LicenseOperation> {
        let mut events: Vec<_> = self
            .record_license_instance_usage(recorded.usage)
            .into_iter()
            .collect();
        let non_production = check_in.non_production.unwrap_or(false);
        let (active, limit) = recorded.usage.for_class(non_production);
        events.push(LicenseOperation::LicenseCheckedIn {
            instance_id: check_in.instance_id,
            server_version: check_in.server_version.clone(),
            non_production,
            refused: recorded.refused,
            active,
            limit,
        });
        events
    }

    /// Record the instance counts a check-in found, returning
    /// `LicenseInstanceLimitExceeded` when it is the first check-in of an
    /// overrun. Back within the limits re-arms the report.
    fn record_license_instance_usage(&mut self, usage: InstanceUsage) -> Option<LicenseOperation> {
        let was_over = self.base.notifications.license_over_instance_limit;
        let over = usage.is_over();
        self.base.notifications.license_over_instance_limit = over;
        if !over || was_over {
            return None;
        }
        // Report the class that is over; over implies it has a limit.
        let (active, limit) = match usage.limit {
            Some(limit) if usage.active > limit => (usage.active, limit),
            _ => (usage.non_production_active, usage.non_production_limit?),
        };
        Some(LicenseOperation::LicenseInstanceLimitExceeded { active, limit })
    }
}

/// Days an online key goes without checking in before it counts as stopped.
/// Servers check in every 6 hours, so this is about 28 missed check-ins: long
/// enough to rule out a maintenance window, and the same span as the
/// entitlement grace period.
pub const LICENSE_SILENCE_THRESHOLD_DAYS: i64 = 7;

/// How far ahead an air-gapped organization is warned that its licence period
/// is ending. Long enough to cancel before the renewal bills, or to plan a
/// move to another plan, which only becomes possible once the key expires.
pub const AIRGAP_EXPIRY_WARNING_DAYS: i64 = 14;

/// How far ahead of a trial's first charge the owner is told its amount and date. Visa asks for
/// at least 7 days' notice before the first charge after a trial, Mastercard for 3 to 7.
pub const TRIAL_NOTICE_DAYS: i64 = 7;

/// How far ahead the owner of an annual subscription or license is reminded that it renews.
pub const RENEWAL_REMINDER_DAYS: i64 = 30;

impl Display for Organization {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {:?}", self.base.name, self.id)
    }
}

impl crate::server::shared::events::log::EntityLog for Organization {}

impl ChangeTriggersTopologyStaleness<Organization> for Organization {
    fn triggers_staleness(&self, _other: Option<Organization>) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::license::types::LicenseKeyType;
    use crate::server::shared::events::types::BillingOperation;
    use strum::IntoEnumIterator;

    fn org(key_type: Option<LicenseKeyType>, paid_through: Option<DateTime<Utc>>) -> Organization {
        let mut org = Organization::default();
        org.base.license_key_type = key_type;
        org.base.license_paid_through = paid_through;
        org
    }

    /// "other" is no longer offered at signup, but an org that stored it still loads with it.
    #[test]
    fn a_stored_other_use_case_loads_but_a_signup_cannot_pick_it() {
        #[derive(Deserialize)]
        struct Stored {
            #[serde(deserialize_with = "deserialize_use_case_from_option")]
            use_case: UseCase,
        }
        let stored: Stored = serde_json::from_str(r#"{"use_case":"other"}"#).expect("loads");
        assert_eq!(stored.use_case, UseCase::Other);
        assert!(!stored.use_case.is_offered());

        assert!(serde_json::from_str::<OnboardingUseCase>(r#""other""#).is_err());
        for offered in UseCase::iter().filter(UseCase::is_offered) {
            let picked = OnboardingUseCase::try_from(offered).expect("offered");
            let wire = serde_json::to_string(&offered).expect("serializes");
            assert_eq!(serde_json::to_string(&picked).expect("serializes"), wire);
            assert_eq!(UseCase::from(picked), offered);
        }
    }

    /// The middleware, the discovery scheduler and daemon work handout all
    /// read this. A plan with no Stripe lifecycle (Free, Community, Demo)
    /// never lapses whatever its status column says, and a live subscription
    /// in any other state is not lapsed.
    #[test]
    fn only_a_stripe_managed_plan_with_an_ended_subscription_is_lapsed() {
        use crate::server::billing::plans::{get_free_plan, get_self_hosted_standard_plan};
        use crate::server::billing::types::base::PlanStatus;

        let with = |plan: BillingPlan, status: Option<PlanStatus>| {
            let mut org = Organization::default();
            org.base.plan = plan;
            org.base.plan_status = status;
            org
        };

        assert!(with(get_self_hosted_standard_plan(), Some(PlanStatus::Cancelled)).is_lapsed());
        assert!(!with(get_self_hosted_standard_plan(), Some(PlanStatus::Active)).is_lapsed());
        assert!(!with(get_self_hosted_standard_plan(), Some(PlanStatus::PastDue)).is_lapsed());
        assert!(!with(get_self_hosted_standard_plan(), None).is_lapsed());
        assert!(!with(get_free_plan(), Some(PlanStatus::Cancelled)).is_lapsed());
        assert!(!Organization::default().is_lapsed());
    }

    /// `change_plan`'s card requirement reads this. A cancellation scheduled mid-trial leaves the
    /// trial running; one scheduled on a paid subscription after its trial does not.
    #[test]
    fn a_trial_with_a_scheduled_cancellation_is_still_a_trial() {
        use crate::server::billing::types::base::PlanStatus;

        let now = crate::server::shared::clock::now();
        let with = |status: Option<PlanStatus>, trial_end: Option<DateTime<Utc>>| {
            let mut org = Organization::default();
            org.base.plan_status = status;
            org.base.trial_end_date = trial_end;
            org
        };
        let future = Some(now + chrono::Duration::days(5));
        let past = Some(now - chrono::Duration::days(5));

        assert!(with(Some(PlanStatus::Trialing), future).is_in_trial(now));
        assert!(with(Some(PlanStatus::PendingCancellation), future).is_in_trial(now));
        assert!(!with(Some(PlanStatus::PendingCancellation), past).is_in_trial(now));
        assert!(!with(Some(PlanStatus::Active), past).is_in_trial(now));
        assert!(!with(Some(PlanStatus::Cancelled), future).is_in_trial(now));
        assert!(!with(None, None).is_in_trial(now));
    }

    /// One trial per org, and none after a paid subscription of either kind: a license org
    /// that lapsed keeps its plan and status, a cloud org that lapsed lands on Free with the
    /// plan it left. A fresh cloud org on Free and a license signup with no status may trial.
    #[test]
    fn a_trial_is_offered_only_to_an_org_that_never_trialed_or_paid() {
        use crate::server::billing::plans::{get_free_plan, get_self_hosted_standard_plan};
        use crate::server::billing::types::base::PlanStatus;

        let with = |plan: BillingPlan, status: Option<PlanStatus>| {
            let mut org = Organization::default();
            org.base.plan = plan;
            org.base.plan_status = status;
            org
        };

        assert!(with(get_free_plan(), None).trial_available());
        assert!(with(get_self_hosted_standard_plan(), None).trial_available());
        // A legacy $0 Free subscription is not a paid one.
        assert!(with(get_free_plan(), Some(PlanStatus::Active)).trial_available());

        let mut trialed = with(get_free_plan(), None);
        trialed.base.trial_end_date = Some(crate::server::shared::clock::now());
        assert!(!trialed.trial_available());

        assert!(
            !with(get_self_hosted_standard_plan(), Some(PlanStatus::Cancelled)).trial_available()
        );
        assert!(!with(get_self_hosted_standard_plan(), Some(PlanStatus::Active)).trial_available());

        let mut lapsed_to_free = with(get_free_plan(), None);
        lapsed_to_free.base.last_downgrade_from_plan = Some(get_self_hosted_standard_plan());
        assert!(!lapsed_to_free.trial_available());
    }

    /// Two refusals read this: switching back to an online key, and changing
    /// plan. Both are about a key the customer is already running, so only an
    /// air-gapped key with time left on it counts.
    #[test]
    fn only_an_unexpired_air_gapped_key_is_current() {
        let future = crate::server::shared::clock::now() + chrono::Duration::days(30);
        let past = crate::server::shared::clock::now() - chrono::Duration::days(1);

        assert_eq!(
            org(Some(LicenseKeyType::Offline), Some(future)).air_gapped_key_current_until(),
            Some(future),
        );

        // The period they paid for is over, so both rules lift on their own.
        assert_eq!(
            org(Some(LicenseKeyType::Offline), Some(past)).air_gapped_key_current_until(),
            None
        );

        // An online key is retired by a version bump the moment anything
        // changes, so it never blocks either transition.
        assert_eq!(
            org(Some(LicenseKeyType::Online), Some(future)).air_gapped_key_current_until(),
            None
        );
        // `None` reads as online, per the column's documented default.
        assert_eq!(org(None, Some(future)).air_gapped_key_current_until(), None);

        // No paid-through date means nothing to be current until.
        assert_eq!(
            org(Some(LicenseKeyType::Offline), None).air_gapped_key_current_until(),
            None
        );
    }

    /// A current air-gapped key holds the org to its license tier, but a move to
    /// a cloud plan goes through and keeps the license term on the customer's
    /// server rather than crediting it.
    #[test]
    fn a_current_air_gapped_key_blocks_license_moves_but_not_cloud_ones() {
        use crate::server::billing::plans::{get_purchasable_plans, get_self_hosted_plus_plan};

        let until = crate::server::shared::clock::now() + chrono::Duration::days(30);
        let mut holder = org(Some(LicenseKeyType::Offline), Some(until));
        holder.base.plan = get_self_hosted_plus_plan();

        for target in get_purchasable_plans() {
            let license_target = target.license_plan().is_some();
            assert_eq!(
                holder.air_gapped_plan_change_blocked_until(target),
                license_target.then_some(until),
                "{target:?}"
            );
            assert_eq!(
                holder.keeps_air_gapped_term_on_move(target),
                !license_target,
                "{target:?}"
            );
        }

        // An online key blocks nothing and keeps nothing.
        let mut online = org(Some(LicenseKeyType::Online), Some(until));
        online.base.plan = get_self_hosted_plus_plan();
        for target in get_purchasable_plans() {
            assert_eq!(online.air_gapped_plan_change_blocked_until(target), None);
            assert!(!online.keeps_air_gapped_term_on_move(target));
        }
    }

    /// A lapsed org and a cloud org on a license plan get no new discovery; a
    /// self-hosted server's org on its license plan scans as usual.
    #[test]
    fn discovery_pauses_for_lapsed_orgs_and_cloud_orgs_on_a_license_plan() {
        use crate::server::billing::plans::{get_purchasable_plans, get_self_hosted_standard_plan};
        use crate::server::billing::types::base::PlanStatus;
        use crate::server::config::DeploymentType;

        let on = |plan: BillingPlan, status: Option<PlanStatus>| {
            let mut org = Organization::default();
            org.base.plan = plan;
            org.base.plan_status = status;
            org
        };

        for plan in get_purchasable_plans() {
            let active = on(plan, Some(PlanStatus::Active));
            assert_eq!(
                active.discovery_paused(DeploymentType::Cloud),
                plan.license_plan().is_some(),
                "{plan:?}"
            );
        }
        let licensed = on(get_self_hosted_standard_plan(), None);
        assert!(!licensed.discovery_paused(DeploymentType::Commercial));
        assert!(!licensed.discovery_paused(DeploymentType::Community));

        let lapsed = on(get_self_hosted_standard_plan(), Some(PlanStatus::Cancelled));
        assert!(lapsed.discovery_paused(DeploymentType::Cloud));
        assert!(!Organization::default().discovery_paused(DeploymentType::Cloud));
    }

    fn at(day: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap() + chrono::Duration::days(day)
    }

    fn names(events: &[LicenseOperation]) -> Vec<String> {
        events.iter().map(|e| e.to_string()).collect()
    }

    /// An org issued a key on day 0 that has never checked in.
    fn issued() -> Organization {
        let mut org = Organization::default();
        org.base.license_key_issued_at = Some(at(0));
        org
    }

    #[test]
    fn a_key_activates_on_its_first_check_in_and_again_after_rotation() {
        let mut org = issued();
        org.base.plan = crate::server::billing::plans::get_commercial_self_hosted_plan();
        let v = Version::new(0, 17, 20);

        let first = org.record_license_check_in(at(1), Some(v.clone()));
        assert_eq!(
            first,
            vec![LicenseOperation::LicenseActivated {
                plan: Some(org.base.plan),
                server_version: Some(Version::new(0, 17, 20))
            }],
            "the activation carries the version, so no separate upgrade"
        );
        assert_eq!(org.base.license_checkin_at, Some(at(1)));
        assert_eq!(org.base.license_server_version, Some(v.clone()));

        assert!(
            org.record_license_check_in(at(2), Some(v.clone()))
                .is_empty()
        );

        // Rotation moves the stamp past the last check-in.
        org.base.license_key_issued_at = Some(at(3));
        assert_eq!(
            names(&org.record_license_check_in(at(4), Some(v))),
            vec!["license_activated"]
        );
    }

    #[test]
    fn only_a_new_highest_version_counts_as_an_upgrade() {
        let mut org = issued();
        org.record_license_check_in(at(1), Some(Version::new(0, 17, 20)));

        assert_eq!(
            org.record_license_check_in(at(2), Some(Version::new(0, 17, 21))),
            vec![LicenseOperation::LicenseServerUpgraded {
                from: Some(Version::new(0, 17, 20)),
                to: Version::new(0, 17, 21),
            }]
        );

        // A second server on the same key still runs the older release.
        assert!(
            org.record_license_check_in(at(3), Some(Version::new(0, 17, 20)))
                .is_empty()
        );
        assert!(
            org.record_license_check_in(at(4), Some(Version::new(0, 17, 21)))
                .is_empty()
        );
        assert!(org.record_license_check_in(at(5), None).is_empty());
        assert_eq!(
            org.base.license_server_version,
            Some(Version::new(0, 17, 21))
        );
    }

    #[test]
    fn a_server_activated_before_the_version_header_reports_its_first_version_as_an_upgrade() {
        let mut org = issued();
        org.record_license_check_in(at(1), None);

        assert_eq!(
            org.record_license_check_in(at(2), Some(Version::new(0, 17, 21))),
            vec![LicenseOperation::LicenseServerUpgraded {
                from: None,
                to: Version::new(0, 17, 21),
            }]
        );
    }

    /// A self-hosted org whose online key last checked in on day 1, paid
    /// well past every day these tests look at.
    fn checking_in() -> Organization {
        use crate::server::billing::plans::get_self_hosted_standard_plan;
        let mut org = issued();
        org.base.plan = get_self_hosted_standard_plan();
        org.base.plan_status = Some(PlanStatus::Active);
        org.base.license_paid_through = Some(at(365));
        org.record_license_check_in(at(1), Some(Version::new(0, 17, 20)));
        org
    }

    #[test]
    fn a_silent_key_is_reported_once_and_resumes_on_its_next_check_in() {
        let mut org = checking_in();

        assert_eq!(
            org.report_license_silence(at(7)),
            None,
            "six days is not yet silent"
        );

        assert_eq!(
            org.report_license_silence(at(8)),
            Some(LicenseOperation::LicenseCheckInsStopped {
                last_check_in_at: at(1),
                server_version: Some(Version::new(0, 17, 20)),
            })
        );
        assert_eq!(org.report_license_silence(at(9)), None, "already reported");

        assert_eq!(
            org.record_license_check_in(at(11), None),
            vec![LicenseOperation::LicenseCheckInsResumed { silent_days: 10 }]
        );

        // The next silence is a new one.
        assert!(org.report_license_silence(at(18)).is_some());
    }

    #[test]
    fn a_key_not_expected_to_check_in_is_never_reported_silent() {
        use crate::server::billing::plans::get_free_plan;
        let silent_day = at(30);

        let mut air_gapped = checking_in();
        air_gapped.base.license_key_type = Some(LicenseKeyType::Offline);
        assert_eq!(air_gapped.report_license_silence(silent_day), None);

        let mut cancelled = checking_in();
        cancelled.base.plan_status = Some(PlanStatus::Cancelled);
        assert_eq!(cancelled.report_license_silence(silent_day), None);

        // The license ran out: the server stopping is the license ending.
        let mut expired = checking_in();
        expired.base.license_paid_through = Some(at(10));
        assert_eq!(expired.report_license_silence(silent_day), None);

        let mut not_licensed = checking_in();
        not_licensed.base.plan = get_free_plan();
        assert_eq!(not_licensed.report_license_silence(silent_day), None);

        let mut never_checked_in = issued();
        never_checked_in.base.plan = checking_in().base.plan;
        never_checked_in.base.license_paid_through = Some(at(365));
        assert_eq!(never_checked_in.report_license_silence(silent_day), None);
    }

    /// The silence the Issues list shows stays open, unlike the report, until the next check-in.
    #[test]
    fn a_silent_key_stays_silent_until_its_next_check_in() {
        let mut org = checking_in();
        assert_eq!(org.license_silent_since(at(7)), None);
        assert_eq!(org.license_silent_since(at(8)), Some(at(1)));
        org.report_license_silence(at(8));
        assert_eq!(org.license_silent_since(at(9)), Some(at(1)));
        org.record_license_check_in(at(10), None);
        assert_eq!(org.license_silent_since(at(11)), None);
    }

    /// An org on `plan`, active, renewing on day 60.
    fn renewing(plan: BillingPlan) -> Organization {
        let mut org = Organization::default();
        org.base.plan = plan;
        org.base.plan_status = Some(PlanStatus::Active);
        org.base.next_renewal_at = Some(at(60));
        org
    }

    fn purchasable(rate: crate::server::billing::types::base::BillingRate) -> BillingPlan {
        crate::server::billing::plans::get_purchasable_plans()
            .into_iter()
            .find(|plan| plan.license_plan().is_none() && plan.config().rate == rate)
            .expect("a cloud plan at this rate")
    }

    /// The reminder window is the 30 days up to an annual renewal of an active or paused
    /// subscription: not before it, not after the date, and never for a monthly plan or in any
    /// other state.
    #[test]
    fn an_annual_renewal_is_due_in_its_last_thirty_days() {
        use crate::server::billing::{
            plans::get_self_hosted_standard_plan, types::base::BillingRate,
        };

        for plan in [
            purchasable(BillingRate::Year),
            get_self_hosted_standard_plan(),
        ] {
            let org = renewing(plan);
            assert_eq!(org.annual_renewal_due(at(29)), None, "31 days out");
            assert_eq!(org.annual_renewal_due(at(30)), Some(at(60)), "30 days out");
            assert_eq!(org.annual_renewal_due(at(59)), Some(at(60)));
            assert_eq!(org.annual_renewal_due(at(60)), None, "renewal day");
        }

        let mut paused = renewing(purchasable(BillingRate::Year));
        paused.base.plan_status = Some(PlanStatus::Paused);
        assert_eq!(paused.annual_renewal_due(at(45)), Some(at(60)));

        assert_eq!(
            renewing(purchasable(BillingRate::Month)).annual_renewal_due(at(45)),
            None
        );

        for status in [
            PlanStatus::PendingCancellation,
            PlanStatus::Cancelled,
            PlanStatus::Trialing,
            PlanStatus::PastDue,
        ] {
            let mut org = renewing(get_self_hosted_standard_plan());
            org.base.plan_status = Some(status);
            assert_eq!(org.annual_renewal_due(at(45)), None, "{status:?}");
        }
    }

    /// The first-charge notice is due from 7 calendar days before the trial ends, for an org that
    /// can pay by either means, and not once a cancellation is scheduled. An extension moves it.
    #[test]
    fn a_trial_that_can_pay_is_converting_in_its_last_seven_days() {
        let trialing = || {
            let mut org = renewing(crate::server::billing::plans::get_self_hosted_standard_plan());
            org.base.plan_status = Some(PlanStatus::Trialing);
            org.base.trial_end_date = Some(at(30));
            org.base.has_payment_method = true;
            org
        };
        let org = trialing();
        assert_eq!(org.trial_converting(at(22)), None, "8 days out");
        assert_eq!(org.trial_converting(at(23)), Some(at(30)), "7 days out");
        assert_eq!(
            org.trial_converting(at(29)),
            Some(at(30)),
            "a card added late"
        );
        assert_eq!(org.trial_converting(at(30)), None, "ended");

        let mut extended = trialing();
        extended.base.trial_end_date = Some(at(37));
        assert_eq!(extended.trial_converting(at(23)), None);
        assert_eq!(extended.trial_converting(at(30)), Some(at(37)));

        let mut cannot_pay = trialing();
        cannot_pay.base.has_payment_method = false;
        assert_eq!(cannot_pay.trial_converting(at(25)), None);
        cannot_pay.base.bills_by_invoice = true;
        assert_eq!(cannot_pay.trial_converting(at(25)), Some(at(30)));

        let mut cancelling = trialing();
        cancelling.base.plan_status = Some(PlanStatus::PendingCancellation);
        assert_eq!(cancelling.trial_converting(at(25)), None);

        assert!(org.expects_renewal());
        assert!(!cancelling.expects_renewal());
        cannot_pay.base.bills_by_invoice = false;
        assert!(!cannot_pay.expects_renewal(), "a trial with no way to pay");
    }

    /// A paid renewal moves the renewal date to the end of the period it paid for, so next
    /// year's reminder has a date to go out for. A proration invoice inside the period, whose
    /// line ends earlier, leaves it alone.
    #[test]
    fn a_paid_renewal_moves_the_renewal_date_forward_only() {
        use crate::server::billing::types::base::{
            BillingInvoice, BillingInvoiceLineItem, BillingRate, BillingReason,
        };

        let plan = purchasable(BillingRate::Year);
        let paid = |period_end: DateTime<Utc>| BillingOperation::PaymentSucceeded {
            invoice: BillingInvoice {
                paid_at: None,
                paid_outside_stripe: false,
                stripe_invoice_id: "in_test".to_string().into(),
                amount_paid_cents: 100,
                currency: "usd".to_string().into(),
                created_at: at(60),
                period_start: at(60),
                period_end: at(60),
                billing_reason: BillingReason::SubscriptionCycle,
                line_items: vec![BillingInvoiceLineItem {
                    description: None.into(),
                    amount_cents: 100,
                    period_start: at(60),
                    period_end,
                    product: Some(plan.stripe_product_id()).into(),
                }],
                invoice_pdf: None.into(),
                hosted_invoice_url: None.into(),
                collection: Default::default(),
                due_date: None,
                po_number: None.into(),
                amount_due_cents: 100,
                total_cents: 100,
            },
            previous_license_paid_through: None,
        };

        let mut org = renewing(plan);
        paid(at(425)).apply(&mut org, at(60));
        assert_eq!(org.base.next_renewal_at, Some(at(425)));
        assert_eq!(org.annual_renewal_due(at(395)), Some(at(425)));

        paid(at(200)).apply(&mut org, at(100));
        assert_eq!(org.base.next_renewal_at, Some(at(425)));
    }

    /// An air-gapped key is expiring in the 14 days before its paid period ends, and not before
    /// them, after the end, once renewed, or for an online key.
    #[test]
    fn an_air_gapped_key_is_expiring_in_its_last_fourteen_days() {
        let mut org = checking_in();
        org.base.license_key_type = Some(LicenseKeyType::Offline);
        org.base.license_paid_through = Some(at(30));
        assert_eq!(org.airgap_key_expiring(at(15)), None);
        assert_eq!(org.airgap_key_expiring(at(17)), Some(at(30)));
        assert_eq!(org.airgap_key_expiring(at(31)), None);

        org.base.license_paid_through = Some(at(395));
        assert_eq!(org.airgap_key_expiring(at(17)), None, "renewed");

        let mut online = checking_in();
        online.base.license_paid_through = Some(at(30));
        assert_eq!(online.airgap_key_expiring(at(17)), None);
    }

    /// Every check-in reports the count, so the overrun has to be reported on
    /// the first one only, and again only after the key was back within.
    #[test]
    fn an_instance_overrun_is_reported_once_until_back_within_the_limit() {
        let over = InstanceUsage {
            active: 2,
            limit: Some(1),
            non_production_active: 0,
            non_production_limit: Some(2),
        };
        let within = InstanceUsage { active: 1, ..over };
        let mut org = Organization::default();

        assert_eq!(org.record_license_instance_usage(within), None);
        assert_eq!(
            org.record_license_instance_usage(over),
            Some(LicenseOperation::LicenseInstanceLimitExceeded {
                active: 2,
                limit: 1
            })
        );
        assert_eq!(org.record_license_instance_usage(over), None);
        assert_eq!(org.record_license_instance_usage(within), None);
        assert!(org.record_license_instance_usage(over).is_some());
    }

    fn check_in(non_production: Option<bool>) -> CheckIn {
        CheckIn {
            organization_id: Uuid::new_v4(),
            instance_id: Some(Uuid::new_v4()),
            server_version: Some(Version::new(0, 17, 21)),
            ip: None,
            non_production,
            at: at(1),
            entitlement_expires_at: None,
            install_instance_id: None,
        }
    }

    /// An entitled check-in sends `LicenseCheckedIn` alone, with the counts
    /// of the class it runs in. A server that doesn't report its class counts
    /// as production.
    #[test]
    fn an_entitled_check_in_reports_its_class_counts() {
        let usage = InstanceUsage {
            active: 1,
            limit: Some(1),
            non_production_active: 2,
            non_production_limit: Some(2),
        };
        let check_in = check_in(None);
        let mut org = Organization::default();

        assert_eq!(
            org.record_license_instance_check_in(
                &check_in,
                RecordedCheckIn {
                    usage,
                    refused: false
                }
            ),
            vec![LicenseOperation::LicenseCheckedIn {
                instance_id: check_in.instance_id,
                server_version: check_in.server_version.clone(),
                non_production: false,
                refused: false,
                active: 1,
                limit: Some(1),
            }]
        );
    }

    /// A refused check-in still sends `LicenseCheckedIn`, marked refused,
    /// after the overrun report on its first check-in and alone after that.
    #[test]
    fn a_refused_check_in_is_reported_on_every_check_in() {
        let usage = InstanceUsage {
            active: 1,
            limit: Some(1),
            non_production_active: 3,
            non_production_limit: Some(2),
        };
        let recorded = RecordedCheckIn {
            usage,
            refused: true,
        };
        let check_in = check_in(Some(true));
        let checked_in = LicenseOperation::LicenseCheckedIn {
            instance_id: check_in.instance_id,
            server_version: check_in.server_version.clone(),
            non_production: true,
            refused: true,
            active: 3,
            limit: Some(2),
        };
        let mut org = Organization::default();

        assert_eq!(
            org.record_license_instance_check_in(&check_in, recorded),
            vec![
                LicenseOperation::LicenseInstanceLimitExceeded {
                    active: 3,
                    limit: 2
                },
                checked_in.clone(),
            ]
        );
        assert_eq!(
            org.record_license_instance_check_in(&check_in, recorded),
            vec![checked_in]
        );
    }

    /// A third non-production server is over on a paid self-hosted tier and
    /// the report names that class; a custom plan has no cap, so moving to
    /// one clears the overrun at the next check-in.
    #[test]
    fn non_production_servers_past_the_limit_are_an_overrun_on_paid_tiers() {
        use crate::server::billing::plans::{
            get_commercial_self_hosted_plan, get_self_hosted_plus_plan,
        };

        let usage_on = |org: &Organization| {
            let limits = org.license_instance_limits();
            InstanceUsage {
                active: 1,
                limit: limits.production,
                non_production_active: 3,
                non_production_limit: limits.non_production,
            }
        };

        let mut org = Organization::default();
        org.base.plan = get_self_hosted_plus_plan();
        assert_eq!(
            org.record_license_instance_usage(usage_on(&org)),
            Some(LicenseOperation::LicenseInstanceLimitExceeded {
                active: 3,
                limit: 2
            })
        );

        org.base.plan = get_commercial_self_hosted_plan();
        assert_eq!(org.record_license_instance_usage(usage_on(&org)), None);
        assert!(!org.base.notifications.license_over_instance_limit);
    }
}

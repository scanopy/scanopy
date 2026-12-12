//! What happened to an item on the Setup list, and the fields its events carry.

use super::*;
use crate::server::shared::telemetry::Redacted;

/// The answers a question item collected.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Serialize,
    Deserialize,
    ToSchema,
    Clone,
    Debug,
    PartialEq,
)]
#[serde(tag = "type")]
pub enum SetupAnswers {
    Profile {
        /// Typed by the user.
        #[schema(value_type = Option<String>)]
        job_title: Redacted<Option<String>>,
        #[schema(value_type = Option<String>)]
        company_size: Redacted<Option<String>>,
    },
    ReferralSource {
        referral_source: ReferralSource,
        /// Typed by the user.
        #[schema(value_type = Option<String>)]
        referral_source_other: Redacted<Option<String>>,
    },
}

/// How a recorded step finished.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
)]
pub enum SetupCompletion {
    /// The user did the step, or answered the question.
    Done,
    /// The user dismissed the step, or skipped the question.
    Dismissed,
}

/// The state a step the sweep tracked as open is in when it leaves Open.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
)]
pub enum SetupResolution {
    /// Recorded or shown done. `setup_completed` says whether it was done or dismissed.
    Done,
    /// Waiting on an earlier step again, such as a daemon created and not yet connected.
    Locked,
    /// No longer on the org's list, such as after a plan change.
    NotListed,
}

/// What happened to an item on an org's Setup list.
#[derive(
    strum::IntoStaticStr,
    crate::server::shared::telemetry::TelemetrySafe,
    Serialize,
    Deserialize,
    Clone,
    Debug,
    PartialEq,
    strum::Display,
    EnumDiscriminants,
)]
#[serde(tag = "type")]
#[strum(serialize_all = "snake_case")]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
pub enum SetupOperation {
    /// A recorded item finished: done, or for a question, answered or skipped. Stored in `setup`.
    Completed {
        item_type: SetupItemDiscriminants,
        completion: SetupCompletion,
        subject_id: Option<Uuid>,
        /// A question's answers. `None` for every other item, and for a skipped question.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<SetupAnswers>,
    },
    /// The sweep saw a step open that it hadn't seen open before.
    Opened { item_type: SetupItemDiscriminants },
    /// The sweep saw an open step leave Open.
    Resolved {
        item_type: SetupItemDiscriminants,
        hours_open: u32,
        now: SetupResolution,
    },
    /// The sweep saw a first step stay open 24 h on a trialing org.
    Stuck {
        item_type: SetupItemDiscriminants,
        plan: BillingPlan,
        trial_end: DateTime<Utc>,
        hours_open: u32,
    },
}

impl SetupOperation {
    /// The item type this operation stores in `organizations.setup`. `None` for the sweep's
    /// events, which store nothing there.
    pub fn recorded_item_type(&self) -> Option<SetupItemDiscriminants> {
        match self {
            Self::Completed { item_type, .. } => Some(*item_type),
            Self::Opened { .. } | Self::Resolved { .. } | Self::Stuck { .. } => None,
        }
    }

    /// The fields consumers outside the server receive: the operation as it serializes, so a
    /// PostHog insight breaks down on `metadata.item_type` with no nested lookup.
    pub fn metadata(&self) -> &Self {
        self
    }
}

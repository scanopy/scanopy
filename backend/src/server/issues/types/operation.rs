//! What the sweep saw happen to an Issue, and the fields its events carry.

use email_address::EmailAddress;

use super::*;

/// What the hourly sweep saw happen to an org's Issue.
#[derive(
    strum::IntoStaticStr,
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
    crate::server::shared::telemetry::TelemetrySafe,
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
pub enum IssueOperation {
    /// The sweep saw an Issue open that it hadn't seen open before.
    Opened {
        key: IssueKey,
        priority: IssuePriority,
    },
    /// The sweep saw an open Issue clear.
    Resolved {
        key: IssueKey,
        priority: IssuePriority,
        hours_open: u32,
    },
    /// The sweep saw an Issue stay open past its priority's
    /// [`IssuePriority::stuck_after`], and hadn't reported it.
    Stuck {
        key: IssueKey,
        priority: IssuePriority,
        hours_open: u32,
        /// The org's plan.
        plan: BillingPlan,
        /// When the org's trial ends. `None` off a trial.
        trial_end: Option<DateTime<Utc>>,
        /// The org owner's address, which the staff alert shows. `None` for an org with no owner.
        owner_email: Option<EmailAddress>,
    },
}

impl IssueOperation {
    /// The fields consumers outside the server receive. The key spreads into single-level fields,
    /// so a PostHog insight breaks down on `metadata.issue_type` with no nested lookup.
    pub fn metadata(&self) -> IssueOperationMetadata<'_> {
        let (key, priority, hours_open, plan, trial_end, owner_email) = match self {
            Self::Opened { key, priority } => (key, *priority, None, None, None, None),
            Self::Resolved {
                key,
                priority,
                hours_open,
            } => (key, *priority, Some(*hours_open), None, None, None),
            Self::Stuck {
                key,
                priority,
                hours_open,
                plan,
                trial_end,
                owner_email,
            } => (
                key,
                *priority,
                Some(*hours_open),
                Some(plan),
                *trial_end,
                owner_email.as_ref(),
            ),
        };
        let (entity_id, integration, daemon_id, warning_code, reason) = match key {
            IssueKey::Entity { entity_id, .. } => (Some(*entity_id), None, None, None, None),
            IssueKey::UncoveredIntegration { integration } => {
                (None, Some(*integration), None, None, None)
            }
            IssueKey::RunWarning { daemon_id, code } => {
                (None, None, Some(*daemon_id), Some(*code), None)
            }
            IssueKey::FailedScans { daemon_id, reason } => {
                (None, None, Some(*daemon_id), None, Some(*reason))
            }
            IssueKey::Org { .. } => (None, None, None, None, None),
        };
        IssueOperationMetadata {
            operation: self.into(),
            issue_type: key.issue_type(),
            entity_id,
            integration,
            daemon_id,
            warning_code,
            reason,
            priority,
            plan,
            trial_end,
            hours_open,
            owner_email,
        }
    }
}

/// An Opened, Resolved or Stuck event with its key's fields at the top level.
#[derive(crate::server::shared::telemetry::TelemetrySafe, Serialize)]
pub struct IssueOperationMetadata<'a> {
    #[serde(rename = "type")]
    operation: IssueOperationDiscriminants,
    issue_type: IssueDiscriminants,
    #[serde(skip_serializing_if = "Option::is_none")]
    entity_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integration: Option<CredentialIntegration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    daemon_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning_code: Option<DiscoveryWarningCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<DiscoveryTerminalReason>,
    priority: IssuePriority,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<&'a BillingPlan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trial_end: Option<DateTime<Utc>>,
    /// Hours since the sweep first saw the Issue open. Absent on Opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    hours_open: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner_email: Option<&'a EmailAddress>,
}

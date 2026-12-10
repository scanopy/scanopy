//! What happened to an organization's license key and the servers running it. Telemetry only:
//! nothing here changes billing state, so these events reach PostHog, metrics and the log, and
//! no email or billing subscriber.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use strum::{EnumDiscriminants, EnumIter};
use uuid::Uuid;

use crate::server::billing::types::base::BillingPlan;
use crate::server::license::types::LicenseKeyType;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, strum::Display, EnumDiscriminants)]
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
pub enum LicenseOperation {
    /// The org's first license key was issued, of either type: an online key on its first mint,
    /// or an air-gapped key requested by an org that held no key. Fires once per org. Rotations
    /// and switches between types are other actions, tracked by the frontend. Published as the
    /// owner who asked for the key.
    LicenseKeyIssued {
        /// The org's plan when the key was issued.
        #[serde(default)]
        plan: Option<BillingPlan>,
        key_type: LicenseKeyType,
        /// Log only.
        #[serde(skip)]
        key_version: i64,
    },
    /// The first successful entitlement check-in for the org's current online
    /// key: a customer server is running it. Fires once per key version, so a
    /// rotated key activates again when its replacement checks in.
    /// `server_version` is `None` for servers older than the version header.
    LicenseActivated {
        /// The org's plan at the check-in.
        #[serde(default)]
        plan: Option<BillingPlan>,
        server_version: Option<semver::Version>,
    },
    /// A check-in reported a server version higher than any reported before
    /// for this org. Several servers can share one key, so only a new highest
    /// version counts; a mixed-version fleet never repeats the event.
    LicenseServerUpgraded {
        from: Option<semver::Version>,
        to: semver::Version,
    },
    /// An online key that used to check in has been silent for
    /// [`LICENSE_SILENCE_THRESHOLD_DAYS`](crate::server::organizations::r#impl::base::LICENSE_SILENCE_THRESHOLD_DAYS):
    /// the server is down, offline, or Scanopy was uninstalled. Sent once per
    /// silence by the daily sweep.
    LicenseCheckInsStopped {
        last_check_in_at: DateTime<Utc>,
        server_version: Option<semver::Version>,
    },
    /// A key reported by `LicenseCheckInsStopped` checked in again.
    LicenseCheckInsResumed { silent_days: i64 },
    /// A check-in found the org's online key running on more server instances
    /// than it covers. Sent once per overrun; every instance keeps its
    /// entitlement.
    LicenseInstanceLimitExceeded { active: u32, limit: u32 },
    /// A check-in that passed the key checks, whether the instance got an
    /// entitlement or was refused for being past its class's limit. Fires on
    /// every such check-in, beside any of the transition events above, so it
    /// counts active installs and their versions over time.
    LicenseCheckedIn {
        /// `None` from servers older than instance counting.
        instance_id: Option<Uuid>,
        /// `None` from servers older than the version header.
        server_version: Option<semver::Version>,
        /// The class the instance counts in. Servers older than
        /// `SCANOPY_NON_PRODUCTION` count as production.
        non_production: bool,
        /// The instance was past its class's limit and got no entitlement.
        refused: bool,
        /// Active instances in its class, this one included.
        active: u32,
        /// The class's limit. `None` is no cap.
        limit: Option<u32>,
    },
}

impl LicenseOperation {
    /// The plan the event carries, which PostHog sets as the person and group `plan_type`: the
    /// same id the event sends as `metadata.plan.type`. `None` leaves `plan_type` as it is.
    pub fn resulting_plan_id(&self) -> Option<&'static str> {
        use crate::server::shared::types::metadata::HasId;
        match self {
            Self::LicenseKeyIssued { plan, .. } | Self::LicenseActivated { plan, .. } => {
                plan.as_ref().map(|plan| plan.id())
            }
            Self::LicenseServerUpgraded { .. }
            | Self::LicenseCheckInsStopped { .. }
            | Self::LicenseCheckInsResumed { .. }
            | Self::LicenseInstanceLimitExceeded { .. }
            | Self::LicenseCheckedIn { .. } => None,
        }
    }

    /// The fields a variant carries only for the log, as a readable line. They are
    /// `#[serde(skip)]`, so neither the JSON line nor PostHog sees them.
    pub fn describe_log_only_fields(&self) -> Option<String> {
        match self {
            Self::LicenseKeyIssued { key_version, .. } => {
                Some(format!("key version {key_version}"))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(op: LicenseOperation) {
        let json = serde_json::to_string(&op).expect("serialize");
        let back: LicenseOperation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(op, back, "round-trip mismatch for {json}");
    }

    /// An activation recorded before it carried the plan reads back without one, its version
    /// string parsed.
    #[test]
    fn license_activated_reads_rows_without_a_plan() {
        use crate::server::billing::plans::get_commercial_self_hosted_plan;
        round_trip(LicenseOperation::LicenseActivated {
            plan: Some(get_commercial_self_hosted_plan()),
            server_version: Some(semver::Version::new(0, 17, 20)),
        });
        assert_eq!(
            serde_json::from_str::<LicenseOperation>(
                r#"{"type":"LicenseActivated","server_version":"0.17.20"}"#
            )
            .expect("deserialize"),
            LicenseOperation::LicenseActivated {
                plan: None,
                server_version: Some(semver::Version::new(0, 17, 20)),
            }
        );
    }
}

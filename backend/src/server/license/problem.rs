use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::installer::network::NetworkProblem;
use crate::server::shared::types::error_codes::ErrorCode;

/// Why this server has no working entitlement, as the public config endpoint
/// reports it. `/api/config` needs no login, so it carries this type alone:
/// addresses, URLs and raw error text stay in the server log.
///
/// Untagged, so it serializes as one flat snake_case value (`"dns"`, `"key_regenerated"`), the
/// same values the UI has always read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(untagged)]
pub enum LicenseProblem {
    /// The check-in never got an answer from the license server it could use.
    Network(NetworkProblem),
    /// The license server, or this server, refused the key.
    Refusal(LicenseRefusal),
}

/// A refusal of the license key itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LicenseRefusal {
    /// The configured key does not decode or verify.
    KeyMalformed,
    /// The key was rotated or changed type, so this copy is retired.
    KeyRegenerated,
    /// The organization the key names no longer exists.
    OrganizationMissing,
    /// The organization moved to a plan with no license key.
    PlanHasNoKey,
    /// The key already runs on as many servers as the plan covers.
    InstanceLimit,
    /// The license server refused the key for another reason.
    KeyRefused,
}

impl From<NetworkProblem> for LicenseProblem {
    fn from(problem: NetworkProblem) -> Self {
        Self::Network(problem)
    }
}

impl From<LicenseRefusal> for LicenseProblem {
    fn from(refusal: LicenseRefusal) -> Self {
        Self::Refusal(refusal)
    }
}

impl LicenseRefusal {
    /// Cause and next step for the server log.
    pub fn log_message(self) -> &'static str {
        match self {
            Self::KeyMalformed => {
                "the license key is incomplete or altered. Copy it again from Settings > License in Scanopy Cloud"
            }
            Self::KeyRegenerated => {
                "this license key was replaced. Copy the current key from Settings > License in Scanopy Cloud"
            }
            Self::OrganizationMissing => {
                "the organization this key belongs to no longer exists. Contact licensing@scanopy.net"
            }
            Self::PlanHasNoKey => {
                "this organization's plan has no license key. Choose a self-hosted plan in Scanopy Cloud"
            }
            Self::InstanceLimit => {
                "this key already runs on as many servers as the plan covers. Delete a server you no longer run under Settings > License in Scanopy Cloud, then restart this one"
            }
            Self::KeyRefused => {
                "the license server refused this key. Copy it again from Settings > License in Scanopy Cloud"
            }
        }
    }

    /// Classify a refusal by the error code the license server sent.
    pub fn from_refusal_code(code: Option<&str>) -> Self {
        let Some(code) = code else {
            return Self::KeyRefused;
        };
        if code == ErrorCode::LicenseKeyRegenerated.code() {
            Self::KeyRegenerated
        } else if code == ErrorCode::LicenseOrganizationMissing.code() {
            Self::OrganizationMissing
        } else if code == ErrorCode::LicensePlanHasNoKey.code() {
            Self::PlanHasNoKey
        } else if code
            == (ErrorCode::LicenseInstanceLimitReached {
                active: 0,
                limit: 0,
            })
            .code()
        {
            Self::InstanceLimit
        } else {
            Self::KeyRefused
        }
    }
}

impl LicenseProblem {
    /// Cause and next step for the server log.
    pub fn log_message(self) -> String {
        match self {
            Self::Network(problem) => problem.cause("the license server", "this server"),
            Self::Refusal(refusal) => refusal.log_message().to_string(),
        }
    }

    /// Classify a request that got no HTTP response.
    pub fn from_transport(err: &reqwest::Error) -> Self {
        NetworkProblem::from_transport(err).into()
    }

    /// Classify a response other than a success or a refusal of the key.
    pub fn from_status(status: StatusCode) -> Self {
        NetworkProblem::from_status(status).into()
    }
}

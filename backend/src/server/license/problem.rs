use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use strum::IntoEnumIterator;

use crate::installer::network::NetworkProblem;
use crate::server::shared::types::{
    Color, Icon,
    error_codes::ErrorCode,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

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
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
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

/// A link in a [`LicenseProblem`]'s description, as `{license}`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum LicenseProblemSlot {
    /// The license in Scanopy Cloud.
    License,
    /// Scanopy Cloud's plan picker.
    Plans,
    /// The licensing address.
    Email,
    /// The docs of the proxy setting.
    Proxy,
    /// The docs of the CA bundle setting.
    CaBundle,
}

impl LicenseProblemSlot {
    /// What stands in for the link in a log line.
    fn log_text(self) -> &'static str {
        match self {
            Self::License => "Settings > License",
            Self::Plans => "self-hosted plan",
            Self::Email => "licensing@scanopy.net",
            Self::Proxy => "HTTPS_PROXY",
            Self::CaBundle => "SCANOPY_TRUSTED_CA_BUNDLE",
        }
    }
}

impl LicenseRefusal {
    /// Cause and next step for the server log: the text the app shows, with its links named.
    pub fn log_message(self) -> String {
        let text = LicenseProblem::Refusal(self).description().to_string();
        LicenseProblemSlot::iter()
            .fold(text, |text, slot| {
                let name: &str = slot.into();
                text.replace(&format!("{{{name}}}"), slot.log_text())
            })
            .trim_end_matches('.')
            .to_string()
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

impl HasId for LicenseProblem {
    fn id(&self) -> &'static str {
        match self {
            Self::Network(problem) => problem.id(),
            Self::Refusal(refusal) => refusal.into(),
        }
    }
}

impl EntityMetadataProvider for LicenseProblem {
    fn color(&self) -> Color {
        Color::Red
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Network(problem) => problem.icon(),
            Self::Refusal(_) => Icon::KeyRound,
        }
    }
}

impl TypeMetadataProvider for LicenseProblem {
    fn name(&self) -> &'static str {
        match self {
            Self::Network(problem) => problem.name(),
            Self::Refusal(refusal) => match refusal {
                LicenseRefusal::KeyMalformed => "Key incomplete or altered",
                LicenseRefusal::KeyRegenerated => "Key replaced",
                LicenseRefusal::OrganizationMissing => "Organization gone",
                LicenseRefusal::PlanHasNoKey => "Plan has no key",
                LicenseRefusal::InstanceLimit => "Too many servers",
                LicenseRefusal::KeyRefused => "Key refused",
            },
        }
    }

    /// Cause and next step, in the banners and the troubleshooting checklist. Its links are
    /// [`LicenseProblemSlot`]s.
    fn description(&self) -> &'static str {
        match self {
            Self::Network(problem) => match problem {
                NetworkProblem::Dns => {
                    "This server could not resolve app.scanopy.net, so it stays read-only. Check its DNS settings. It keeps retrying."
                }
                NetworkProblem::Connect => {
                    "This server could not connect to app.scanopy.net, so it stays read-only. Allow outbound HTTPS to it, or set {proxy} if your network requires a proxy. It keeps retrying."
                }
                NetworkProblem::Timeout => {
                    "app.scanopy.net did not answer in time, so this server stays read-only. Allow outbound HTTPS to it, or set {proxy} if your network requires a proxy. It keeps retrying."
                }
                NetworkProblem::UntrustedCertificate => {
                    "This server does not trust the certificate it received for app.scanopy.net, so it stays read-only. If your network intercepts TLS, set {ca_bundle} to your CA bundle. It keeps retrying."
                }
                NetworkProblem::CertificateDates => {
                    "This server rejected the license server's certificate as outside its validity dates, so it stays read-only. Check this server's clock. It keeps retrying."
                }
                NetworkProblem::Proxy => {
                    "A proxy or firewall answered instead of app.scanopy.net, so this server stays read-only. Allow it through to app.scanopy.net. It keeps retrying."
                }
                NetworkProblem::ServerError => {
                    "app.scanopy.net returned an error, so this server stays read-only for now. It keeps retrying."
                }
                NetworkProblem::RateLimited => {
                    "app.scanopy.net is rate limiting this address, so this server stays read-only for now. It keeps retrying."
                }
            },
            Self::Refusal(refusal) => match refusal {
                LicenseRefusal::KeyMalformed => {
                    "This license key is incomplete or altered, so the server is read-only. Copy it again from {license} in Scanopy Cloud, set SCANOPY_LICENSE_KEY, and restart the server."
                }
                LicenseRefusal::KeyRegenerated => {
                    "This license key was replaced, so the server is read-only. Copy the current key from {license} in Scanopy Cloud, set SCANOPY_LICENSE_KEY, and restart the server."
                }
                LicenseRefusal::OrganizationMissing => {
                    "The organization this license key belongs to no longer exists, so the server is read-only. Contact {email}."
                }
                LicenseRefusal::PlanHasNoKey => {
                    "This organization's plan has no license key, so the server is read-only. Choose a {plans} in Scanopy Cloud, then restart this server."
                }
                LicenseRefusal::InstanceLimit => {
                    "This license key already runs on as many servers as your plan covers, so this server is read-only. Delete a server you no longer run under {license} in Scanopy Cloud, then restart this one."
                }
                LicenseRefusal::KeyRefused => {
                    "Scanopy Cloud refused this license key, so the server is read-only. Copy it again from {license} in Scanopy Cloud, set SCANOPY_LICENSE_KEY, and restart the server."
                }
            },
        }
    }
}

impl LicenseProblem {
    /// Every problem a server can report.
    pub fn all() -> Vec<Self> {
        NetworkProblem::iter()
            .map(Self::Network)
            .chain(LicenseRefusal::iter().map(Self::Refusal))
            .collect()
    }

    /// Cause and next step for the server log.
    pub fn log_message(self) -> String {
        match self {
            Self::Network(problem) => problem.cause("the license server", "this server"),
            Self::Refusal(refusal) => refusal.log_message(),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A link the log doesn't name would print its braces.
    #[test]
    fn a_log_message_names_every_link() {
        for problem in LicenseProblem::all() {
            let message = problem.log_message();
            assert!(!message.contains('{'), "{message}");
        }
    }
}

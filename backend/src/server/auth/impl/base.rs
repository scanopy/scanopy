use crate::server::{
    auth::access::Assignment,
    config::DeploymentType,
    organizations::r#impl::{base::UseCase, intent::SignupIntent},
    shared::telemetry::{Disclosed, Redacted, redact},
    users::r#impl::permissions::UserOrgPermissions,
};
use email_address::EmailAddress;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use uuid::Uuid;

pub struct LoginRegisterParams {
    pub provision_org: ProvisionOrg,
    pub permissions: Option<UserOrgPermissions>,
    pub ip: IpAddr,
    pub user_agent: Option<String>,
    pub site_assignments: Vec<Assignment>,
    /// The address an accepted invite was emailed to. Registering with it counts as proof
    /// of the address.
    pub invited_as: Option<EmailAddress>,
}

// Built once per sign-up and never stored, so `New` carrying the whole setup costs nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum ProvisionOrg {
    New(PendingSetup),
    Existing(Uuid),
}

impl ProvisionOrg {
    pub fn is_new(&self) -> bool {
        matches!(self, ProvisionOrg::New(_))
    }

    pub fn is_existing(&self) -> bool {
        matches!(self, ProvisionOrg::Existing(_))
    }
}

pub struct ProvisionUserParams {
    pub email: EmailAddress,
    pub password_hash: Option<String>,
    pub oidc_subject: Option<String>,
    pub oidc_provider: Option<String>,
    pub provision_org: ProvisionOrg,
    pub permissions: Option<UserOrgPermissions>,
    pub site_assignments: Vec<Assignment>,
    /// Whether the user ticked the terms checkbox. Recorded only where acceptance is collected
    /// ([`DeploymentType::requires_terms_acceptance`]).
    pub terms_accepted: bool,
    pub email_verified: bool,
    /// Where this server runs. A self-hosted server gives a new org its
    /// license plan and caps how many orgs exist; cloud leaves the plan to
    /// checkout.
    pub deployment_type: DeploymentType,
    /// The signup request's address and agent, for the `OrgCreated` event a new org publishes.
    pub ip_address: std::net::IpAddr,
    pub user_agent: Option<String>,
}

/// The first site requested at signup. `provision_user` creates it; it is
/// also carried on `OrgCreated` for telemetry.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    utoipa::ToSchema,
)]
pub struct PendingSiteSetup {
    /// Name the user gave the site.
    #[schema(value_type = String)]
    pub name: Redacted<String>,
    /// Id assigned at setup, before the site exists.
    #[serde(alias = "network_id")]
    pub site_id: Uuid,
}

/// Setup data collected before registration (org name, site, use case)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingSetup {
    pub org_name: String,
    /// `None` when the signup is a self-hosted license buyer.
    #[serde(alias = "network")]
    pub site: Option<PendingSiteSetup>,
    /// Use case selection. `Other` until `/onboarding-step` saves the signup's choice.
    pub use_case: UseCase,
    /// The signup's other answers. Defaulted so a session saved before they existed still loads.
    #[serde(default)]
    pub answers: SignupAnswers,
    /// Where the signup first came from, as `/setup` received it. Sent to PostHog with
    /// `OrgCreated`, never stored on the org.
    #[serde(default)]
    pub first_touch: Option<FirstTouch>,
}

/// The visit that first brought a signup to scanopy.net: the campaign tags on the link it
/// arrived from, the referring site's host, the page it landed on and when. The website and the
/// app collect it, so every value is untrusted browser input until [`Self::sanitized`] runs.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Default,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    utoipa::ToSchema,
)]
pub struct FirstTouch {
    /// `utm_source` of the first visit.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub source: Option<Disclosed<String>>,
    /// `utm_medium` of the first visit.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub medium: Option<Disclosed<String>>,
    /// `utm_campaign` of the first visit.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub campaign: Option<Disclosed<String>>,
    /// `utm_content` of the first visit.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub content: Option<Disclosed<String>>,
    /// Host of the site that referred the first visit.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub referrer: Option<Disclosed<String>>,
    /// Path of the first page visited.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    #[telemetry(
        reason = "campaign tags, a host and a path; `sanitized` drops any value holding an email or IP address"
    )]
    pub landing_path: Option<Disclosed<String>>,
    /// When the first visit happened. A value that doesn't parse reads as absent.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::deserialize_lenient_option"
    )]
    pub first_seen_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl FirstTouch {
    /// The longest value kept, in characters. Longer values are cut.
    const MAX_LEN: usize = 200;

    /// Each value trimmed and capped at [`Self::MAX_LEN`], empty values and values holding an email
    /// or IP address dropped, and `None` when nothing is left. Attribution input never fails a
    /// signup.
    pub fn sanitized(self) -> Option<FirstTouch> {
        let clean = |value: Option<Disclosed<String>>| {
            value
                .map(|v| {
                    v.into_inner()
                        .trim()
                        .chars()
                        .take(Self::MAX_LEN)
                        .collect::<String>()
                })
                .filter(|v| !v.is_empty() && !holds_contact_or_address(v))
                .map(Disclosed)
        };
        let touch = FirstTouch {
            source: clean(self.source),
            medium: clean(self.medium),
            campaign: clean(self.campaign),
            content: clean(self.content),
            referrer: clean(self.referrer),
            landing_path: clean(self.landing_path),
            first_seen_at: self.first_seen_at,
        };
        (touch != FirstTouch::default()).then_some(touch)
    }
}

/// Whether any word of `value` is an email or IP address, as telemetry redaction tells them.
fn holds_contact_or_address(value: &str) -> bool {
    value
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '&' | '=' | ',' | ';'))
        .any(|word| redact::is_email(word) || redact::is_ip(word))
}

/// The signup's answers beside the use case, saved by `/onboarding-step` and stored on the org.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignupAnswers {
    /// `None` when the intent step was never answered, empty when it was skipped.
    pub intents: Option<Vec<SignupIntent>>,
    /// The text typed for "Something else" as an intent.
    pub intent_other: Option<String>,
}

impl SignupAnswers {
    /// Overwrite each answer `update` carries, keeping the rest.
    pub fn merge(&mut self, update: SignupAnswers) {
        if update.intents.is_some() {
            self.intents = update.intents;
        }
        if update.intent_other.is_some() {
            self.intent_other = update.intent_other;
        }
    }

    /// The answers as stored on the org: the intent free text only where "Something else" was
    /// picked, so a signup that typed text and then chose another option keeps none of it.
    pub fn stored(self) -> SignupAnswers {
        let picked_other_intent = self
            .intents
            .as_ref()
            .is_some_and(|intents| intents.contains(&SignupIntent::Other));
        SignupAnswers {
            intent_other: self.intent_other.filter(|_| picked_other_intent),
            intents: self.intents,
        }
    }
}

#[cfg(test)]
mod first_touch_tests {
    use super::*;

    fn value(text: &str) -> Option<Disclosed<String>> {
        Some(Disclosed(text.to_string()))
    }

    /// Values are trimmed and capped, and a value holding an email or IP address is dropped while
    /// the rest of the first touch stays.
    #[test]
    fn sanitized_keeps_clean_values_and_drops_contact_data() {
        let touch = FirstTouch {
            source: value("  reddit  "),
            medium: value(&"x".repeat(500)),
            campaign: value("mail jane@example.com"),
            content: value("from 203.0.113.7"),
            referrer: value("www.google.com"),
            landing_path: value("/pricing"),
            first_seen_at: None,
        }
        .sanitized()
        .expect("kept");

        assert_eq!(touch.source, value("reddit"));
        assert_eq!(touch.medium.as_deref().map(String::len), Some(200));
        assert_eq!(touch.campaign, None);
        assert_eq!(touch.content, None);
        assert_eq!(touch.referrer, value("www.google.com"));
        assert_eq!(touch.landing_path, value("/pricing"));
    }

    /// A first touch with nothing usable left is no first touch, so the signup sends none.
    #[test]
    fn sanitized_drops_an_empty_first_touch() {
        let touch = FirstTouch {
            source: value("   "),
            referrer: value("10.0.0.1"),
            ..FirstTouch::default()
        };
        assert_eq!(touch.sanitized(), None);
    }

    /// A malformed timestamp reads as absent rather than failing the signup request.
    #[test]
    fn a_malformed_timestamp_reads_as_absent() {
        let touch: FirstTouch = serde_json::from_value(
            serde_json::json!({"source": "reddit", "first_seen_at": "yesterday"}),
        )
        .expect("parses");
        assert_eq!(touch.first_seen_at, None);
        assert_eq!(touch.source, value("reddit"));
    }

    /// A signup session saved before first touch existed still loads.
    #[test]
    fn a_pending_setup_saved_without_first_touch_loads() {
        let setup: PendingSetup = serde_json::from_value(serde_json::json!({
            "org_name": "Acme",
            "site": null,
            "use_case": "other",
        }))
        .expect("loads");
        assert_eq!(setup.first_touch, None);
    }
}

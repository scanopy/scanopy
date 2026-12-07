use std::net::{IpAddr, Ipv4Addr};

use chrono::{DateTime, NaiveDate, Utc};
use email_address::EmailAddress;
use serde::{Deserialize, Serialize};
use strum::{EnumDiscriminants, EnumIter, IntoStaticStr};
use uuid::Uuid;

use crate::server::users::r#impl::base::User;

/// How the user accepted the terms. One variant per path that collects acceptance.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, EnumDiscriminants)]
#[strum_discriminants(derive(
    EnumIter,
    IntoStaticStr,
    strum::EnumString,
    strum::AsRefStr,
    strum::VariantNames,
    Hash,
    Serialize,
    Deserialize
))]
#[serde(tag = "type")]
pub enum TermsAcceptanceMethod {
    /// The terms checkbox on the password sign-up form, creating a new organization.
    #[default]
    PasswordSignUp,
    /// The terms checkbox on the password sign-up form, joining an organization by invite.
    PasswordInviteSignUp,
    /// The terms checkbox before signing up with an identity provider, creating a new
    /// organization.
    OidcSignUp { provider: String },
    /// The terms checkbox before signing up with an identity provider, joining an organization by
    /// invite.
    OidcInviteSignUp { provider: String },
    /// The re-acceptance dialog shown after the terms change.
    Reacceptance,
}

impl TermsAcceptanceMethod {
    /// The method for a sign-up: `oidc_provider` is the provider's slug for an OIDC sign-up, and
    /// `invited` is whether the user joins an existing organization.
    pub fn sign_up(oidc_provider: Option<String>, invited: bool) -> Self {
        match (oidc_provider, invited) {
            (None, false) => Self::PasswordSignUp,
            (None, true) => Self::PasswordInviteSignUp,
            (Some(provider), false) => Self::OidcSignUp { provider },
            (Some(provider), true) => Self::OidcInviteSignUp { provider },
        }
    }

    pub fn oidc_provider(&self) -> Option<&str> {
        match self {
            Self::OidcSignUp { provider } | Self::OidcInviteSignUp { provider } => Some(provider),
            Self::PasswordSignUp | Self::PasswordInviteSignUp | Self::Reacceptance => None,
        }
    }

    /// Rebuild from the stored `method` and `oidc_provider` columns.
    pub fn from_columns(
        method: TermsAcceptanceMethodDiscriminants,
        oidc_provider: Option<String>,
    ) -> anyhow::Result<Self> {
        use TermsAcceptanceMethodDiscriminants as D;
        let provider = || {
            oidc_provider
                .clone()
                .ok_or_else(|| anyhow::anyhow!("{method:?} acceptance has no oidc_provider"))
        };
        Ok(match method {
            D::PasswordSignUp => Self::PasswordSignUp,
            D::PasswordInviteSignUp => Self::PasswordInviteSignUp,
            D::OidcSignUp => Self::OidcSignUp {
                provider: provider()?,
            },
            D::OidcInviteSignUp => Self::OidcInviteSignUp {
                provider: provider()?,
            },
            D::Reacceptance => Self::Reacceptance,
        })
    }
}

/// What a path that collects acceptance knows: how, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermsAcceptanceRequest {
    pub method: TermsAcceptanceMethod,
    pub ip_address: IpAddr,
    /// The name of the organization the user is in, copied onto the record so it survives the
    /// organization.
    pub organization_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermsAcceptanceBase {
    /// Cleared when the user is deleted; the record keeps [`Self::email`].
    pub user_id: Option<Uuid>,
    /// The organization the user is in when they accept; the one being created, at sign-up.
    /// Cleared when the organization is deleted; the record keeps [`Self::organization_name`].
    pub organization_id: Option<Uuid>,
    /// The user's address when they accepted.
    pub email: EmailAddress,
    pub organization_name: String,
    /// The effective date of the terms in force when they accept
    /// ([`crate::server::auth::terms_gate::terms_version_in_force`]).
    pub terms_version: NaiveDate,
    /// The client address, from `ClientIp`, which honors `SCANOPY_CLIENT_IP_SOURCE`.
    pub ip_address: IpAddr,
    pub method: TermsAcceptanceMethod,
    /// When the retention sweep first found `user_id` cleared. The sweep deletes the record
    /// [`crate::server::terms_acceptances::service::TERMS_ACCEPTANCE_RETENTION`] later.
    pub user_deleted_at: Option<DateTime<Utc>>,
}

impl Default for TermsAcceptanceBase {
    fn default() -> Self {
        Self {
            user_id: None,
            organization_id: None,
            email: EmailAddress::new_unchecked(""),
            organization_name: String::new(),
            terms_version: NaiveDate::MIN,
            ip_address: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            method: TermsAcceptanceMethod::default(),
            user_deleted_at: None,
        }
    }
}

/// One acceptance. `created_at` is when the user accepted, by the server clock, and equals the
/// `terms_accepted_at` written with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermsAcceptance {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub base: TermsAcceptanceBase,
}

impl TermsAcceptance {
    pub fn new(base: TermsAcceptanceBase) -> Self {
        Self {
            id: Uuid::new_v4(),
            created_at: crate::server::shared::clock::now(),
            base,
        }
    }

    /// The record of `user`, in their organization, accepting the terms in force at
    /// `accepted_at`.
    pub fn at(accepted_at: DateTime<Utc>, user: &User, request: TermsAcceptanceRequest) -> Self {
        Self {
            id: Uuid::new_v4(),
            created_at: accepted_at,
            base: TermsAcceptanceBase {
                user_id: Some(user.id),
                organization_id: Some(user.base.organization_id),
                email: user.base.email.clone(),
                organization_name: request.organization_name,
                terms_version: crate::server::auth::terms_gate::terms_version_in_force(
                    accepted_at.date_naive(),
                ),
                ip_address: request.ip_address,
                method: request.method,
                user_deleted_at: None,
            },
        }
    }
}

impl std::fmt::Display for TermsAcceptance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "TermsAcceptance {} (version {})",
            self.id, self.base.terms_version
        )
    }
}

//! A request from a self-hosted server, authenticated by its online license key. Scanopy Cloud
//! answers these: the entitlement check-in, and the installer's settings fetch and install
//! reports.

use std::num::NonZeroU32;
use std::sync::OnceLock;
use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use governor::{Quota, RateLimiter, clock::DefaultClock, state::keyed::DashMapStateStore};
use uuid::Uuid;

use super::mint::LicenseIssuer;
use super::online::OnlineKeyClaims;
use super::types::LicenseStatus;
use crate::server::config::AppState;
use crate::server::license::types::LicenseKeyType;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::ApiError;

type OrgRateLimiter = RateLimiter<Uuid, DashMapStateStore<Uuid>, DefaultClock>;

/// Which per-organization cap a request counts against. Keyed only after the key's signature
/// checks out, so unsigned junk never reaches a real org's quota (the global per-IP limiter
/// covers that).
#[derive(Debug, Clone, Copy)]
pub enum LicensedRequest {
    /// One request per 10 seconds sustained, bursts of 10: room for several servers sharing one
    /// org's key.
    Entitlement,
    /// An install reports up to ten stages within a minute, and a retry runs them again.
    Install,
}

impl LicensedRequest {
    fn limiter(self) -> &'static OrgRateLimiter {
        static ENTITLEMENT: OnceLock<OrgRateLimiter> = OnceLock::new();
        static INSTALL: OnceLock<OrgRateLimiter> = OnceLock::new();
        let (cell, period, burst) = match self {
            Self::Entitlement => (&ENTITLEMENT, Duration::from_secs(10), 10),
            Self::Install => (&INSTALL, Duration::from_secs(2), 30),
        };
        cell.get_or_init(|| {
            RateLimiter::dashmap(
                Quota::with_period(period)
                    .expect("a nonzero period")
                    .allow_burst(NonZeroU32::new(burst).expect("a nonzero burst")),
            )
        })
    }
}

/// The organization behind a valid online license key on a license plan.
#[derive(Debug, Clone)]
pub struct LicensedServer {
    pub organization: Organization,
    pub claims: OnlineKeyClaims,
}

impl LicensedServer {
    /// Check `key` the way every licensed request is checked: its signature and type, the
    /// per-organization cap, that its organization exists, that it is the organization's current
    /// key, and that the plan carries a key.
    pub async fn verify(
        state: &AppState,
        key: &str,
        request: LicensedRequest,
    ) -> Result<Self, ApiError> {
        let issuer = state
            .license_issuer
            .as_deref()
            .ok_or_else(|| ApiError::internal_error("License signing is not configured"))?;
        let claims = issuer
            .decode_online_key(key)
            .map_err(|e| ApiError::bad_request(&e.to_string()))?;
        let organization_id = Uuid::parse_str(&claims.org_id)
            .map_err(|_| ApiError::bad_request("License key names an invalid organization"))?;

        if request.limiter().check_key(&organization_id).is_err() {
            return Err(ApiError::too_many_requests(
                "Too many license requests for this organization. Try again shortly.".to_string(),
            ));
        }

        let organization = state
            .services
            .organization_service
            .get_by_id(&organization_id)
            .await?
            .ok_or_else(ApiError::license_organization_missing)?;
        if i64::from(claims.key_version) != organization.base.license_key_version {
            return Err(ApiError::license_key_regenerated());
        }
        // A 403 is final on the self-hosted side, so a server still running the key of an org
        // that moved to a cloud plan locks at this check.
        if organization.base.plan.license_plan().is_none() {
            return Err(ApiError::license_plan_has_no_key());
        }
        Ok(Self {
            organization,
            claims,
        })
    }
}

/// The installer's requests carry the key as `Authorization: Bearer <key>`.
impl<S> FromRequestParts<S> for LicensedServer
where
    S: Send + Sync + AsRef<AppState>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let key = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| ApiError::unauthorized("A license key is required".to_string()))?;
        Self::verify(state.as_ref(), key.trim(), LicensedRequest::Install).await
    }
}

/// The organization behind a license key presented to read its saved server setup: an online key,
/// checked as [`LicensedServer`] checks it, or an air-gapped key. `scanopy server download` runs
/// on a machine with internet access and fetches an air-gapped server's setup with that server's
/// key. It also reports the download's progress, on the setup's server only. Entitlements take
/// [`LicensedServer`].
///
/// An air-gapped key can't be revoked before it expires, so a regenerated online key doesn't stop
/// it. The setup it reads is the organization's own, for the key holder who installs from it.
#[derive(Debug, Clone)]
pub struct LicensedInstall {
    pub organization: Organization,
    /// The key presented: online, or air-gapped. A setup is read for the key type it was saved for.
    pub key_type: LicenseKeyType,
}

/// Which kind of key a setup read presents, from its signature alone.
#[derive(Debug, PartialEq, Eq)]
enum InstallKey {
    Online,
    AirGapped(Uuid),
}

fn classify_install_key(issuer: &LicenseIssuer, key: &str) -> Result<InstallKey, ApiError> {
    if issuer.decode_online_key(key).is_ok() {
        return Ok(InstallKey::Online);
    }
    let claims = match issuer.validate_offline_key(key) {
        LicenseStatus::Valid(claims) => claims,
        LicenseStatus::Expired(_) => {
            return Err(ApiError::forbidden(
                "This air-gapped license key has expired. Generate a new one in Scanopy Cloud.",
            ));
        }
        _ => return Err(ApiError::bad_request("This isn't a Scanopy license key")),
    };
    claims
        .org_id
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok())
        .map(InstallKey::AirGapped)
        .ok_or_else(|| ApiError::bad_request("This license key names no organization"))
}

/// An air-gapped key reads the setup only while its organization's plan still carries air-gapped
/// deployment, the condition the key was minted under.
fn check_air_gapped_plan(organization: &Organization) -> Result<(), ApiError> {
    if organization.base.plan.license_plan().is_none() {
        return Err(ApiError::license_plan_has_no_key());
    }
    if !organization.base.plan.features().air_gapped_deployment {
        return Err(ApiError::forbidden(
            "This organization's plan no longer includes air-gapped deployment.",
        ));
    }
    Ok(())
}

impl LicensedInstall {
    pub async fn verify(state: &AppState, key: &str) -> Result<Self, ApiError> {
        let issuer = state
            .license_issuer
            .as_deref()
            .ok_or_else(|| ApiError::internal_error("License signing is not configured"))?;
        let organization_id = match classify_install_key(issuer, key)? {
            InstallKey::Online => {
                let LicensedServer { organization, .. } =
                    LicensedServer::verify(state, key, LicensedRequest::Install).await?;
                return Ok(Self {
                    organization,
                    key_type: LicenseKeyType::Online,
                });
            }
            InstallKey::AirGapped(id) => id,
        };
        if LicensedRequest::Install
            .limiter()
            .check_key(&organization_id)
            .is_err()
        {
            return Err(ApiError::too_many_requests(
                "Too many license requests for this organization. Try again shortly.".to_string(),
            ));
        }
        let organization = state
            .services
            .organization_service
            .get_by_id(&organization_id)
            .await?
            .ok_or_else(ApiError::license_organization_missing)?;
        check_air_gapped_plan(&organization)?;
        Ok(Self {
            organization,
            key_type: LicenseKeyType::Offline,
        })
    }
}

impl<S> FromRequestParts<S> for LicensedInstall
where
    S: Send + Sync + AsRef<AppState>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let key = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| ApiError::unauthorized("A license key is required".to_string()))?;
        Self::verify(state.as_ref(), key.trim()).await
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::server::billing::plans::{get_self_hosted_plus_plan, get_self_hosted_standard_plan};
    use crate::server::billing::types::base::PlanStatus;
    use crate::server::license::mint::tests::test_issuer;

    /// An air-gapped key the test issuer signs, shown as expiring at `intended_exp`.
    fn signed(intended_exp: chrono::DateTime<chrono::Utc>, org_id: Option<&str>) -> String {
        use crate::server::license::{crypto, mint};
        let claims = mint::license_claims(
            crate::server::shared::clock::now() - Duration::days(400),
            intended_exp,
            org_id.map(str::to_string),
            None,
        );
        mint::sign_license(
            &claims,
            &crypto::encoding_key_from_pem(crypto::test_keys::PRIVATE_KEY).unwrap(),
        )
        .unwrap()
    }

    /// An org on Plus that has paid, so an air-gapped key can be minted for it.
    fn paid_plus_org() -> Organization {
        let now = crate::server::shared::clock::now();
        let mut org = Organization {
            id: Uuid::new_v4(),
            ..Default::default()
        };
        org.base.plan = get_self_hosted_plus_plan();
        org.base.license_paid_through = Some(now + Duration::days(365));
        org.base.has_payment_method = true;
        org.base.plan_status = Some(PlanStatus::Active);
        org.base.trial_end_date = Some(now - Duration::days(1));
        org
    }

    #[test]
    fn an_air_gapped_key_names_its_organization_and_an_online_key_takes_the_online_check() {
        let issuer = test_issuer();
        let org = paid_plus_org();
        let now = crate::server::shared::clock::now();

        let air_gapped = issuer.mint_offline_key(&org, now, None).unwrap();
        assert_eq!(
            classify_install_key(&issuer, &air_gapped).unwrap(),
            InstallKey::AirGapped(org.id)
        );

        let online = issuer.mint_online_key(&org, now).unwrap();
        assert_eq!(
            classify_install_key(&issuer, &online).unwrap(),
            InstallKey::Online
        );
    }

    #[test]
    fn expired_malformed_and_organizationless_keys_are_refused() {
        let issuer = test_issuer();
        let now = crate::server::shared::clock::now();

        assert!(classify_install_key(&issuer, "not-a-key").is_err());

        let org = paid_plus_org().id.to_string();
        let expired = signed(now - Duration::days(30), Some(&org));
        assert!(classify_install_key(&issuer, &expired).is_err());
        assert!(
            classify_install_key(&issuer, &signed(now + Duration::days(30), Some(&org))).is_ok()
        );

        let unowned = signed(now + Duration::days(30), None);
        assert!(classify_install_key(&issuer, &unowned).is_err());
    }

    #[test]
    fn an_air_gapped_key_stops_reading_the_setup_once_the_plan_drops_air_gapped_deployment() {
        let org = paid_plus_org();
        assert!(check_air_gapped_plan(&org).is_ok());

        let mut downgraded = org;
        downgraded.base.plan = get_self_hosted_standard_plan();
        assert!(check_air_gapped_plan(&downgraded).is_err());
    }
}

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

use super::online::OnlineKeyClaims;
use crate::server::config::AppState;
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

//! Minting license keys and entitlements.
//!
//! The one signing path shared by the `license` CLI (hand-issued keys) and the
//! cloud server (keys and entitlements minted from an organization's state).
//! Nothing minted here is stored: every key is rebuilt on demand from the org's
//! plan, `license_paid_through`, and `license_key_version`.

use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use thiserror::Error;

use super::crypto;
use super::online::{ONLINE_KEY_SUBJECT, OnlineKeyClaims};
use super::types::{LicenseClaims, LicensePlan, LicenseStatus};
use crate::server::billing::types::base::PlanStatus;
use crate::server::organizations::r#impl::base::Organization;

/// `sub` claim of offline keys and entitlements.
pub const LICENSE_SUBJECT: &str = "scanopy-license";

/// `iss` claim of every key and entitlement.
pub const LICENSE_ISSUER: &str = "scanopy";

/// Days a server keeps running past the license's expiry, with a banner in the app, before it
/// turns read-only. Hard-coded: per-tier grace is explicitly out of scope.
pub const GRACE_PERIOD_DAYS: i64 = 7;

/// Days past `license_paid_through` before an org's offline key or
/// entitlement reaches its expiry (`intended_exp`), so a renewal paid on its due
/// date reaches an instance before any expiry banner shows.
pub const PAID_THROUGH_BUFFER_DAYS: i64 = 7;

/// Days a key or entitlement keeps working past `license_paid_through`.
pub const KEY_DAYS_PAST_PAID_THROUGH: i64 = PAID_THROUGH_BUFFER_DAYS + GRACE_PERIOD_DAYS;

/// When a key or entitlement minted for `paid_through` stops working and its server turns
/// read-only: the `exp` it carries, and the day every email about the key's end names.
pub fn key_stops_at(paid_through: DateTime<Utc>) -> DateTime<Utc> {
    paid_through + Duration::days(KEY_DAYS_PAST_PAID_THROUGH)
}

/// Claims of an offline-format license: `exp` is always
/// [`GRACE_PERIOD_DAYS`] past `intended_exp`.
pub fn license_claims(
    now: DateTime<Utc>,
    intended_exp: DateTime<Utc>,
    org_id: Option<String>,
    plan: Option<LicensePlan>,
) -> LicenseClaims {
    LicenseClaims {
        sub: LICENSE_SUBJECT.to_string(),
        iss: LICENSE_ISSUER.to_string(),
        iat: now.timestamp(),
        exp: (intended_exp + Duration::days(GRACE_PERIOD_DAYS)).timestamp(),
        intended_exp: intended_exp.timestamp(),
        org_id,
        plan,
        paid_through: None,
    }
}

pub fn sign_license(
    claims: &LicenseClaims,
    key: &EncodingKey,
) -> jsonwebtoken::errors::Result<String> {
    jsonwebtoken::encode(&Header::new(Algorithm::EdDSA), claims, key)
}

pub fn online_key_claims(now: DateTime<Utc>, org_id: String, key_version: u32) -> OnlineKeyClaims {
    OnlineKeyClaims {
        sub: ONLINE_KEY_SUBJECT.to_string(),
        iss: LICENSE_ISSUER.to_string(),
        iat: now.timestamp(),
        org_id,
        key_version,
    }
}

pub fn sign_online_key(
    claims: &OnlineKeyClaims,
    key: &EncodingKey,
) -> jsonwebtoken::errors::Result<String> {
    jsonwebtoken::encode(&Header::new(Algorithm::EdDSA), claims, key)
}

#[derive(Debug, Error)]
pub enum OnlineKeyError {
    #[error("malformed or badly signed online license key: {0}")]
    Invalid(#[from] jsonwebtoken::errors::Error),
    #[error("not an online license key")]
    WrongSubject,
}

/// Verify an online key's signature and claims. Online keys carry no `exp`,
/// so expiry validation is off; validity comes from the org's current state.
pub fn decode_online_key(
    token: &str,
    key: &DecodingKey,
) -> Result<OnlineKeyClaims, OnlineKeyError> {
    let mut validation = Validation::new(Algorithm::EdDSA);
    validation.set_issuer(&[LICENSE_ISSUER]);
    validation.set_required_spec_claims(&["sub", "iss", "iat"]);
    validation.validate_exp = false;

    let claims = jsonwebtoken::decode::<OnlineKeyClaims>(token, key, &validation)?.claims;
    if claims.sub != ONLINE_KEY_SUBJECT {
        return Err(OnlineKeyError::WrongSubject);
    }
    Ok(claims)
}

#[derive(Debug, Error)]
pub enum MintError {
    #[error("organization is not on a self-hosted license plan")]
    NotLicensed,
    #[error("offline license keys require a plan with air-gapped deployment")]
    OfflineNotIncluded,
    #[error("air-gapped keys need a trial or a paid subscription")]
    OfflineRequiresPayment,
    #[error("air-gapped keys are available once your overdue invoice is paid")]
    OfflineAwaitingPayment,
    #[error("organization has no paid-through date")]
    NoPaidThrough,
    #[error("license key version is out of range")]
    KeyVersionOutOfRange,
    #[error("failed to sign license: {0}")]
    Signing(#[from] jsonwebtoken::errors::Error),
}

/// Signs keys and entitlements for organizations. Present on the cloud only,
/// built from `ServerConfig::license_signing_key`.
pub struct LicenseIssuer {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

impl LicenseIssuer {
    pub fn new(encoding: EncodingKey, decoding: DecodingKey) -> Self {
        Self { encoding, decoding }
    }

    /// Issuer that signs with `signing_key_pem` and verifies with the public
    /// key embedded in every Scanopy build.
    pub fn from_pem(signing_key_pem: &str) -> anyhow::Result<Self> {
        Ok(Self::new(
            crypto::encoding_key_from_pem(signing_key_pem)?,
            crypto::decoding_key(),
        ))
    }

    pub fn decode_online_key(&self, token: &str) -> Result<OnlineKeyClaims, OnlineKeyError> {
        decode_online_key(token, &self.decoding)
    }

    /// Validate an air-gapped key against the key this issuer verifies with.
    pub fn validate_offline_key(&self, token: &str) -> LicenseStatus {
        crate::server::license::key::LicenseKey::new(token.to_string())
            .validate_with(&self.decoding)
    }

    /// Mint the entitlement returned to an instance presenting a valid online
    /// key. Skips the air-gap check: entitlements are only ever handed to a
    /// server that phoned home.
    pub fn mint_entitlement(
        &self,
        org: &Organization,
        now: DateTime<Utc>,
    ) -> Result<String, MintError> {
        let plan = licensed_plan(org)?;
        self.mint_paid_through(org, Some(plan), "entitlement", now)
    }

    /// Mint the org's online key. Deterministic: the same `issued_at` and key
    /// version sign to a byte-identical string, so copying the key twice hands
    /// back the same value. `issued_at` comes from
    /// `OrganizationService::license_key_issued_at`. This re-signs the key the
    /// org already holds, so it publishes nothing.
    pub fn mint_online_key(
        &self,
        org: &Organization,
        issued_at: DateTime<Utc>,
    ) -> Result<String, MintError> {
        licensed_plan(org)?;
        let key_version = u32::try_from(org.base.license_key_version)
            .map_err(|_| MintError::KeyVersionOutOfRange)?;
        let claims = online_key_claims(issued_at, org.id.to_string(), key_version);
        Ok(sign_online_key(&claims, &self.encoding)?)
    }

    /// The air-gap check lives here, in the mint path, so it holds whichever
    /// caller asks for an offline key.
    ///
    /// `unpaid_from` is the start of the earliest license period an open,
    /// unpaid invoice bills for (read from Stripe by the caller). An invoice
    /// that isn't overdue gets a key to its provisional paid-through date, the
    /// same date an online key runs to. Once the subscription is past due, an
    /// offline key cannot be taken back once minted, so a new key only covers
    /// what has actually been paid
    /// ([`Organization::air_gapped_key_paid_through`]).
    pub fn mint_offline_key(
        &self,
        org: &Organization,
        now: DateTime<Utc>,
        unpaid_from: Option<DateTime<Utc>>,
    ) -> Result<String, MintError> {
        let license_plan = licensed_plan(org)?;
        if !org.base.plan.features().air_gapped_deployment {
            return Err(MintError::OfflineNotIncluded);
        }
        let paid_through = org.air_gapped_key_paid_through(unpaid_from);
        if !covers_offline_key(org, paid_through) {
            return Err(if unpaid_from.is_some() {
                MintError::OfflineAwaitingPayment
            } else {
                MintError::OfflineRequiresPayment
            });
        }
        if unpaid_from.is_some() && paid_through.is_none_or(|paid_through| paid_through <= now) {
            return Err(MintError::OfflineAwaitingPayment);
        }
        self.mint_until(org, paid_through, Some(license_plan), "offline", now)
    }

    fn mint_paid_through(
        &self,
        org: &Organization,
        plan: Option<LicensePlan>,
        key_type: &'static str,
        now: DateTime<Utc>,
    ) -> Result<String, MintError> {
        self.mint_until(org, org.base.license_paid_through, plan, key_type, now)
    }

    fn mint_until(
        &self,
        org: &Organization,
        paid_through: Option<DateTime<Utc>>,
        plan: Option<LicensePlan>,
        key_type: &'static str,
        now: DateTime<Utc>,
    ) -> Result<String, MintError> {
        let paid_through = paid_through.ok_or(MintError::NoPaidThrough)?;
        let intended_exp = paid_through + Duration::days(PAID_THROUGH_BUFFER_DAYS);
        let claims = LicenseClaims {
            paid_through: Some(paid_through.timestamp()),
            ..license_claims(now, intended_exp, Some(org.id.to_string()), plan)
        };
        let token = sign_license(&claims, &self.encoding)?;
        tracing::info!(
            organization_id = %org.id,
            key_type,
            plan = ?plan,
            expires_at = %intended_exp,
            "Minted license key"
        );
        Ok(token)
    }
}

/// Whether an air-gapped key may cover the org through `paid_through`: the
/// org has paid for that period, or it is the trial it is running.
///
/// An air-gapped key validates without ever contacting Scanopy, so once it is
/// minted nothing can take it back. That is why it needs a way to pay (a card
/// on file, or invoice billing) and a paid subscription, not just the plan
/// feature. `plan_status` alone would not do: an unconverted trial lands on
/// `Cancelled` with the plan retained, and a paid org that later lapses is
/// still entitled to the period it paid for. Paid-through moving past the
/// trial end is what proves an invoice was paid; the caller passes it with
/// any unpaid invoice's period already taken off.
///
/// A running trial is the exception: its key covers the trial and no more
/// (`paid_through` is the trial end), the same period an online trial's
/// entitlement covers, so it needs no card. Each org trials once, which caps
/// what an unpaid air-gapped key can run.
pub(crate) fn covers_offline_key(org: &Organization, paid_through: Option<DateTime<Utc>>) -> bool {
    if org.base.plan_status == Some(PlanStatus::Trialing) {
        return matches!(
            (paid_through, org.base.trial_end_date),
            (Some(paid_through), Some(trial_end)) if paid_through <= trial_end
        );
    }
    if !org.can_pay() {
        return false;
    }
    match (paid_through, org.base.trial_end_date) {
        (Some(paid_through), Some(trial_end)) => paid_through > trial_end,
        (Some(_), None) => true,
        _ => false,
    }
}

fn licensed_plan(org: &Organization) -> Result<LicensePlan, MintError> {
    org.base.plan.license_plan().ok_or(MintError::NotLicensed)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::server::billing::plans::{
        get_enterprise_plan, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
    };
    use crate::server::billing::types::base::{BillingPlan, PlanStatus};
    use crate::server::license::key::LicenseKey;
    use uuid::Uuid;

    use crate::server::license::crypto::test_keys;

    pub(crate) fn test_decoding_key() -> DecodingKey {
        DecodingKey::from_ed_pem(test_keys::PUBLIC_KEY.as_bytes()).unwrap()
    }

    pub(crate) fn test_issuer() -> LicenseIssuer {
        LicenseIssuer::new(
            crypto::encoding_key_from_pem(test_keys::PRIVATE_KEY).unwrap(),
            test_decoding_key(),
        )
    }

    fn org(plan: BillingPlan, paid_through: Option<DateTime<Utc>>) -> Organization {
        let mut org = Organization {
            id: Uuid::new_v4(),
            ..Default::default()
        };
        org.base.plan = plan;
        org.base.license_paid_through = paid_through;
        org.base.license_key_version = 3;
        org
    }

    /// An org that has paid: a card on file, out of trial, and paid-through
    /// past the trial end. That is what air-gapped keys require.
    fn paid_org(plan: BillingPlan) -> Organization {
        let trial_end = crate::server::shared::clock::now() - Duration::days(1);
        let mut org = org(plan, Some(trial_end + Duration::days(365)));
        org.base.has_payment_method = true;
        org.base.plan_status = Some(PlanStatus::Active);
        org.base.trial_end_date = Some(trial_end);
        org
    }

    #[test]
    fn online_key_round_trips() {
        let issuer = test_issuer();
        let org = org(get_self_hosted_standard_plan(), None);

        let key = issuer
            .mint_online_key(&org, crate::server::shared::clock::now())
            .unwrap();
        let claims = issuer.decode_online_key(&key).unwrap();

        assert_eq!(claims.org_id, org.id.to_string());
        assert_eq!(claims.key_version, 3);
    }

    #[test]
    fn online_key_is_the_same_string_for_one_issued_at() {
        let issuer = test_issuer();
        let mut org = org(get_self_hosted_standard_plan(), None);
        let issued_at = crate::server::shared::clock::now();

        // What "Copy key" does twice: same stamp, same version, same string.
        let first = issuer.mint_online_key(&org, issued_at).unwrap();
        assert_eq!(issuer.mint_online_key(&org, issued_at).unwrap(), first);

        // Regenerating moves both the version and the stamp.
        org.base.license_key_version += 1;
        let regenerated = issuer
            .mint_online_key(&org, issued_at + Duration::seconds(1))
            .unwrap();
        assert_ne!(regenerated, first);
    }

    #[test]
    fn entitlement_validates_with_plan_and_paid_through_expiry() {
        let issuer = test_issuer();
        let paid_through = crate::server::shared::clock::now() + Duration::days(30);
        let org = org(get_self_hosted_standard_plan(), Some(paid_through));

        let entitlement = issuer
            .mint_entitlement(&org, crate::server::shared::clock::now())
            .unwrap();
        let LicenseStatus::Valid(claims) =
            LicenseKey::new(entitlement).validate_with(&test_decoding_key())
        else {
            panic!("entitlement should validate");
        };

        assert_eq!(claims.plan, Some(LicensePlan::Standard));
        assert_eq!(claims.org_id, Some(org.id.to_string()));
        assert_eq!(claims.paid_through, Some(paid_through.timestamp()));
        let intended_exp = paid_through + Duration::days(PAID_THROUGH_BUFFER_DAYS);
        assert_eq!(claims.intended_exp, intended_exp.timestamp());
        assert_eq!(
            claims.exp,
            (intended_exp + Duration::days(GRACE_PERIOD_DAYS)).timestamp()
        );
    }

    #[test]
    fn offline_key_requires_a_trial_or_a_paid_subscription() {
        let issuer = test_issuer();
        let plan = get_self_hosted_plus_plan();
        let now = crate::server::shared::clock::now();

        // Trialing with no card: the key covers the trial and stops at its end.
        let trial_end = now + Duration::days(20);
        let mut trialing = org(plan, Some(trial_end));
        trialing.base.plan_status = Some(PlanStatus::Trialing);
        trialing.base.trial_end_date = Some(trial_end);
        let key = issuer.mint_offline_key(&trialing, now, None).unwrap();
        let LicenseStatus::Valid(claims) = LicenseKey::new(key).validate_with(&test_decoding_key())
        else {
            panic!("trial key should validate");
        };
        assert_eq!(claims.paid_through, Some(trial_end.timestamp()));

        // A trial with no trial end recorded has nothing to bound the key.
        let mut unbounded = trialing.clone();
        unbounded.base.trial_end_date = None;
        assert!(matches!(
            issuer.mint_offline_key(&unbounded, now, None),
            Err(MintError::OfflineRequiresPayment)
        ));

        // The trial lapsed: its key ran out with it.
        let mut lapsed = trialing.clone();
        lapsed.base.plan_status = Some(PlanStatus::Cancelled);
        assert!(matches!(
            issuer.mint_offline_key(&lapsed, now, None),
            Err(MintError::OfflineRequiresPayment)
        ));

        // Paid up, but the card was removed.
        let mut no_card = paid_org(plan);
        no_card.base.has_payment_method = false;
        assert!(matches!(
            issuer.mint_offline_key(&no_card, crate::server::shared::clock::now(), None),
            Err(MintError::OfflineRequiresPayment)
        ));

        // Paid-through still sitting on the trial end: no invoice has been paid.
        let mut unconverted = paid_org(plan);
        unconverted.base.license_paid_through = unconverted.base.trial_end_date;
        assert!(matches!(
            issuer.mint_offline_key(&unconverted, crate::server::shared::clock::now(), None),
            Err(MintError::OfflineRequiresPayment)
        ));

        assert!(
            issuer
                .mint_offline_key(&paid_org(plan), crate::server::shared::clock::now(), None)
                .is_ok()
        );
    }

    #[test]
    fn offline_key_runs_to_the_provisional_date_until_the_invoice_is_overdue() {
        let issuer = test_issuer();
        let plan = get_self_hosted_plus_plan();
        let now = crate::server::shared::clock::now();
        let provisional = now + Duration::days(60);
        let expires = |key: String| {
            let LicenseStatus::Valid(claims) =
                LicenseKey::new(key).validate_with(&test_decoding_key())
            else {
                panic!("offline key should validate");
            };
            claims.intended_exp
        };

        // First invoice after the trial, sent and not yet due: the key runs to
        // its provisional date (due date plus the grace period).
        let mut first_invoice = paid_org(plan);
        let trial_end = first_invoice.base.trial_end_date.unwrap();
        first_invoice.base.license_paid_through = Some(provisional);
        let key = issuer
            .mint_offline_key(&first_invoice, now, Some(trial_end))
            .unwrap();
        assert_eq!(
            expires(key),
            (provisional + Duration::days(PAID_THROUGH_BUFFER_DAYS)).timestamp()
        );

        // The same invoice overdue: nothing has been paid, so no key.
        first_invoice.base.plan_status = Some(PlanStatus::PastDue);
        assert!(matches!(
            issuer.mint_offline_key(&first_invoice, now, Some(trial_end)),
            Err(MintError::OfflineAwaitingPayment)
        ));

        // Renewal invoice open while last year is paid: the key runs to the
        // renewal's provisional date while it isn't overdue...
        let mut renewal = paid_org(plan);
        let paid_year_end = now + Duration::days(10);
        renewal.base.trial_end_date = Some(now - Duration::days(400));
        renewal.base.license_paid_through = Some(provisional);
        let key = issuer
            .mint_offline_key(&renewal, now, Some(paid_year_end))
            .unwrap();
        assert_eq!(
            expires(key),
            (provisional + Duration::days(PAID_THROUGH_BUFFER_DAYS)).timestamp()
        );

        // ...and to the end of the paid year once it is.
        renewal.base.plan_status = Some(PlanStatus::PastDue);
        let key = issuer
            .mint_offline_key(&renewal, now, Some(paid_year_end))
            .unwrap();
        assert_eq!(
            expires(key),
            (paid_year_end + Duration::days(PAID_THROUGH_BUFFER_DAYS)).timestamp()
        );
    }

    #[test]
    fn offline_key_requires_air_gapped_plan() {
        let issuer = test_issuer();

        let standard = paid_org(get_self_hosted_standard_plan());
        assert!(matches!(
            issuer.mint_offline_key(&standard, crate::server::shared::clock::now(), None),
            Err(MintError::OfflineNotIncluded)
        ));

        let plus = paid_org(get_self_hosted_plus_plan());
        let key = issuer
            .mint_offline_key(&plus, crate::server::shared::clock::now(), None)
            .unwrap();
        let LicenseStatus::Valid(claims) = LicenseKey::new(key).validate_with(&test_decoding_key())
        else {
            panic!("offline key should validate");
        };
        assert_eq!(claims.plan, Some(LicensePlan::Plus));
    }

    #[test]
    fn keys_refused_for_plans_without_a_license() {
        let issuer = test_issuer();
        let cloud = org(
            get_enterprise_plan(),
            Some(crate::server::shared::clock::now()),
        );

        assert!(matches!(
            issuer.mint_online_key(&cloud, crate::server::shared::clock::now()),
            Err(MintError::NotLicensed)
        ));
        assert!(matches!(
            issuer.mint_entitlement(&cloud, crate::server::shared::clock::now()),
            Err(MintError::NotLicensed)
        ));
        // Enterprise includes air-gapped deployment, and an org that moved
        // here from a license plan keeps its paid-through date. Still no key.
        assert!(matches!(
            issuer.mint_offline_key(
                &paid_org(get_enterprise_plan()),
                crate::server::shared::clock::now(),
                None
            ),
            Err(MintError::NotLicensed)
        ));
    }

    #[test]
    fn entitlement_requires_paid_through() {
        let issuer = test_issuer();
        let org = org(get_self_hosted_plus_plan(), None);

        assert!(matches!(
            issuer.mint_entitlement(&org, crate::server::shared::clock::now()),
            Err(MintError::NoPaidThrough)
        ));
    }

    #[test]
    fn decode_rejects_garbage_foreign_signatures_and_other_subjects() {
        let issuer = test_issuer();

        assert!(matches!(
            issuer.decode_online_key("not-a-jwt"),
            Err(OnlineKeyError::Invalid(_))
        ));

        // Signed by the test key, verified against the production public key.
        let org = org(get_self_hosted_standard_plan(), None);
        let key = issuer
            .mint_online_key(&org, crate::server::shared::clock::now())
            .unwrap();
        assert!(matches!(
            decode_online_key(&key, &test_keys::production_decoding_key()),
            Err(OnlineKeyError::Invalid(_))
        ));

        let mut claims =
            online_key_claims(crate::server::shared::clock::now(), org.id.to_string(), 0);
        claims.sub = LICENSE_SUBJECT.to_string();
        let wrong_subject = sign_online_key(
            &claims,
            &crypto::encoding_key_from_pem(test_keys::PRIVATE_KEY).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            issuer.decode_online_key(&wrong_subject),
            Err(OnlineKeyError::WrongSubject)
        ));
    }
}

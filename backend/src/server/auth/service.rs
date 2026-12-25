use crate::server::auth::r#impl::base::ProvisionOrg;
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::DeploymentType;
use crate::server::license::service::{LicenseService, self_hosted_plan};
use crate::server::shared::events::types::EmailAndToken;
use crate::server::shared::types::api::ApiError;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::{
    auth::{
        access_service::AccessService,
        r#impl::{
            api::{LoginRequest, RegisterRequest},
            base::{LoginRegisterParams, PendingSetup, ProvisionUserParams},
        },
        middleware::auth::AuthenticatedEntity,
    },
    organizations::{
        r#impl::base::{Organization, OrganizationBase},
        service::OrganizationService,
    },
    shared::{
        events::{
            bus::EventBus,
            traits::{AuthScope, Event},
            types::{AuthMethod, AuthOperation, UpdateReason},
        },
        services::traits::CrudService,
        storage::{filter::StorableFilter, traits::Storable},
    },
    site_assignments::r#impl::base::Principal,
    terms_acceptances::r#impl::base::{TermsAcceptanceMethod, TermsAcceptanceRequest},
    users::{
        r#impl::{
            base::{User, UserBase},
            permissions::UserOrgPermissions,
        },
        service::UserService,
    },
};
use anyhow::{Result, anyhow};
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::http::StatusCode;
use base64ct::{Base64UrlUnpadded, Encoding};
use chrono::Duration;
use email_address::EmailAddress;
use rand::RngCore;
use std::{collections::HashMap, hash::Hash, net::IpAddr, sync::Arc, time::Instant};
use tokio::sync::RwLock;
use uuid::Uuid;
use validator::Validate;

pub struct AuthService {
    pub user_service: Arc<UserService>,
    access_service: Arc<AccessService>,
    organization_service: Arc<OrganizationService>,
    has_email_service: bool,
    login_attempts: Arc<RwLock<HashMap<EmailAddress, (u32, Instant)>>>,
    /// Rate limiting for verification email resend (not token storage - tokens stored in DB)
    verification_resend_cooldown: Arc<RwLock<HashMap<EmailAddress, Instant>>>,
    /// When each user was last sent a password reset email.
    password_reset_cooldown: Arc<RwLock<HashMap<Uuid, Instant>>>,
    event_bus: Arc<EventBus>,
    /// Resolves the plan assigned to a new org on a self-hosted deployment,
    /// read at org creation so an online key's swapped entitlement applies
    /// without a restart. `None` when no license key applies. On cloud the
    /// plan is unused (new orgs get `plan = None` until Stripe checkout). Its
    /// `included_orgs` also drives the self-hosted org-creation cap.
    license_service: Option<Arc<LicenseService>>,
}

/// An email was sent too recently to send another.
struct CoolingDown {
    /// Until the next one may go out.
    seconds: u64,
}

impl AuthService {
    const MAX_LOGIN_ATTEMPTS: u32 = 5;
    const LOCKOUT_DURATION_SECS: u64 = 15 * 60; // 15 minutes
    const VERIFICATION_TOKEN_EXPIRY_HOURS: i64 = 24;
    const PASSWORD_RESET_TOKEN_EXPIRY_HOURS: i64 = 1;
    const RESEND_COOLDOWN_SECS: u64 = 60;

    /// Generate a 256-bit CSPRNG token encoded as base64url (no padding).
    fn generate_secure_token() -> String {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        Base64UrlUnpadded::encode_string(&bytes)
    }

    pub fn new(
        user_service: Arc<UserService>,
        access_service: Arc<AccessService>,
        organization_service: Arc<OrganizationService>,
        has_email_service: bool,
        event_bus: Arc<EventBus>,
        license_service: Option<Arc<LicenseService>>,
    ) -> Self {
        Self {
            user_service,
            access_service,
            organization_service,
            has_email_service,
            login_attempts: Arc::new(RwLock::new(HashMap::new())),
            verification_resend_cooldown: Arc::new(RwLock::new(HashMap::new())),
            password_reset_cooldown: Arc::new(RwLock::new(HashMap::new())),
            event_bus,
            license_service,
        }
    }

    // /// Send OIDC linked notification email (non-blocking)
    // pub async fn send_oidc_linked_notification(&self, email: EmailAddress, provider_name: &str) {
    //     if let Some(email_service) = &self.email_service
    //         && let Err(e) = email_service
    //             .send_oidc_linked_email(email, provider_name)
    //             .await
    //     {
    //         tracing::warn!(error = %e, "Failed to send OIDC linked notification email");
    //     }
    // }

    // /// Send OIDC unlinked notification email (non-blocking)
    // pub async fn send_oidc_unlinked_notification(&self, email: EmailAddress, provider_name: &str) {
    //     if let Some(email_service) = &self.email_service
    //         && let Err(e) = email_service
    //             .send_oidc_unlinked_email(email, provider_name)
    //             .await
    //     {
    //         tracing::warn!(error = %e, "Failed to send OIDC unlinked notification email");
    //     }
    // }

    /// Whether a new account starts verified. True when:
    /// - no email service is configured, so no verification link could be delivered;
    /// - the identity provider asserted `email_verified: true` for this address; or
    /// - the user registered with the address their invite was emailed to.
    ///
    /// A link-only invite, or a different address, proves nothing about the address.
    pub fn verified_at_sign_up(
        &self,
        email: &EmailAddress,
        idp_verified: bool,
        invited_as: Option<&EmailAddress>,
    ) -> bool {
        !self.has_email_service
            || idp_verified
            || invited_as
                .is_some_and(|sent_to| sent_to.as_str().eq_ignore_ascii_case(email.as_str()))
    }

    /// Register a new user with password
    pub async fn register(
        &self,
        request: RegisterRequest,
        params: LoginRegisterParams,
        deployment_type: DeploymentType,
    ) -> Result<User> {
        let LoginRegisterParams {
            provision_org,
            permissions,
            ip,
            user_agent,
            site_assignments,
            invited_as,
        } = params;

        request
            .validate()
            .map_err(|e| anyhow!("Validation failed: {}", e))?;

        // Check if email already taken
        let all_users = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_email(&request.email))
            .await?;

        if !all_users.is_empty() {
            return Err(anyhow!("Email address already taken"));
        }

        // When the address isn't proven, leave `email_verified = false` and emit a
        // verification email.
        let auto_verify = self.verified_at_sign_up(&request.email, false, invited_as.as_ref());

        // Provision user with password
        let mut user = self
            .provision_user(ProvisionUserParams {
                email: request.email,
                password_hash: Some(hash_password(&request.password)?),
                oidc_subject: None,
                oidc_provider: None,
                email_verified: auto_verify,
                provision_org,
                permissions,
                site_assignments,
                terms_accepted: request.terms_accepted,
                deployment_type,
                ip_address: ip,
                user_agent: user_agent.clone(),
            })
            .await?;

        // Generate the verification token (and persist it on the user record)
        // before emitting the event so the email subscriber receives the token
        // in the payload. If token generation fails, log and continue — the
        // user can request a new verification email via the resend endpoint.
        let email_and_token = if auto_verify {
            None
        } else {
            match self.set_user_email_verification_params(&mut user).await {
                Ok(params) => Some(params),
                Err(e) => {
                    tracing::warn!(error = %e, "Failed to set email verification params");
                    None
                }
            }
        };

        let authentication: AuthenticatedEntity = user.clone().into();
        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::Register {
                    method: AuthMethod::Password,
                    email_and_token,
                },
                authentication,
            ))
            .await;

        Ok(user)
    }

    /// Core user provisioning logic - handles both password and OIDC registration
    /// If pending_setup is provided, uses setup.org_name and publishes `OrgCreated`, which gives
    /// the org its setup data
    /// On a self-hosted server the new org gets the license plan
    pub async fn provision_user(&self, params: ProvisionUserParams) -> Result<User> {
        let ProvisionUserParams {
            email,
            password_hash,
            oidc_subject,
            oidc_provider,
            provision_org,
            email_verified,
            permissions,
            site_assignments,
            terms_accepted,
            deployment_type,
            ip_address,
            user_agent,
        } = params;

        // Acceptance is collected, and recorded, only on Cloud: a self-hosted server ignores the
        // checkbox even when a client sends it.
        let terms_method =
            (terms_accepted && deployment_type.requires_terms_acceptance()).then(|| {
                TermsAcceptanceMethod::sign_up(oidc_provider.clone(), provision_org.is_existing())
            });

        // Plan at org creation time — surfaced on the OrgCreated auth
        // event for downstream PostHog identify.
        let mut new_org_plan: Option<BillingPlan> = None;

        let (organization_id, permissions) = match provision_org.clone() {
            ProvisionOrg::Existing(org_id) => {
                (org_id, permissions.unwrap_or(UserOrgPermissions::Viewer))
            }
            ProvisionOrg::New(PendingSetup {
                use_case,
                org_name,
                ref site,
                answers,
                // Sent with `OrgCreated` below, not stored on the org.
                first_touch: _,
            }) => {
                // Self-hosted org count is capped by the license's plan (the
                // last one granted, while locked) through its
                // `included_orgs` (Community/Standard/Plus = 1,
                // Commercial/Enterprise = unlimited). `None` = unlimited = no
                // cap. Cloud stays multi-tenant regardless.
                // Gates creation only — instances already above the cap keep
                // their orgs. Invited users take the `Existing` arm and are
                // unaffected.
                let license_plan = self_hosted_plan(self.license_service.as_deref()).await;
                if deployment_type.caps_orgs_by_license()
                    && let Some(max_orgs) = license_plan.config().included_orgs
                {
                    let org_count = self
                        .organization_service
                        .get_all(StorableFilter::<Organization>::new())
                        .await?
                        .len();
                    if org_count >= max_orgs as usize {
                        return Err(ApiError::coded(
                            StatusCode::FORBIDDEN,
                            ErrorCode::AuthOrgLimitReached,
                        )
                        .into());
                    }
                }

                // Self-hosted: the license-resolved plan. Cloud: Free for a signup that names a
                // site, and Self-Hosted Standard for a license buyer (no site), whose trial starts
                // when server setup first issues them a license key. `plan_status` stays empty
                // until a subscription exists.
                let plan = if deployment_type.is_self_hosted() {
                    license_plan
                } else if site.is_some() {
                    crate::server::billing::plans::get_free_plan()
                } else {
                    crate::server::billing::plans::get_self_hosted_standard_plan()
                };
                new_org_plan = Some(plan);

                // Create new organization for this user
                let organization = self
                    .organization_service
                    .create(
                        Organization::new(OrganizationBase {
                            stripe_customer_id: None,
                            name: org_name,
                            plan,
                            plan_status: None,
                            setup: Default::default(),
                            has_payment_method: false,
                            bills_by_invoice: false,
                            trial_end_date: None,
                            last_paused_at: None,
                            trial_extended_used: false,
                            last_downgrade_at: None,
                            last_downgrade_from_plan: None,
                            last_discount_at: None,
                            discount_save_offer_percent_off: None,
                            discount_save_offer_active_until: None,
                            next_renewal_at: None,
                            license_entitlement: None,
                            license_entitlement_at: None,
                            notifications: Default::default(),
                            use_case,
                            use_case_other: None,
                            intents: answers.intents,
                            intent_other: answers.intent_other,
                            license_paid_through: None,
                            license_checkin_at: None,
                            license_key_version: 0,
                            license_key_issued_at: None,
                            license_key_type: None,
                            license_server_version: None,
                            license_unpaid_from: None,
                            air_gapped_key_current_until: None,
                        }),
                        AuthenticatedEntity::System,
                    )
                    .await?;

                (organization.id, UserOrgPermissions::Owner)
            }
        };

        // The record keeps the organization's name, read the same way for a new org and an invite.
        let terms_acceptance = match terms_method {
            Some(method) => {
                let organization = self
                    .organization_service
                    .get_by_id(&organization_id)
                    .await?
                    .ok_or_else(|| anyhow!("Organization {organization_id} not found"))?;
                Some(TermsAcceptanceRequest {
                    method,
                    ip_address,
                    organization_name: organization.base.name,
                })
            }
            None => None,
        };

        // Create user based on auth method
        let user = if let Some(hash) = password_hash {
            Ok(self
                .user_service
                .create_accepting_terms(
                    User::new(UserBase::new_password(
                        email,
                        email_verified,
                        hash,
                        organization_id,
                        permissions,
                        Vec::new(),
                    )),
                    terms_acceptance,
                    AuthenticatedEntity::System,
                )
                .await?)
        } else if let Some(oidc_subject) = oidc_subject {
            Ok(self
                .user_service
                .create_accepting_terms(
                    User::new(UserBase::new_oidc(
                        email,
                        email_verified,
                        oidc_subject,
                        oidc_provider,
                        organization_id,
                        permissions,
                        Vec::new(),
                    )),
                    terms_acceptance,
                    AuthenticatedEntity::System,
                )
                .await?)
        } else {
            Err(anyhow!("Must provide either password or OIDC credentials"))
        }?;

        self.access_service
            .set_access(
                Principal::User(user.id),
                permissions,
                &site_assignments,
                AuthenticatedEntity::System,
            )
            .await?;

        if let ProvisionOrg::New(PendingSetup {
            org_name,
            use_case,
            site,
            answers,
            first_touch,
        }) = provision_org
        {
            let authentication: AuthenticatedEntity = user.clone().into();

            // `OrgSetupService` gives the org its setup data in reaction to this event.
            self.event_bus
                .publish(Event::new(
                    AuthScope {
                        user_id: Some(user.id),
                        organization_id: Some(organization_id),
                        ip_address,
                        user_agent,
                    },
                    AuthOperation::OrgCreated {
                        org_name: org_name.into(),
                        plan: new_org_plan,
                        use_case,
                        intents: answers.intents,
                        intent_other: answers.intent_other.into(),
                        site,
                        first_touch,
                    },
                    authentication,
                ))
                .await;
        }

        Ok(user)
    }

    /// Login with username and password. A failure publishes `LoginFailed`; the
    /// handler publishes the success, with [`Self::publish_login_success`], once
    /// the session is saved.
    pub async fn login(
        &self,
        request: LoginRequest,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<User> {
        request
            .validate()
            .map_err(|e| anyhow!("Validation failed: {}", e))?;

        let publish_failure = |reason: String, locked_out: bool| {
            self.event_bus.publish(Event::new(
                AuthScope {
                    user_id: None,
                    organization_id: None,
                    ip_address: ip,
                    user_agent: user_agent.clone(),
                },
                AuthOperation::LoginFailed {
                    method: AuthMethod::Password,
                    attempted_email: Some(request.email.clone()),
                    reason,
                    locked_out,
                },
                AuthenticatedEntity::Anonymous,
            ))
        };

        // Check if account is locked due to too many failed attempts
        if let Err(e) = self.check_login_lockout(&request.email).await {
            publish_failure(e.to_string(), true).await;
            return Err(e);
        }

        // Attempt login
        let result = self.try_login(&request).await;

        // Update login attempts based on result
        match result {
            Ok(user) => {
                // Success - clear attempts
                self.login_attempts.write().await.remove(&request.email);
                Ok(user)
            }
            Err(e) => {
                // Failure - increment attempts
                publish_failure(e.to_string(), false).await;

                let mut attempts = self.login_attempts.write().await;
                let entry = attempts
                    .entry(request.email.clone())
                    .or_insert((0, Instant::now()));
                entry.0 += 1;
                entry.1 = Instant::now();
                Err(e)
            }
        }
    }

    /// Publish `LoginSuccess` for a password login whose session is saved: a sign-in, or a
    /// sign-up (`via_register_flow`), which leaves the new user signed in.
    pub async fn publish_login_success(
        &self,
        user: &User,
        via_register_flow: bool,
        ip: IpAddr,
        user_agent: Option<String>,
    ) {
        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::LoginSuccess {
                    method: AuthMethod::Password,
                    via_register_flow,
                },
                user.clone().into(),
            ))
            .await
    }

    /// Check if user is locked out due to too many login attempts
    async fn check_login_lockout(&self, email: &EmailAddress) -> Result<()> {
        let attempts = self.login_attempts.read().await;
        if let Some((count, last_attempt)) = attempts.get(email)
            && *count >= Self::MAX_LOGIN_ATTEMPTS
        {
            let elapsed = last_attempt.elapsed().as_secs();
            if elapsed < Self::LOCKOUT_DURATION_SECS {
                let remaining = (Self::LOCKOUT_DURATION_SECS - elapsed) / 60;
                return Err(anyhow!(
                    "Too many failed login attempts. Try again in {} minutes.",
                    remaining + 1
                ));
            }
        }
        Ok(())
    }

    /// Attempt login without rate limiting
    async fn try_login(&self, request: &LoginRequest) -> Result<User> {
        // Fixed dummy hash used to equalize work on the "no such user" / "user
        // without a password" paths. Verifying against this takes the same
        // Argon2 time as a real account, so response latency doesn't reveal
        // which emails are registered (timing-based user enumeration).
        static DUMMY_PASSWORD_HASH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            hash_password("timing-equalizer-not-a-real-password").unwrap_or_default()
        });

        let user = self
            .user_service
            .get_unique(StorableFilter::<User>::new_from_email(&request.email))
            .await?
            .at_most_one()?;

        // Always run a password verification, against the real hash when
        // present and the dummy hash otherwise, before deciding success.
        let hash_to_check = user
            .as_ref()
            .and_then(|u| u.base.password_hash.clone())
            .unwrap_or_else(|| DUMMY_PASSWORD_HASH.clone());

        let verified = verify_password(&request.password, &hash_to_check).is_ok();

        match user {
            Some(user) if verified => Ok(user),
            _ => Err(anyhow!("Invalid email or password")),
        }
    }

    pub async fn update_password(
        &self,
        user_id: Uuid,
        current_password: Option<String>,
        new_password: String,
        ip: IpAddr,
        user_agent: Option<String>,
        authentication: AuthenticatedEntity,
    ) -> Result<User> {
        let mut user = self
            .user_service
            .get_by_id(&user_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("User not found".to_string()))?;

        let had_password = user.base.password_hash.is_some();

        // If user already has a password, verify the current one
        if had_password {
            let current = current_password
                .ok_or_else(|| anyhow!("Current password is required to change your password"))?;
            verify_password(&current, user.base.password_hash.as_ref().unwrap())?;
        }

        user.set_password(hash_password(&new_password)?);

        // Invalidate all other sessions by bumping the session epoch. The
        // acting session is re-stamped with the new epoch by the handler.
        user.base.session_epoch += 1;

        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::PasswordChanged {
                    email: user.base.email.clone(),
                    had_password,
                    timestamp: crate::server::shared::clock::now(),
                },
                authentication.clone(),
            ))
            .await;

        self.user_service
            .update(&mut user, authentication, UpdateReason::UserPasswordChanged)
            .await
    }

    /// Initiate password reset process - generates a token stored in database.
    ///
    /// Anyone can ask for any address, so an account gets one email per
    /// [`Self::RESEND_COOLDOWN_SECS`]. A request inside it answers the same and keeps the link
    /// already sent.
    pub async fn initiate_password_reset(
        &self,
        email: &EmailAddress,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<()> {
        let mut user = match self
            .user_service
            .get_unique(StorableFilter::<User>::new_from_email(email))
            .await?
            .at_most_one()?
        {
            Some(user) => user,
            None => {
                // User doesn't exist - but we still return Ok to prevent enumeration
                tracing::info!("Password reset requested for non-existent email");
                return Ok(());
            }
        };

        if Self::claim_cooldown(&self.password_reset_cooldown, user.id)
            .await
            .is_err()
        {
            tracing::info!(user_id = %user.id, "Password reset requested again within the cooldown");
            return Ok(());
        }

        // Generate token and store in database
        let token = Self::generate_secure_token();
        let expires = crate::server::shared::clock::now()
            + Duration::hours(Self::PASSWORD_RESET_TOKEN_EXPIRY_HOURS);
        user.base.password_reset_token = Some(token.clone());
        user.base.password_reset_expires = Some(expires);
        if let Err(error) = self
            .user_service
            .update(
                &mut user,
                AuthenticatedEntity::System,
                UpdateReason::UserPasswordResetRequested,
            )
            .await
        {
            // No link went out, so the next request has to send one.
            self.password_reset_cooldown.write().await.remove(&user.id);
            return Err(error);
        }

        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::PasswordResetRequested {
                    email_and_token: EmailAndToken {
                        email: user.base.email,
                        token: token.into(),
                    },
                },
                AuthenticatedEntity::Anonymous,
            ))
            .await;

        Ok(())
    }

    /// Reset password using token from database
    pub async fn complete_password_reset(
        &self,
        token: &str,
        new_password: &str,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<User> {
        // Find user by password reset token
        let mut user = self
            .user_service
            .get_unique(StorableFilter::<User>::new_from_password_reset_token(token))
            .await?
            .at_most_one()?
            .ok_or_else(|| anyhow!("Invalid or expired password reset token"))?;

        // Check if token is expired
        if let Some(expires) = user.base.password_reset_expires {
            if crate::server::shared::clock::now() > expires {
                // Clear expired token
                user.base.password_reset_token = None;
                user.base.password_reset_expires = None;
                self.user_service
                    .update(
                        &mut user,
                        AuthenticatedEntity::System,
                        UpdateReason::UserPasswordResetExpired,
                    )
                    .await?;
                return Err(anyhow!("Password reset token has expired"));
            }
        } else {
            return Err(anyhow!("Invalid password reset token"));
        }

        let authentication: AuthenticatedEntity = user.clone().into();
        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::PasswordResetCompleted,
                authentication,
            ))
            .await;

        // Update password and clear token
        let hashed_password = hash_password(new_password)?;
        user.set_password(hashed_password);
        user.base.password_reset_token = None;
        user.base.password_reset_expires = None;
        // The reset link was mailed to this address, so using it proves the address. A
        // pending email change is untouched: it is proven by its own link.
        if !user.base.email_verified {
            user.base.email_verified = true;
            if user.base.pending_email.is_none() {
                user.base.email_verification_token = None;
                user.base.email_verification_expires = None;
            }
        }
        // Invalidate all existing sessions (a reset implies the account may be
        // compromised). The reset handler re-stamps the requesting browser's
        // session with the new epoch.
        user.base.session_epoch += 1;
        self.user_service
            .update(
                &mut user,
                AuthenticatedEntity::System,
                UpdateReason::UserPasswordReset,
            )
            .await?;

        Ok(user.clone())
    }

    pub async fn logout(
        &self,
        user_id: Uuid,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<()> {
        if let Ok(Some(user)) = self.user_service.get_by_id(&user_id).await {
            let authentication: AuthenticatedEntity = user.into();
            self.event_bus
                .publish(Event::new(
                    AuthScope {
                        user_id: authentication.user_id(),
                        organization_id: authentication.organization_id(),
                        ip_address: ip,
                        user_agent,
                    },
                    AuthOperation::LoggedOut,
                    authentication,
                ))
                .await;
        }

        Ok(())
    }

    /// Helper to generate verification token and set on user prior to emitting event that will send a verification email.
    ///
    /// The returned address is the one `verify_email` applies when the token comes back: the
    /// pending address during an email change, the current one otherwise. Mailing the token
    /// anywhere else would let the current inbox confirm an address nobody has proved.
    pub(crate) async fn set_user_email_verification_params(
        &self,
        user: &mut User,
    ) -> Result<EmailAndToken> {
        // Generate token and expiry
        let token = Self::generate_secure_token();
        let expiry = crate::server::shared::clock::now()
            + Duration::hours(Self::VERIFICATION_TOKEN_EXPIRY_HOURS);

        // Store token in user record
        user.base.email_verification_token = Some(token.clone());
        user.base.email_verification_expires = Some(expiry);
        self.user_service
            .update(
                user,
                AuthenticatedEntity::System,
                UpdateReason::UserVerificationRequested,
            )
            .await?;

        Ok(EmailAndToken {
            token: token.into(),
            email: user
                .base
                .pending_email
                .clone()
                .unwrap_or_else(|| user.base.email.clone()),
        })
    }

    /// Request an email change — sends verification email to the new address
    pub async fn request_email_change(
        &self,
        user_id: Uuid,
        current_password: Option<String>,
        new_email: EmailAddress,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<()> {
        let mut user = self
            .user_service
            .get_by_id(&user_id)
            .await?
            .ok_or_else(|| anyhow!("User not found"))?;

        if user.base.oidc_provider.is_some() {
            return Err(anyhow!(
                "Cannot change email for accounts linked to an identity provider"
            ));
        }

        // Verify current password
        let current = current_password
            .ok_or_else(|| anyhow!("Current password is required to change your email"))?;
        verify_password(&current, user.base.password_hash.as_ref().unwrap())?;

        // Verify new email differs from current
        if new_email
            .as_ref()
            .eq_ignore_ascii_case(user.base.email.as_ref())
        {
            return Err(anyhow!(
                "New email must be different from your current email"
            ));
        }

        // Check new email isn't already taken
        let existing = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_email(&new_email))
            .await?;
        if !existing.is_empty() {
            return Err(anyhow!("This email address is already in use"));
        }

        let scope = AuthScope {
            user_id: Some(user.id),
            organization_id: Some(user.base.organization_id),
            ip_address: ip,
            user_agent,
        };

        // Without an email transport no link can reach the new address, so the change applies
        // at once, as sign-up verifies new accounts at once on such a server.
        if !self.has_email_service {
            let old_email = std::mem::replace(&mut user.base.email, new_email.clone());
            user.base.email_verified = true;
            user.base.pending_email = None;
            user.base.email_verification_token = None;
            user.base.email_verification_expires = None;
            self.user_service
                .update(
                    &mut user,
                    AuthenticatedEntity::System,
                    UpdateReason::UserEmailChanged,
                )
                .await?;
            self.event_bus
                .publish(Event::new(
                    scope,
                    AuthOperation::EmailChanged {
                        old_email,
                        new_email,
                    },
                    user.clone().into(),
                ))
                .await;
            return Ok(());
        }

        // Each request mails the new address, so it shares the resend cooldown.
        self.claim_resend_cooldown(&new_email).await?;

        user.base.pending_email = Some(new_email);

        let email_and_token = self.set_user_email_verification_params(&mut user).await?;

        let authentication: AuthenticatedEntity = user.clone().into();
        self.event_bus
            .publish(Event::new(
                scope,
                AuthOperation::EmailChangeRequested { email_and_token },
                authentication,
            ))
            .await;

        Ok(())
    }

    fn verification_token_invalid() -> anyhow::Error {
        ApiError::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::AuthVerificationTokenInvalid,
        )
        .into()
    }

    /// Claim the resend cooldown for `email`. Fails while a send to that address is under
    /// [`Self::RESEND_COOLDOWN_SECS`] old. Claimed before any account lookup, so the
    /// response doesn't depend on whether the address has an account.
    ///
    /// A 400 rather than a 429: the UI treats any 429 as a global rate limit and pauses every
    /// request, where this only concerns one address.
    async fn claim_resend_cooldown(&self, email: &EmailAddress) -> Result<()> {
        Self::claim_cooldown(&self.verification_resend_cooldown, email.clone())
            .await
            .map_err(|CoolingDown { seconds }| {
                ApiError::coded(
                    StatusCode::BAD_REQUEST,
                    ErrorCode::AuthVerificationEmailCooldown { seconds },
                )
                .into()
            })
    }

    /// Start `key`'s cooldown in `cooldowns`, unless one started under
    /// [`Self::RESEND_COOLDOWN_SECS`] ago.
    async fn claim_cooldown<K: Eq + Hash>(
        cooldowns: &RwLock<HashMap<K, Instant>>,
        key: K,
    ) -> Result<(), CoolingDown> {
        let mut cooldowns = cooldowns.write().await;
        if let Some(last_sent) = cooldowns.get(&key)
            && last_sent.elapsed().as_secs() < Self::RESEND_COOLDOWN_SECS
        {
            return Err(CoolingDown {
                seconds: Self::RESEND_COOLDOWN_SECS - last_sent.elapsed().as_secs(),
            });
        }
        cooldowns.insert(key, Instant::now());
        Ok(())
    }

    /// Verify email using token — handles both initial verification and email change flows
    pub async fn verify_email(
        &self,
        token: &str,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<User> {
        // Find user by verification token
        let mut user = self
            .user_service
            .get_unique(StorableFilter::<User>::new_from_email_verification_token(
                token,
            ))
            .await?
            .at_most_one()?
            .ok_or_else(Self::verification_token_invalid)?;

        // A used link keeps its token, so opening it again (a reload, a second tab, the
        // email in another browser) says the address is verified rather than that the link
        // is bad. It signs nobody in: only the first use does.
        if user.base.email_verified && user.base.pending_email.is_none() {
            return Err(ApiError::coded(
                StatusCode::BAD_REQUEST,
                ErrorCode::AuthEmailAlreadyVerified,
            )
            .into());
        }

        // Unknown and expired tokens get the same coded error: the page offers a new link
        // either way.
        match user.base.email_verification_expires {
            Some(expires) if crate::server::shared::clock::now() <= expires => {}
            _ => return Err(Self::verification_token_invalid()),
        }

        // Check if this is an email change flow (pending_email is set)
        if let Some(pending_email) = user.base.pending_email.take() {
            let old_email = user.base.email.clone();
            user.base.email = pending_email;
            user.base.email_verified = true;
            user.base.email_verification_expires = None;

            self.user_service
                .update(
                    &mut user,
                    AuthenticatedEntity::System,
                    UpdateReason::UserEmailChanged,
                )
                .await?;

            let new_email = user.base.email.clone();

            self.event_bus
                .publish(Event::new(
                    AuthScope {
                        user_id: Some(user.id),
                        organization_id: Some(user.base.organization_id),
                        ip_address: ip,
                        user_agent,
                    },
                    AuthOperation::EmailChanged {
                        old_email,
                        new_email,
                    },
                    user.clone().into(),
                ))
                .await;
        } else {
            // Standard initial verification flow
            user.base.email_verified = true;
            user.base.email_verification_expires = None;

            self.user_service
                .update(
                    &mut user,
                    AuthenticatedEntity::System,
                    UpdateReason::UserEmailVerified,
                )
                .await?;

            self.event_bus
                .publish(Event::new(
                    AuthScope {
                        user_id: Some(user.id),
                        organization_id: Some(user.base.organization_id),
                        ip_address: ip,
                        user_agent,
                    },
                    AuthOperation::EmailVerified,
                    user.clone().into(),
                ))
                .await;
        }

        Ok(user)
    }

    /// Resend verification email with rate limiting. Returns `Ok` without sending when the
    /// address has no account or is already verified, so the response doesn't reveal which
    /// addresses have accounts.
    pub async fn resend_verification_email(
        &self,
        email: &EmailAddress,
        ip: IpAddr,
        user_agent: Option<String>,
    ) -> Result<()> {
        self.claim_resend_cooldown(email).await?;

        let Some(mut user) = self
            .user_service
            .get_unique(StorableFilter::<User>::new_from_email(email))
            .await?
            .at_most_one()?
            .filter(|user| !user.base.email_verified)
        else {
            return Ok(());
        };

        let email_and_token = self.set_user_email_verification_params(&mut user).await?;
        let authentication: AuthenticatedEntity = user.clone().into();

        self.event_bus
            .publish(Event::new(
                AuthScope {
                    user_id: Some(user.id),
                    organization_id: Some(user.base.organization_id),
                    ip_address: ip,
                    user_agent,
                },
                AuthOperation::EmailVerificationRequested { email_and_token },
                authentication,
            ))
            .await;

        Ok(())
    }

    /// Cleanup old login attempts (called periodically from background task)
    pub async fn cleanup_old_login_attempts(&self) {
        let mut attempts = self.login_attempts.write().await;

        attempts.retain(|_, (_, last_attempt)| {
            last_attempt.elapsed().as_secs() < Self::LOCKOUT_DURATION_SECS
        });

        tracing::debug!("Cleaned up old login attempts");
    }

    /// Cleanup old verification and password reset cooldowns
    pub async fn cleanup_old_email_cooldowns(&self) {
        let is_recent = |sent: &Instant| sent.elapsed().as_secs() < Self::RESEND_COOLDOWN_SECS * 2;
        let mut verifications = self.verification_resend_cooldown.write().await;
        verifications.retain(|_, last_sent| is_recent(last_sent));
        let mut resets = self.password_reset_cooldown.write().await;
        resets.retain(|_, last_sent| is_recent(last_sent));

        tracing::debug!("Cleaned up old email cooldowns");
    }
}

/// Hash a password using Argon2id
pub fn hash_password(password: &str) -> Result<String> {
    // `hash_password` draws a fresh random salt from the system RNG.
    let hash: PasswordHash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| anyhow!("Password hashing failed: {}", e))?;

    Ok(hash.to_string())
}

/// Verify a password against a hash
pub fn verify_password(password: &str, hash: &str) -> Result<()> {
    let parsed_hash =
        PasswordHash::new(hash).map_err(|e| anyhow!("Invalid password hash: {}", e))?;

    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .map_err(|_| anyhow!("Invalid username or password"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Produced by `hash_password` on argon2 0.5.3 / password-hash 0.5.0, the versions that wrote
    /// every hash stored before the 0.6 upgrade.
    const HASH_FROM_PASSWORD_HASH_0_5: &str = "$argon2id$v=19$m=19456,t=2,p=1$eoSyx2BJoFLPSMz8gGkxwQ$5yGrW5pib17d+D/Rrn9OggnTPpKtTmajQo1AQauRoEU";
    const PASSWORD: &str = "correct horse battery staple";

    #[tokio::test]
    async fn a_cooldown_ends_after_its_seconds() {
        let length = std::time::Duration::from_secs(AuthService::RESEND_COOLDOWN_SECS);
        for (ago, is_over) in [(length / 2, false), (length, true)] {
            let started = Instant::now().checked_sub(ago).unwrap();
            let cooldowns = RwLock::new(HashMap::from([((), started)]));
            let claimed = AuthService::claim_cooldown(&cooldowns, ()).await;
            assert_eq!(claimed.is_ok(), is_over, "{ago:?}");
        }
    }

    #[test]
    fn verifies_a_hash_stored_by_password_hash_0_5() {
        verify_password(PASSWORD, HASH_FROM_PASSWORD_HASH_0_5).unwrap();
        assert!(verify_password("wrong password", HASH_FROM_PASSWORD_HASH_0_5).is_err());
    }

    #[test]
    fn a_new_hash_verifies_only_its_own_password() {
        let hash = hash_password(PASSWORD).unwrap();

        verify_password(PASSWORD, &hash).unwrap();
        assert!(verify_password("wrong password", &hash).is_err());
        // A fresh salt per call: the same password never hashes to the same string twice.
        assert_ne!(hash, hash_password(PASSWORD).unwrap());
    }

    #[test]
    fn a_malformed_stored_hash_is_refused() {
        assert!(verify_password(PASSWORD, "not a phc string").is_err());
    }
}

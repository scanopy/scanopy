//! License key endpoints. Org owners copy and rotate the keys for their
//! self-hosted servers; those servers exchange an online key for an
//! entitlement (the contract in [`super::online`]).

use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::server::shared::types::api::ApiJson;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum_client_ip::ClientIp;
use governor::{Quota, RateLimiter, clock::DefaultClock, state::keyed::DashMapStateStore};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::install_artifacts::{
    InstallMethod, LICENSE_KEY_PLACEHOLDER, ServerInstallArtifacts, ServerInstallSettings,
    build_server_install_artifacts_with_license_server,
};
use super::instances::LicenseInstance;
use super::instances::service::CheckIn;
use super::mint::{LicenseIssuer, MintError};
use super::online::{
    EntitlementRequest, EntitlementResponse, InstanceUsage, SERVER_VERSION_HEADER,
    reported_server_version,
};
use super::operation::LicenseOperation;
use super::types::LicenseKeyType;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::permissions::{
    And, Authorized, Can, IsUser, License, Read, RequireVerified, Write,
};
use crate::server::config::AppState;
use crate::server::daemons::r#impl::install_artifacts::DownloadSource;
use crate::server::email::messages::install_command::InstallTarget;
use crate::server::openapi::tags as api_tags;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::organizations::service::SwitchKeyTypeError;
use crate::server::shared::events::install_command::{InstallCommandStep, ServerInstallChoices};
use crate::server::shared::events::traits::{Event, OrgScope};
use crate::server::shared::events::types::AnalyticsOperation;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::{
    ApiError, ApiErrorResponse, ApiResponse, ApiResult, EmptyApiResponse,
};
use crate::server::shared::types::error_codes::ErrorCode;

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_entitlement))
        .routes(routes!(get_current_license_key))
        .routes(routes!(build_server_install_command))
        .routes(routes!(email_server_install_command))
        .routes(routes!(server_install_command_copied))
        .routes(routes!(server_setup_verified))
        .routes(routes!(create_license_key))
        .routes(routes!(rotate_license_key))
        .routes(routes!(list_license_instances))
        .routes(routes!(delete_license_instance))
}

/// The license key to mint.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateLicenseKeyRequest {
    pub key_type: LicenseKeyType,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LicenseKeyResponse {
    /// Signed key to set as `SCANOPY_LICENSE_KEY` on a self-hosted server.
    pub key: String,
    /// Which key this is. An organization has one issued at a time.
    pub key_type: LicenseKeyType,
}

type OrgRateLimiter = RateLimiter<Uuid, DashMapStateStore<Uuid>, DefaultClock>;

/// Per-org cap on entitlement requests. Keyed only after the key's signature
/// checks out, so unsigned junk never reaches a real org's quota (the global
/// per-IP limiter covers that). One request per 10 seconds sustained, bursts
/// of 10: room for several servers sharing one org's key.
fn entitlement_limiter() -> &'static OrgRateLimiter {
    static LIMITER: OnceLock<OrgRateLimiter> = OnceLock::new();
    LIMITER.get_or_init(|| {
        RateLimiter::dashmap(
            Quota::with_period(Duration::from_secs(10))
                .unwrap()
                .allow_burst(NonZeroU32::new(10).unwrap()),
        )
    })
}

fn license_issuer(state: &AppState) -> Result<&LicenseIssuer, ApiError> {
    state
        .license_issuer
        .as_deref()
        .ok_or_else(|| ApiError::internal_error("License signing is not configured on this server"))
}

/// Load the caller's organization for a key-management request, refusing a
/// demo organization. `demo_mode_middleware` lets owners and every GET
/// through, and all three key endpoints are owner-only, so the refusal has to
/// live here. A demo org is never on a self-hosted plan, so no paying path is
/// affected.
async fn load_organization(
    state: &AppState,
    organization_id: Uuid,
) -> Result<Organization, ApiError> {
    let organization = state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(|| ApiError::entity_not_found::<Organization>(organization_id))?;
    if organization.base.plan.is_demo() {
        return Err(ApiError::demo_mode_blocked());
    }
    Ok(organization)
}

/// Load the caller's organization for a request that reads, issues or retires
/// a license key, refusing one whose plan carries no license. Only the
/// self-hosted license plans have a key, so the refusal comes before any key
/// state is written.
async fn load_licensed_organization(
    state: &AppState,
    organization_id: Uuid,
) -> Result<Organization, ApiError> {
    let organization = load_organization(state, organization_id).await?;
    if organization.base.plan.license_plan().is_none() {
        return Err(ApiError::license_plan_has_no_key());
    }
    Ok(organization)
}

/// Load the caller's organization for a request that hands out a license key, starting a
/// license buyer's trial first. The key's first check-in needs the paid-through date the trial
/// sets, so no route issues a key that would be refused. A trial that can't start refuses the key
/// with a retryable error. Without a billing service (a server with no Stripe) no trial can start
/// and the org is returned as it is. The flag says whether this call started the trial.
async fn load_keyed_organization(
    state: &AppState,
    authentication: &AuthenticatedEntity,
    organization_id: Uuid,
) -> Result<(Organization, bool), ApiError> {
    let organization = load_licensed_organization(state, organization_id).await?;
    let Some(billing) = state.services.billing_service.as_ref() else {
        return Ok((organization, false));
    };
    if organization.base.plan_status.is_some() {
        return Ok((organization, false));
    }
    billing
        .ensure_license_trial(&organization, authentication.clone())
        .await?;
    let organization = load_licensed_organization(state, organization_id).await?;
    let started_trial = organization.base.plan_status.is_some();
    Ok((organization, started_trial))
}

fn switch_error(error: SwitchKeyTypeError) -> ApiError {
    match error {
        // The request is well formed and the caller is entitled to make it;
        // the organization is simply in a state that forbids the transition.
        SwitchKeyTypeError::AirGappedStillCurrent { .. } => {
            ApiError::air_gapped_key_still_current()
        }
        // The organization cannot hold the requested key type, so the switch
        // was abandoned. Same 403 the mint itself would have produced.
        SwitchKeyTypeError::Mint(e) => mint_error(e),
        SwitchKeyTypeError::Lock(e) => ApiError::internal_error(&e.to_string()),
        SwitchKeyTypeError::Service(e) => ApiError::internal_error(&e.to_string()),
    }
}

fn mint_error(error: MintError) -> ApiError {
    match error {
        MintError::NotLicensed => ApiError::license_plan_has_no_key(),
        MintError::OfflineNotIncluded
        | MintError::OfflineRequiresPayment
        | MintError::OfflineAwaitingPayment
        | MintError::NoPaidThrough => ApiError::forbidden(&error.to_string()),
        MintError::KeyVersionOutOfRange | MintError::Signing(_) => {
            ApiError::internal_error(&error.to_string())
        }
    }
}

/// Exchange online license key for entitlement
///
/// Called by self-hosted Scanopy servers. The key is the credential, so the
/// endpoint takes no session or API key. Every success records the check-in
/// and returns an entitlement minted from the organization's current plan and
/// paid-through date.
#[utoipa::path(
    post,
    path = "/entitlement",
    tags = [api_tags::INTERNAL],
    request_body = EntitlementRequest,
    responses(
        (status = 200, description = "Entitlement for the key's organization", body = ApiResponse<EntitlementResponse>),
        (status = 400, description = "Malformed key, bad signature, or not an online key", body = ApiErrorResponse),
        (status = 403, description = "Key was regenerated, the organization is not on a self-hosted plan, or the key already runs on as many servers as the plan covers", body = ApiErrorResponse),
        (status = 429, description = "Too many requests for this organization", body = ApiErrorResponse),
    )
)]
pub async fn get_entitlement(
    State(state): State<Arc<AppState>>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<EntitlementRequest>,
) -> ApiResult<Json<ApiResponse<EntitlementResponse>>> {
    let issuer = license_issuer(&state)?;
    let claims = issuer
        .decode_online_key(&request.key)
        .map_err(|e| ApiError::bad_request(&e.to_string()))?;
    let organization_id = Uuid::parse_str(&claims.org_id)
        .map_err(|_| ApiError::bad_request("License key names an invalid organization"))?;

    if entitlement_limiter().check_key(&organization_id).is_err() {
        return Err(ApiError::too_many_requests(
            "Too many entitlement requests for this organization. Try again shortly.".to_string(),
        ));
    }

    let service = &state.services.organization_service;
    let organization = service
        .get_by_id(&organization_id)
        .await?
        .ok_or_else(ApiError::license_organization_missing)?;

    if i64::from(claims.key_version) != organization.base.license_key_version {
        return Err(ApiError::license_key_regenerated());
    }
    // Refused before the check-in is recorded. A 403 is final on the
    // self-hosted side, so a server still running the key of an org that moved
    // to a cloud plan locks at this check-in.
    if organization.base.plan.license_plan().is_none() {
        return Err(ApiError::license_plan_has_no_key());
    }

    let now = crate::server::shared::clock::now();
    // The key has passed every check, so the caller is the key's holder.
    let server_version = reported_server_version(
        headers
            .get(SERVER_VERSION_HEADER)
            .and_then(|v| v.to_str().ok()),
    );
    service
        .record_license_check_in(organization_id, now, server_version.clone())
        .await?;
    let check_in = CheckIn {
        organization_id,
        instance_id: request.instance_id,
        server_version,
        ip: Some(ip),
        non_production: request.non_production,
        at: now,
        // The `exp` the entitlement minted below carries.
        entitlement_expires_at: organization.license_lockout_at(),
    };
    let recorded = state
        .services
        .license_instance_service
        .record_check_in(check_in.clone(), organization.license_instance_limits())
        .await?;
    service
        .record_license_instance_check_in(&check_in, recorded)
        .await?;

    // A server past its class's limit gets no entitlement and goes read-only.
    // The servers holding a slot keep theirs, and servers too old to say
    // which class they are are counted but never refused.
    if recorded.refused {
        let (active, limit) = recorded
            .usage
            .for_class(request.non_production.unwrap_or(false));
        return Err(ApiError::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::LicenseInstanceLimitReached {
                active,
                limit: limit.unwrap_or_default(),
            },
        ));
    }

    let entitlement = issuer
        .mint_entitlement(&organization, now)
        .map_err(mint_error)?;
    Ok(Json(ApiResponse::success(EntitlementResponse {
        entitlement,
        instances: Some(recorded.usage),
    })))
}

/// Create license key
///
/// Mints a license key for this organization's self-hosted servers.
/// Online keys work on any plan with a self-hosted license. Offline keys need
/// a plan with air-gapped deployment.
#[utoipa::path(
    post,
    path = "/keys",
    tags = [api_tags::INTERNAL],
    request_body = CreateLicenseKeyRequest,
    responses(
        (status = 200, description = "Signed license key", body = ApiResponse<LicenseKeyResponse>),
        (status = 403, description = "Not an owner, the plan has no license key, or the plan does not include this key type", body = ApiErrorResponse),
        (status = 402, description = "The organization has used its trial and has no subscription", body = ApiErrorResponse),
        (status = 500, description = "The license trial could not start; retry", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn create_license_key(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<License, Write>>>,
    ApiJson(request): ApiJson<CreateLicenseKeyRequest>,
) -> ApiResult<Json<ApiResponse<LicenseKeyResponse>>> {
    let organization_id = auth.require_organization_id()?;
    let (organization, started_trial) =
        load_keyed_organization(&state, &auth.entity, organization_id).await?;
    let issuer = license_issuer(&state)?;
    // Read from Stripe once, for both the check under the lock and the key
    // minted after it. A second read cost a full Stripe round trip.
    let unpaid_from = match request.key_type {
        LicenseKeyType::Offline => offline_unpaid_from(&state, organization.id).await?,
        LicenseKeyType::Online => None,
    };
    // Asking for the type already issued is a re-read and changes nothing, so
    // copying the key twice returns the same string. A real switch retires the
    // previous key.
    let (organization, issue) = state
        .services
        .organization_service
        .switch_license_key_type(
            organization_id,
            request.key_type,
            auth.entity.clone(),
            |candidate| match request.key_type {
                // The switch bumps the version an online key embeds, so the
                // only way one can be refused is that bump leaving `u32`.
                LicenseKeyType::Online => u32::try_from(candidate.base.license_key_version)
                    .map(|_| ())
                    .map_err(|_| MintError::KeyVersionOutOfRange),
                // An air-gapped key validates offline for good once handed
                // over, so its full eligibility (plan, feature, card, paid
                // subscription) is settled before the type is persisted. A refusal
                // (unpaid invoice, no payment) leaves the current key in service.
                LicenseKeyType::Offline => issuer
                    .mint_offline_key(candidate, crate::server::shared::clock::now(), unpaid_from)
                    .map(|_| ()),
            },
        )
        .await
        .map_err(switch_error)?;

    let key = match request.key_type {
        LicenseKeyType::Offline => issuer
            .mint_offline_key(
                &organization,
                crate::server::shared::clock::now(),
                unpaid_from,
            )
            .map_err(mint_error)?,
        LicenseKeyType::Online => {
            mint_key(&state, issuer, &organization, LicenseKeyType::Online).await?
        }
    };

    state
        .services
        .organization_service
        .publish_license_event(
            organization_id,
            LicenseOperation::LicenseKeyIssued {
                plan: Some(organization.base.plan),
                key_type: request.key_type,
                issue,
                started_trial,
                key_version: organization.base.license_key_version,
            },
            auth.entity.clone(),
        )
        .await;

    Ok(Json(ApiResponse::success(LicenseKeyResponse {
        key,
        key_type: request.key_type,
    })))
}

/// Read this organization's current license key
///
/// Returns whichever key type the organization has issued, minted from its
/// current state, or `null` when it has none yet. Online keys are
/// deterministic, so this returns the same string every time until the key is
/// regenerated or the type is switched. Reading never issues a key: an org
/// with no key gets one from `POST /keys`, of the type it asks for.
#[utoipa::path(
    get,
    path = "/keys/current",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "The organization's current license key, or null when it has none yet", body = ApiResponse<Option<LicenseKeyResponse>>),
        (status = 402, description = "The organization has used its trial and has no subscription", body = ApiErrorResponse),
        (status = 500, description = "The license trial could not start; retry", body = ApiErrorResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn get_current_license_key(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<License, Read>>>,
) -> ApiResult<Json<ApiResponse<Option<LicenseKeyResponse>>>> {
    let organization_id = auth.require_organization_id()?;
    let current = current_license_key(&state, &auth.entity, organization_id).await?;
    Ok(Json(ApiResponse::success(current)))
}

/// The organization's current license key, minted from its current state, or `None` when it has
/// never been issued one. Defaulting the type here would issue a key the org never chose, so a
/// read leaves that to `POST /keys`.
async fn current_license_key(
    state: &AppState,
    authentication: &AuthenticatedEntity,
    organization_id: Uuid,
) -> Result<Option<LicenseKeyResponse>, ApiError> {
    if !load_licensed_organization(state, organization_id)
        .await?
        .has_issued_license_key()
    {
        return Ok(None);
    }
    let (organization, _) = load_keyed_organization(state, authentication, organization_id).await?;
    let issuer = license_issuer(state)?;

    let key_type = organization.base.license_key_type.unwrap_or_default();

    // An org stored as air-gapped that can no longer be issued an air-gapped
    // key is trapped: this endpoint mints the stored type and 403s every time,
    // and the switch back is refused while its paid-through is still ahead.
    // Only a refused mint can have produced that row, so repair it to the type
    // it would have kept and answer with that key.
    //
    // Writing on a GET is deliberate. Returning an online key while the row
    // still said Offline would show Online in the tab against a row that
    // still blocks the switch back, hiding the trap instead of clearing it.
    // Gated on these two refusals only, so a genuine error still surfaces.
    let stranded = key_type == LicenseKeyType::Offline
        && matches!(
            issuer.mint_offline_key(&organization, crate::server::shared::clock::now(), None),
            Err(MintError::OfflineRequiresPayment | MintError::OfflineNotIncluded)
        );
    if stranded {
        let repaired = state
            .services
            .organization_service
            .revert_license_key_type_to_online(organization_id)
            .await?;
        let key = mint_key(state, issuer, &repaired, LicenseKeyType::Online).await?;
        return Ok(Some(LicenseKeyResponse {
            key,
            key_type: LicenseKeyType::Online,
        }));
    }

    let key = mint_key(state, issuer, &organization, key_type).await?;

    Ok(Some(LicenseKeyResponse { key, key_type }))
}

/// Build self-hosted server install commands
///
/// One bash command per install method (two for an air-gapped server: a download step and an
/// install step), with `SCANOPY_LICENSE_KEY` set to the
/// `<LICENSE_KEY>` placeholder for the client to fill from `GET /keys/current`. The database
/// password is generated on the host when the command runs. Nothing in the request is stored, and
/// the settings travel in the body so no URL carries them.
#[utoipa::path(
    post,
    path = "/install-command",
    tags = [api_tags::INTERNAL],
    request_body = ServerInstallSettings,
    responses(
        (status = 200, description = "Install commands", body = ApiResponse<ServerInstallArtifacts>),
        (status = 400, description = "A setting the command can't carry", body = ApiErrorResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn build_server_install_command(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<License, Read>>>,
    ApiJson(settings): ApiJson<ServerInstallSettings>,
) -> ApiResult<Json<ApiResponse<ServerInstallArtifacts>>> {
    let organization_id = auth.require_organization_id()?;
    load_licensed_organization(&state, organization_id).await?;
    settings.validate()?;
    let artifacts = build_server_install_artifacts_with_license_server(
        &settings,
        DownloadSource::for_server(&state).await,
        state.config.license_server_url.as_deref(),
    );
    Ok(Json(ApiResponse::success(artifacts)))
}

/// Request for [`email_server_install_command`].
#[derive(Debug, Deserialize, ToSchema)]
pub struct EmailServerInstallCommandRequest {
    pub settings: ServerInstallSettings,
    pub method: InstallMethod,
}

/// Email server install command to the current user
///
/// The emailed command carries the organization's current license key in place of the
/// placeholder. Requires a verified email, since the endpoint mails on demand. Session-only: a
/// user API key has no address to send to.
#[utoipa::path(
    post,
    path = "/email-install-command",
    tags = [api_tags::INTERNAL],
    request_body = EmailServerInstallCommandRequest,
    responses(
        (status = 200, description = "Email sent", body = EmptyApiResponse),
        (status = 400, description = "Email service not configured, or a setting the command can't carry", body = ApiErrorResponse),
        (status = 409, description = "The organization has no license key yet", body = ApiErrorResponse),
        (status = 403, description = "User session, verified email or license plan required", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn email_server_install_command(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<And<IsUser, Can<License, Read>>>>,
    ApiJson(request): ApiJson<EmailServerInstallCommandRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let email = auth
        .entity
        .email()
        .cloned()
        .ok_or_else(ApiError::user_required)?;
    let email_service = state
        .services
        .email_service
        .as_ref()
        .ok_or_else(|| ApiError::bad_request("Email service is not configured"))?;
    let organization_id = auth.require_organization_id()?;
    request.settings.validate()?;

    let current = current_license_key(&state, &auth.entity, organization_id)
        .await?
        .ok_or_else(ApiError::license_key_not_issued)?;
    let artifacts = build_server_install_artifacts_with_license_server(
        &request.settings,
        DownloadSource::for_server(&state).await,
        state.config.license_server_url.as_deref(),
    );
    let command = artifacts.command(request.method).ok_or_else(|| {
        ApiError::bad_request(
            "Docker Compose isn't offered for a Windows server. Use the binary install.",
        )
    })?;
    let install = command
        .install
        .replace(LICENSE_KEY_PLACEHOLDER, &current.key);

    email_service
        .send_install_command_email(
            email,
            &install,
            InstallTarget::Server {
                method: request.method,
                os: request.settings.os,
                prepare: command.prepare.as_deref(),
            },
        )
        .await?;

    let organization = load_licensed_organization(&state, organization_id).await?;
    publish_onboarding_event(
        &state,
        &auth.entity,
        organization_id,
        AnalyticsOperation::InstallCommandEmailed {
            plan: organization.base.plan,
            target: ServerInstallChoices::from_settings(&request.settings, request.method)
                .target(current.key_type),
        },
    )
    .await;

    Ok(Json(ApiResponse::success(())))
}

/// Publish an onboarding step as the user who took it.
async fn publish_onboarding_event(
    state: &AppState,
    authentication: &AuthenticatedEntity,
    organization_id: Uuid,
    operation: AnalyticsOperation,
) {
    state
        .services
        .event_bus
        .publish(Event::new(
            OrgScope { organization_id },
            operation,
            authentication.clone(),
        ))
        .await;
}

/// The organization's key type, for an event about a command that carries its key. A command
/// carries a key only once one is issued.
async fn issued_key_type(
    state: &AppState,
    organization_id: Uuid,
) -> Result<(Organization, LicenseKeyType), ApiError> {
    let organization = load_licensed_organization(state, organization_id).await?;
    if !organization.has_issued_license_key() {
        return Err(ApiError::license_key_not_issued());
    }
    let key_type = organization.base.license_key_type.unwrap_or_default();
    Ok((organization, key_type))
}

/// Request for [`server_install_command_copied`].
#[derive(Debug, Deserialize, ToSchema)]
pub struct ServerInstallCommandCopiedRequest {
    pub step: InstallCommandStep,
    #[serde(flatten)]
    pub choices: ServerInstallChoices,
}

/// Record a copied server install command
///
/// Telemetry: the user copied one of the server setup's commands. Publishes
/// `install_command_copied` with the org's plan and key type.
#[utoipa::path(
    post,
    path = "/install-command-copied",
    tags = [api_tags::INTERNAL],
    request_body = ServerInstallCommandCopiedRequest,
    responses(
        (status = 200, description = "Recorded", body = EmptyApiResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
        (status = 409, description = "The organization has no license key yet", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn server_install_command_copied(
    State(state): State<Arc<AppState>>,
    auth: Authorized<And<IsUser, Can<License, Read>>>,
    ApiJson(request): ApiJson<ServerInstallCommandCopiedRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let organization_id = auth.require_organization_id()?;
    let (organization, key_type) = issued_key_type(&state, organization_id).await?;
    publish_onboarding_event(
        &state,
        &auth.entity,
        organization_id,
        AnalyticsOperation::InstallCommandCopied {
            plan: organization.base.plan,
            step: request.step,
            target: request.choices.target(key_type),
        },
    )
    .await;
    Ok(Json(ApiResponse::success(())))
}

/// Request for [`server_setup_verified`].
#[derive(Debug, Deserialize, ToSchema)]
pub struct ServerSetupVerifiedRequest {
    /// The user's answer: the server is running, or they need troubleshooting.
    pub running: bool,
    #[serde(flatten)]
    pub choices: ServerInstallChoices,
}

/// Record whether an air-gapped server is running
///
/// Telemetry: after running an air-gapped server's install command, the user
/// said whether it runs. An air-gapped server never contacts Scanopy, so this
/// is the only sign it started. Publishes `server_setup_verified`.
#[utoipa::path(
    post,
    path = "/server-verified",
    tags = [api_tags::INTERNAL],
    request_body = ServerSetupVerifiedRequest,
    responses(
        (status = 200, description = "Recorded", body = EmptyApiResponse),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
        (status = 409, description = "The organization has no license key yet", body = ApiErrorResponse),
    ),
    security(("session" = []))
)]
pub async fn server_setup_verified(
    State(state): State<Arc<AppState>>,
    auth: Authorized<And<IsUser, Can<License, Read>>>,
    ApiJson(request): ApiJson<ServerSetupVerifiedRequest>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let organization_id = auth.require_organization_id()?;
    let (organization, key_type) = issued_key_type(&state, organization_id).await?;
    publish_onboarding_event(
        &state,
        &auth.entity,
        organization_id,
        AnalyticsOperation::ServerSetupVerified {
            plan: organization.base.plan,
            running: request.running,
            target: request.choices.target(key_type),
        },
    )
    .await;
    Ok(Json(ApiResponse::success(())))
}

/// When the org's unpaid license period starts, read from Stripe rather than
/// the org row: while an invoice is unpaid the row's paid-through date is
/// provisional. A Stripe failure refuses the key rather than minting past what
/// was paid.
async fn offline_unpaid_from(
    state: &AppState,
    organization_id: Uuid,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, ApiError> {
    Ok(match state.services.billing_service.as_ref() {
        Some(billing) => billing.license_unpaid_from(organization_id).await?,
        None => None,
    })
}

async fn mint_key(
    state: &AppState,
    issuer: &LicenseIssuer,
    organization: &Organization,
    key_type: LicenseKeyType,
) -> Result<String, ApiError> {
    match key_type {
        LicenseKeyType::Online => {
            // Deterministic: the stamp is assigned once per key version, so
            // minting again returns the same string.
            let issued_at = state
                .services
                .organization_service
                .license_key_issued_at(organization.id)
                .await?;
            issuer.mint_online_key(organization, issued_at)
        }
        LicenseKeyType::Offline => {
            let unpaid_from = offline_unpaid_from(state, organization.id).await?;
            issuer.mint_offline_key(
                organization,
                crate::server::shared::clock::now(),
                unpaid_from,
            )
        }
    }
    .map_err(mint_error)
}

/// Rotate this organization's license key
///
/// Retires every key issued so far: a server still using an online key gets
/// 403 from the entitlement endpoint and needs the new key, which this returns.
#[utoipa::path(
    post,
    path = "/keys/rotate",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "Key rotated, returns the new key", body = ApiResponse<LicenseKeyResponse>),
        (status = 403, description = "Not an owner, or the plan has no license key", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn rotate_license_key(
    State(state): State<Arc<AppState>>,
    auth: Authorized<RequireVerified<Can<License, Write>>>,
) -> ApiResult<Json<ApiResponse<LicenseKeyResponse>>> {
    let organization_id = auth.require_organization_id()?;
    // Checked before rotating, so a server that can't mint refuses without retiring the key.
    let issuer = license_issuer(&state)?;
    load_licensed_organization(&state, organization_id).await?;
    state
        .services
        .organization_service
        .rotate_license_key(organization_id, auth.entity.clone())
        .await?;

    // Minted from the rotated org directly. `current_license_key` would start a trial for an org
    // with no plan status, which rotating a key never should.
    let organization = load_licensed_organization(&state, organization_id).await?;
    let key_type = organization.base.license_key_type.unwrap_or_default();
    let key = mint_key(&state, issuer, &organization, key_type).await?;
    state
        .services
        .organization_service
        .publish_license_event(
            organization_id,
            LicenseOperation::LicenseKeyRotated {
                plan: Some(organization.base.plan),
                key_type,
                key_version: organization.base.license_key_version,
            },
            auth.entity.clone(),
        )
        .await;
    Ok(Json(ApiResponse::success(LicenseKeyResponse {
        key,
        key_type,
    })))
}

/// The server instances an organization's online key is running on.
#[derive(Debug, Serialize, ToSchema)]
pub struct LicenseInstancesResponse {
    /// Every instance that has checked in, most recent first, including ones
    /// silent long enough to no longer count.
    pub instances: Vec<LicenseInstanceSummary>,
    /// Instances counting against the limit now, and the limit.
    pub usage: InstanceUsage,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LicenseInstanceSummary {
    pub instance: LicenseInstance,
    /// Whether the instance counts against the limit: it checked in within
    /// the last week.
    pub active: bool,
    /// Whether the instance is past its class's limit and refused its
    /// entitlement, so it is read-only.
    pub refused: bool,
}

/// List license instances
///
/// The server instances running this organization's license key.
/// An instance counts against the limit while it has checked in within the
/// last week.
#[utoipa::path(
    get,
    path = "/instances",
    tags = [api_tags::INTERNAL],
    responses(
        (status = 200, description = "The organization's server instances", body = ApiResponse<LicenseInstancesResponse>),
        (status = 403, description = "Not an owner", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn list_license_instances(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<License, Read>>,
) -> ApiResult<Json<ApiResponse<LicenseInstancesResponse>>> {
    let organization_id = auth.require_organization_id()?;
    let organization = load_organization(&state, organization_id).await?;
    let instances = state
        .services
        .license_instance_service
        .list(organization_id)
        .await?;
    let now = crate::server::shared::clock::now();
    let limits = organization.license_instance_limits();
    let usage = super::instances::usage(&instances, limits, now);
    let summaries = instances
        .iter()
        .map(|instance| LicenseInstanceSummary {
            active: instance.is_active_at(now),
            refused: super::instances::is_refused(&instances, instance, limits, now),
            instance: instance.clone(),
        })
        .collect();

    Ok(Json(ApiResponse::success(LicenseInstancesResponse {
        instances: summaries,
        usage,
    })))
}

/// Delete license instance
///
/// Removes a server instance from this organization's license key.
/// Frees its slot. A server that is still running is listed again at its next
/// check-in; rotating the key is what stops one.
#[utoipa::path(
    delete,
    path = "/instances/{id}",
    tags = [api_tags::INTERNAL],
    params(("id" = Uuid, Path, description = "License instance ID")),
    responses(
        (status = 200, description = "Instance deleted", body = EmptyApiResponse),
        (status = 403, description = "Not an owner", body = ApiErrorResponse),
        (status = 404, description = "No such instance in this organization", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
pub async fn delete_license_instance(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<License, Write>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<EmptyApiResponse>> {
    let organization_id = auth.require_organization_id()?;
    load_organization(&state, organization_id).await?;
    let deleted = state
        .services
        .license_instance_service
        .delete(organization_id, id)
        .await?;
    if !deleted {
        return Err(ApiError::not_found(format!(
            "License instance {id} not found"
        )));
    }

    Ok(Json(ApiResponse::success(())))
}

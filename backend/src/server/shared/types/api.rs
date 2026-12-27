use axum::{
    Json,
    extract::{FromRequest, OriginalUri, Request, rejection::JsonRejection},
    http::StatusCode,
    response::Response,
};
use semver::Version;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};
use std::{error::Error, fmt};
use utoipa::ToSchema;
use uuid::Uuid;

pub type ApiResult<T> = Result<T, ApiError>;

const API_VERSION: u32 = 1;
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A validation error that should be returned as HTTP 400 Bad Request.
/// Use this for user-facing errors like invalid input, constraint violations, etc.
#[derive(Debug, Clone)]
pub struct ValidationError(pub String);

impl ValidationError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ValidationError {}

impl From<ValidationError> for ApiError {
    fn from(err: ValidationError) -> Self {
        tracing::warn!("Validation error: {}", err.0);
        ApiError::bad_request(&err.0)
    }
}

/// Helper macro to return a validation error from a function returning anyhow::Result
#[macro_export]
macro_rules! bail_validation {
    ($($arg:tt)*) => {
        return Err($crate::server::shared::types::api::ValidationError::new(format!($($arg)*)).into())
    };
}

/// Size of one group in a grouped list, across every page.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GroupCount {
    /// The group's value, rendered as text. `null` for rows whose group key is
    /// NULL (the "ungrouped" bucket).
    pub value: Option<String>,
    /// How many rows fall in this group in total, not just on this page.
    pub count: u64,
}

impl From<(Option<String>, u64)> for GroupCount {
    fn from((value, count): (Option<String>, u64)) -> Self {
        Self { value, count }
    }
}

/// The distinct values of one field, with how many rows hold each. `F` is the entity's order
/// field.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FieldValues<F> {
    /// The field these values belong to, as the request named it.
    pub field: F,
    /// Each distinct value of the field and how many rows hold it.
    pub values: Vec<GroupCount>,
}

/// Pagination metadata returned with paginated responses.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaginationMeta {
    /// Total number of items matching the filter (ignoring pagination)
    pub total_count: u64,
    /// Maximum items per page (as requested)
    pub limit: u32,
    /// Number of items skipped
    pub offset: u32,
    /// Whether there are more items after this page
    pub has_more: bool,
    /// Size of every group, in the same order the rows are grouped, when the
    /// request specified a `group_by`. Lets a paginated client show a group's
    /// true size instead of the slice of it that happens to be on this page.
    /// Absent when the list isn't grouped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_counts: Option<Vec<GroupCount>>,
}

impl PaginationMeta {
    /// Create pagination metadata from query results.
    pub fn new(total_count: u64, limit: u32, offset: u32) -> Self {
        let has_more = (offset as u64 + limit as u64) < total_count;
        Self {
            total_count,
            limit,
            offset,
            has_more,
            group_counts: None,
        }
    }
}

fn server_version_example() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// API metadata included in all responses
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(example = json!({
    "api_version": API_VERSION,
    "server_version": SERVER_VERSION
}))]
pub struct ApiMeta {
    /// API version (integer, increments on breaking changes)
    pub api_version: u32,
    /// Server version (semver)
    #[schema(value_type = String, example = server_version_example)]
    pub server_version: Version,
}

impl Default for ApiMeta {
    fn default() -> Self {
        Self {
            api_version: API_VERSION,
            server_version: Version::parse(env!("CARGO_PKG_VERSION")).unwrap(),
        }
    }
}

/// API metadata for paginated list responses (pagination is always present)
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(example = json!({
    "api_version": API_VERSION,
    "server_version": SERVER_VERSION,
    "pagination": {
        "total_count": 142,
        "limit": 50,
        "offset": 0,
        "has_more": true
    }
}))]
pub struct PaginatedApiMeta {
    /// API version (integer, increments on breaking changes)
    pub api_version: u32,
    /// Server version (semver)
    #[schema(value_type = String, example = server_version_example)]
    pub server_version: Version,
    /// Pagination info
    pub pagination: PaginationMeta,
}

impl PaginatedApiMeta {
    pub fn new(total_count: u64, limit: u32, offset: u32) -> Self {
        Self {
            api_version: API_VERSION,
            server_version: Version::parse(env!("CARGO_PKG_VERSION")).unwrap(),
            pagination: PaginationMeta::new(total_count, limit, offset),
        }
    }
}

// Doc comments on this type become public OpenAPI descriptions (utoipa reads
// `///`), so they describe the wire contract. Implementation notes stay in
// plain comments like this one.
//
// Fields are private so the only way to build one is `ApiResponse::success`.
// A handler that fails returns an `ApiError`, which sends a real error status
// with an `ApiErrorResponse` body. That keeps "200 with `success: false`" out of
// the API by construction: a client can trust the status code, and the
// frontend's error middleware sees every failure.
//
// `success: false` and `error` do still appear in a value of this type on the
// receiving side, when the daemon or the server's daemon client parses an error
// body into this envelope. `is_success()` and `error()` exist for that.
/// Envelope for a successful response. Failures are sent with a non-2xx status
/// and an `ApiErrorResponse` body instead.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiResponse<T> {
    /// Always `true` on a successful response.
    success: bool,
    /// The result payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
    /// Not sent on a successful response. Failure messages arrive in an
    /// `ApiErrorResponse`.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// API and server version metadata.
    meta: ApiMeta,
}

pub type EmptyApiResponse = ApiResponse<()>;

/// Error response type for API errors (no data field)
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ApiErrorResponse {
    /// Always `false` on this response shape.
    pub success: bool,
    /// Human-readable failure message.
    pub error: Option<String>,
    /// Machine-readable error code for i18n translation
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Parameters for interpolating into the translated error message
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Map<String, serde_json::Value>>,
    /// API metadata (version info)
    pub meta: ApiMeta,
}

impl ApiErrorResponse {
    /// Check if this response matches the error code from an ApiError
    pub fn matches_error(&self, expected: &ApiError) -> bool {
        match (&self.code, &expected.error_code) {
            (Some(response_code), Some(expected_code)) => response_code == expected_code.code(),
            _ => false,
        }
    }
}

impl fmt::Display for ApiErrorResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.error.as_deref().unwrap_or("Unknown error"))
    }
}

impl std::error::Error for ApiErrorResponse {}

impl<T> ApiResponse<T> {
    pub fn success(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            meta: ApiMeta::default(),
        }
    }

    /// Whether the envelope carries a result. Only a client that parsed an error
    /// body into this type will see `false`.
    pub fn is_success(&self) -> bool {
        self.success
    }

    pub fn data(&self) -> Option<&T> {
        self.data.as_ref()
    }

    /// For handlers that wrap a generic one and fill in fields it does not know
    /// about, such as a site's credential ids from their junction table.
    pub fn data_mut(&mut self) -> Option<&mut T> {
        self.data.as_mut()
    }

    pub fn into_data(self) -> Option<T> {
        self.data
    }

    /// The failure message, when an error body was parsed into this envelope.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Response type for paginated list endpoints (pagination is always present in meta)
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PaginatedApiResponse<T> {
    /// `true` when the request succeeded. `false` responses carry `error` instead of `data`.
    pub success: bool,
    /// The page of results. Empty when nothing matched the query.
    pub data: Vec<T>,
    /// API and server version metadata, plus pagination counters.
    pub meta: PaginatedApiMeta,
    /// Human-readable failure message. Omitted on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl<T> PaginatedApiResponse<T> {
    pub fn success(data: Vec<T>, total_count: u64, limit: u32, offset: u32) -> Self {
        Self {
            success: true,
            data,
            error: None,
            meta: PaginatedApiMeta::new(total_count, limit, offset),
        }
    }

    /// Attach per-group totals for a grouped list. Kept as a builder so the
    /// endpoints that don't group aren't forced to thread a `None` through.
    pub fn with_group_counts(mut self, group_counts: Vec<GroupCount>) -> Self {
        self.meta.pagination.group_counts = Some(group_counts);
        self
    }

    /// Attach per-group totals when the list is grouped.
    pub fn with_optional_group_counts(mut self, group_counts: Option<Vec<GroupCount>>) -> Self {
        self.meta.pagination.group_counts = group_counts;
        self
    }
}

use crate::server::shared::storage::traits::Entity;

use super::error_codes::ErrorCode;

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    /// Optional error code for i18n translation on the frontend
    pub error_code: Option<ErrorCode>,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    pub fn new(status: StatusCode, message: String) -> Self {
        Self {
            status,
            message,
            error_code: None,
        }
    }

    /// Create an error with a translatable error code.
    /// The message is auto-generated from the error code for non-i18n clients.
    pub fn coded(status: StatusCode, code: ErrorCode) -> Self {
        Self {
            status,
            message: code.interpolated_message(),
            error_code: Some(code),
        }
    }

    /// Validation error (400) with a translatable error code
    pub fn validation(code: ErrorCode) -> Self {
        Self::coded(StatusCode::BAD_REQUEST, code)
    }

    /// Not found error (404) for an entity
    pub fn entity_not_found<T: Entity>(id: impl ToString) -> Self {
        Self::coded(
            StatusCode::NOT_FOUND,
            ErrorCode::EntityNotFound {
                entity: T::entity_name_singular().to_string(),
                id: id.to_string(),
            },
        )
    }

    /// Entity already exists (400)
    pub fn entity_exists<T: Entity>(name: impl ToString) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::EntityAlreadyExists {
                entity: T::entity_name_singular().to_string(),
                name: name.to_string(),
            },
        )
    }

    pub fn conflict(message: &str) -> Self {
        Self::new(StatusCode::CONFLICT, message.to_string())
    }

    pub fn forbidden(message: &str) -> Self {
        Self::new(StatusCode::FORBIDDEN, message.to_string())
    }

    /// Forbidden error (403) with organization required code
    pub fn organization_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthOrganizationRequired)
    }

    /// Forbidden error (403) with permission denied code
    pub fn permission_denied() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthPermissionDenied)
    }

    pub fn internal_error(message: &str) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message.to_string())
    }

    pub fn bad_request(message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message.to_string())
    }

    pub fn not_found(message: String) -> Self {
        Self::new(StatusCode::NOT_FOUND, message.to_string())
    }

    pub fn unauthorized(message: String) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message.to_string())
    }

    /// Unauthorized error (401) with invalid credentials code
    pub fn invalid_credentials() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::AuthInvalidCredentials)
    }

    /// Unauthorized error (401) with session expired code
    pub fn session_expired() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::AuthSessionExpired)
    }

    pub fn bad_gateway(message: String) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, message.to_string())
    }

    pub fn too_many_requests(message: String) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, message.to_string())
    }

    pub fn payment_required(message: &str) -> Self {
        Self::new(StatusCode::PAYMENT_REQUIRED, message.to_string())
    }

    /// Payment required (402) with billing code
    pub fn billing_required() -> Self {
        Self::coded(
            StatusCode::PAYMENT_REQUIRED,
            ErrorCode::BillingPaymentRequired,
        )
    }

    /// Bad request (400) - billing setup is incomplete
    pub fn billing_setup_incomplete() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::BillingSetupIncomplete)
    }

    // === Auth errors ===

    /// Forbidden (403) - user context required
    pub fn user_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthUserContextRequired)
    }

    /// Forbidden (403) - API key required
    pub fn api_key_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthApiKeyRequired)
    }

    /// Forbidden (403) - daemon context required
    pub fn daemon_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthDaemonRequired)
    }

    /// Forbidden (403) - password required
    pub fn password_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthPasswordRequired)
    }

    /// Bad request (400) - password invalid
    pub fn password_invalid() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::AuthPasswordInvalid)
    }

    /// Unauthorized (401) - not authenticated
    pub fn not_authenticated() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::AuthNotAuthenticated)
    }

    /// Unauthorized (401) - not authenticated
    pub fn daemon_key_not_yet_active() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::AuthDaemonKeyNotCreated)
    }

    /// Forbidden (403) - a modern daemon tried to self-register but isn't provisioned.
    /// Terminal (the server answered definitively); the daemon must not retry as unreachable.
    pub fn daemon_not_provisioned() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthDaemonNotProvisioned)
    }

    /// Forbidden (403) - action blocked in demo mode
    pub fn demo_mode_blocked() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::AuthDemoMode)
    }

    /// Forbidden (403) - action blocked because license is locked
    pub fn license_locked() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::LicenseLocked)
    }

    /// Forbidden (403) - org is on a self-hosted plan, so the cloud app's main
    /// routes are closed to it
    pub fn self_hosted_plan_locked() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::BillingSelfHostedPlanLocked,
        )
    }

    /// Forbidden (403) - the user has to verify their email first
    pub fn email_verification_required() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::AuthEmailVerificationRequired,
        )
    }

    /// Forbidden (403) - the user has to accept the current terms before the
    /// API serves their session
    pub fn terms_acceptance_required() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::AuthTermsAcceptanceRequired,
        )
    }

    /// Payment required (402) - the org's subscription ended and it has not
    /// chosen a paid plan since, so mutating requests are refused while
    /// reads keep working.
    pub fn billing_plan_lapsed() -> Self {
        Self::coded(StatusCode::PAYMENT_REQUIRED, ErrorCode::BillingPlanLapsed)
    }

    /// Forbidden (403) - a cloud org has not chosen a plan yet, so only the
    /// Settings routes are open to it
    pub fn billing_plan_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::BillingPlanRequired)
    }

    /// Forbidden (403) - only the self-hosted license plans carry a license key.
    /// The self-hosted server treats a 403 check-in as final and locks.
    pub fn license_plan_has_no_key() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::LicensePlanHasNoKey)
    }

    /// Conflict (409) - the organization has not been issued a license key yet, so there is no
    /// key to send. Server setup issues the first one.
    pub fn license_key_not_issued() -> Self {
        Self::coded(StatusCode::CONFLICT, ErrorCode::LicenseKeyNotIssued)
    }

    /// The presented online key was rotated or changed type.
    pub fn license_key_regenerated() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::LicenseKeyRegenerated)
    }

    /// The organization the presented online key names no longer exists.
    pub fn license_organization_missing() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::LicenseOrganizationMissing)
    }

    /// Internal Server Error (500) - the license trial could not start, so no
    /// key was issued. The trial start is idempotent, so the caller retries.
    /// Not 503: the UI reads a 502-504 as the server being unreachable.
    pub fn trial_start_failed() -> Self {
        Self::coded(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::BillingTrialStartFailed,
        )
    }

    /// Bad Request (400) - the plan has no sites, so the role must reach every site.
    pub fn role_needs_all_sites() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::BillingRoleNeedsAllSites)
    }

    /// Payment Required (402) - the org has used its trial and has no
    /// subscription, so it chooses a plan before it gets a key.
    pub fn subscription_required() -> Self {
        Self::coded(
            StatusCode::PAYMENT_REQUIRED,
            ErrorCode::BillingSubscriptionRequired,
        )
    }

    /// Conflict (409) - cannot leave an air-gapped key while it is still valid.
    /// The request is well formed and the caller is entitled to make it; the
    /// organization is in a state that forbids the transition.
    pub fn air_gapped_key_still_current() -> Self {
        Self::coded(
            StatusCode::CONFLICT,
            ErrorCode::BillingAirGappedKeyStillCurrent,
        )
    }

    /// Conflict (409) - cannot change plan while an air-gapped key is current.
    /// The key carries the plan it was issued for and validates offline, so
    /// the organization is committed until the period it paid for ends.
    pub fn air_gapped_plan_change_blocked(date: String) -> Self {
        Self::coded(
            StatusCode::CONFLICT,
            ErrorCode::BillingAirGappedPlanChangeBlocked { date },
        )
    }

    /// Payment Required (402) - the card was declined, so the plan was not bought.
    pub fn card_declined() -> Self {
        Self::coded(StatusCode::PAYMENT_REQUIRED, ErrorCode::BillingCardDeclined)
    }

    /// Payment Required (402) - a payment is on its way, and nothing is bought until it lands
    pub fn payment_processing() -> Self {
        Self::coded(
            StatusCode::PAYMENT_REQUIRED,
            ErrorCode::BillingPaymentProcessing,
        )
    }

    /// Payment Required (402) - the customer finishes the payment on Stripe's page at `url`.
    pub fn payment_unfinished(url: String) -> Self {
        Self::coded(
            StatusCode::PAYMENT_REQUIRED,
            ErrorCode::BillingPaymentUnfinished { url },
        )
    }

    // === Generic entity operations ===

    /// Forbidden (403) - access denied to entity
    pub fn entity_access_denied<T: Entity>(id: impl ToString) -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::EntityAccessDenied {
                entity: T::entity_name_singular().to_string(),
                id: id.to_string(),
            },
        )
    }

    /// Forbidden (403) - entity has expired
    pub fn entity_expired<T: Entity>() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::EntityExpired {
                entity: T::entity_name_singular().to_string(),
            },
        )
    }

    /// Forbidden (403) - entity is disabled
    pub fn entity_disabled<T: Entity>() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::EntityDisabled {
                entity: T::entity_name_singular().to_string(),
            },
        )
    }

    /// Forbidden (403) - daemon API key has expired.
    pub fn daemon_api_key_expired() -> Self {
        use crate::server::daemon_api_keys::r#impl::base::DaemonApiKey;
        Self::entity_expired::<DaemonApiKey>()
    }

    /// Forbidden (403) - daemon API key is disabled.
    pub fn daemon_api_key_disabled() -> Self {
        use crate::server::daemon_api_keys::r#impl::base::DaemonApiKey;
        Self::entity_disabled::<DaemonApiKey>()
    }

    /// Bad request (400) - at least one entity required
    pub fn entity_required<T: Entity>() -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::EntityRequired {
                entity: T::entity_name_singular().to_string(),
            },
        )
    }

    /// Bad request (400) - entity is on a different site
    pub fn entity_site_mismatch<T: Entity>() -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::EntitySiteMismatch {
                entity: T::entity_name_singular().to_string(),
            },
        )
    }

    /// Forbidden (403) - entity cannot be deleted
    pub fn entity_delete_forbidden<T: Entity>(reason: Option<&str>) -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::EntityDeleteForbidden {
                entity: T::entity_name_singular().to_string(),
                reason: reason.map(|r| r.to_string()),
            },
        )
    }

    /// Forbidden (403) - entity cannot be updated
    pub fn entity_update_forbidden<T: Entity>() -> Self {
        Self::coded(
            StatusCode::FORBIDDEN,
            ErrorCode::EntityUpdateForbidden {
                entity: T::entity_name_singular().to_string(),
            },
        )
    }

    // === Validation errors ===

    /// Bad request (400) - field cannot be empty
    pub fn field_empty(field: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::ValidationEmpty {
                field: field.to_string(),
            },
        )
    }

    /// Bad request (400) - no IDs provided for bulk operation
    pub fn bulk_empty() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::ValidationBulkEmpty)
    }

    // === IP address errors ===

    /// Bad request (400) - IP address is not within subnet range
    pub fn ip_address_out_of_range(ip: &str, subnet: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::IpAddressOutOfRange {
                ip: ip.to_string(),
                subnet: subnet.to_string(),
            },
        )
    }

    // === Subnet errors ===

    /// Bad request (400) - a user tried to create an Internet or Remote Network subnet
    pub fn subnet_type_seeded_per_site(subnet_type: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::SubnetTypeSeededPerSite {
                subnet_type: subnet_type.to_string(),
            },
        )
    }

    /// Bad request (400) - a person tried to move a range read from the network
    pub fn subnet_cidr_locked() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::SubnetCidrLocked)
    }

    /// Bad request (400) - a person tried to move a subnet to `0.0.0.0/0`
    pub fn subnet_cidr_organizational() -> Self {
        Self::coded(StatusCode::BAD_REQUEST, ErrorCode::SubnetCidrOrganizational)
    }

    /// Bad request (400) - another subnet on the site already has the requested range
    pub fn subnet_cidr_duplicate(subnet: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::SubnetCidrDuplicate {
                subnet: subnet.to_string(),
            },
        )
    }

    /// Bad request (400) - the requested range would leave an address in no subnet
    pub fn subnet_cidr_strands_address(ip: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::SubnetCidrStrandsAddress { ip: ip.to_string() },
        )
    }

    // === Share errors ===

    /// Forbidden (403) - password required for share
    pub fn share_password_required() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::SharePasswordRequired)
    }

    /// Forbidden (403) - incorrect share password
    /// Unauthorized (401), like a failed login: the viewer supplied a
    /// credential and it was wrong. The client shows this inline on the
    /// password gate, and 401 is the one status the app's error middleware
    /// stays quiet about, so a typo never raises a toast.
    pub fn share_password_incorrect() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::SharePasswordIncorrect)
    }

    /// Unauthorized (401) - share access token invalid or expired
    pub fn share_token_invalid() -> Self {
        Self::coded(StatusCode::UNAUTHORIZED, ErrorCode::ShareTokenInvalid)
    }

    // === Invite errors ===

    /// Forbidden (403) - invite already accepted
    pub fn invite_already_accepted() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::InviteAlreadyAccepted)
    }

    /// Forbidden (403) - invite email mismatch
    pub fn invite_email_mismatch() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::InviteEmailMismatch)
    }

    // === Email errors ===

    /// Internal error (500) - the configured mail server refused the message.
    pub fn email_delivery_failed() -> Self {
        Self::coded(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::EmailDeliveryFailed,
        )
    }

    /// Forbidden (429) - rate limit exceeded
    pub fn rate_limit_exceeded() -> Self {
        Self::coded(StatusCode::TOO_MANY_REQUESTS, ErrorCode::RateLimitExceeded)
    }

    // === Discovery errors ===

    pub fn discovery_session_not_found(id: Uuid) -> Self {
        Self::coded(
            StatusCode::NOT_FOUND,
            ErrorCode::DiscoverySessionNotFound { id },
        )
    }

    /// Bad request (400) - historical discovery is read-only
    pub fn discovery_historical_read_only() -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::DiscoveryHistoricalReadOnly,
        )
    }

    /// Bad request (400) - an id in the request names something the caller can't use here
    pub fn entity_reference_refused(field: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::EntityReferenceRefused {
                field: field.to_string(),
            },
        )
    }

    /// Bad request (400) - subnet is on a different site than the discovery
    pub fn discovery_subnet_site_mismatch(subnet: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::DiscoverySubnetSiteMismatch {
                subnet: subnet.to_string(),
            },
        )
    }

    // === Daemon errors ===

    /// Forbidden (403) - daemon cannot send updates for a different site
    pub fn daemon_site_mismatch() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::DaemonSiteMismatch)
    }

    /// Forbidden (403) - daemon cannot send updates for a different daemon
    pub fn daemon_identity_mismatch() -> Self {
        Self::coded(StatusCode::FORBIDDEN, ErrorCode::DaemonIdentityMismatch)
    }

    /// Bad request (400) - daemon version is older than server version
    pub fn daemon_version_too_old(daemon_version: &str, last_unsupported_version: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::DaemonVersionTooOld {
                daemon_version: daemon_version.to_string(),
                last_unsupported_version: last_unsupported_version.to_string(),
            },
        )
    }

    /// Bad request (400) - daemon runs on a different OS from the one it was created for
    pub fn daemon_os_mismatch(expected: &str, actual: &str) -> Self {
        Self::coded(
            StatusCode::BAD_REQUEST,
            ErrorCode::DaemonOsMismatch {
                expected: expected.to_string(),
                actual: actual.to_string(),
            },
        )
    }
}

/// Response extension carrying the coded error's stable string for metric labeling.
///
/// Set by `ApiError::into_response` and read by the request-logging middleware so
/// `http_requests_total` can be broken down by application error code without parsing
/// the response body. The wrapped value is the bounded `ErrorCode::code()` static str
/// (snake_case, inner fields stripped), so it never inflates label cardinality.
#[derive(Clone, Copy, Debug)]
pub struct MetricErrorCode(pub &'static str);

/// Response extension for a route that waits on purpose, such as a reachability probe of a
/// user-chosen address. The request-logging middleware leaves it out of
/// `http_request_duration_seconds`, so its timeouts don't read as server latency. It still
/// counts in `http_requests_total`.
#[derive(Clone, Copy, Debug)]
pub struct LatencyExempt;

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (code, params) = if let Some(ref error_code) = self.error_code {
            (Some(error_code.code().to_string()), error_code.params())
        } else {
            (None, None)
        };

        // Stable static code for metric labeling, captured before `self.message` moves.
        let metric_code = self.error_code.as_ref().map(|c| c.code());

        let response = ApiErrorResponse {
            success: false,
            error: Some(self.message),
            code,
            params,
            meta: ApiMeta::default(),
        };
        let mut response = (self.status, Json(response)).into_response();
        if let Some(code) = metric_code {
            response.extensions_mut().insert(MetricErrorCode(code));
        }
        response
    }
}

/// A mail server's rejection, translated for the client.
///
/// The rejection itself is deliberately not passed through. lettre's `Display` reproduces
/// the server's reply verbatim, which on Microsoft 365 includes the relay hostname and
/// per-request diagnostic tokens — detail an operator needs and an end user should never
/// be shown. The transport has already logged all of it; what reaches the client is a
/// translatable code and nothing else.
impl From<&lettre::transport::smtp::Error> for ApiError {
    fn from(_: &lettre::transport::smtp::Error) -> Self {
        Self::email_delivery_failed()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        // Check if this is an ApiError (preserves status code and error code)
        if let Some(api_err) = err.downcast_ref::<ApiError>() {
            return api_err.clone();
        }

        // A mail server rejection: coded, so the raw SMTP reply stays in the log.
        if let Some(smtp_err) = err.downcast_ref::<lettre::transport::smtp::Error>() {
            return smtp_err.into();
        }

        // Check if this is a ValidationError (should return 400)
        if let Some(validation_err) = err.downcast_ref::<ValidationError>() {
            tracing::warn!("Validation error: {}", validation_err.0);
            return Self::bad_request(&validation_err.0);
        }

        // A database error keeps its status mapping and its text stays in the log, wherever in
        // the chain it sits (storage wraps it with context).
        if let Some(sqlx_err) = err.chain().find_map(|e| e.downcast_ref::<sqlx::Error>()) {
            return sqlx_err.into();
        }

        // All other anyhow errors are internal server errors
        let msg = err.to_string();
        tracing::error!("Internal error: {}", msg);
        Self::internal_error(&msg)
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        Self::from(&err)
    }
}

impl From<&sqlx::Error> for ApiError {
    fn from(err: &sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => {
                tracing::warn!("Database error: row not found");
                Self::not_found("Row not found".to_string())
            }
            sqlx::Error::Database(db_err) => {
                // Check for constraint violations that indicate user error (400)
                if db_err.is_foreign_key_violation() {
                    tracing::warn!("Database error: foreign key violation - {}", db_err);
                    return Self::bad_request("Referenced entity does not exist");
                }
                if db_err.is_unique_violation() {
                    tracing::warn!("Database error: unique constraint violation - {}", db_err);
                    return Self::bad_request("Entity already exists");
                }
                if db_err.is_check_violation() {
                    tracing::warn!("Database error: check constraint violation - {}", db_err);
                    return Self::bad_request("Invalid data");
                }
                if db_err.code().as_deref() == Some("0A000") {
                    tracing::error!(
                        cached_plan_invalidated = true,
                        sqlstate = "0A000",
                        "Database error: cached prepared-statement plan invalidated by schema change - {}",
                        db_err
                    );
                    return Self::internal_error("Database operation failed");
                }
                // Other database errors are internal
                tracing::error!("Database error: {}", db_err);
                Self::internal_error("Database operation failed")
            }
            _ => {
                tracing::error!("Database error: {}", err);
                Self::internal_error("Database operation failed")
            }
        }
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(err: serde_json::Error) -> Self {
        // The parser's text quotes the value it couldn't read, which can be a password.
        tracing::error!(
            category = ?err.classify(),
            line = err.line(),
            column = err.column(),
            "JSON error"
        );
        Self::bad_request("Invalid JSON data")
    }
}

/// Custom JSON extractor that returns ApiError on rejection.
/// This ensures deserialization errors are returned in our standard API format.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let method = req.method().clone();
        // A nested router cuts its own prefix off the request's URI.
        let path = req
            .extensions()
            .get::<OriginalUri>()
            .map_or(req.uri(), |original| &original.0)
            .path()
            .to_string();
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(ApiJson(value)),
            Err(rejection) => {
                // The parser's text quotes the value it couldn't read, which can be a password, so
                // it goes to the caller and never to the log.
                let (refusal, message) = match &rejection {
                    // Without axum's own words in front: what is wrong, and the field when serde
                    // can name it (it can't inside a flattened struct).
                    JsonRejection::JsonDataError(e) => (
                        "wrong type or value",
                        e.source().map_or_else(|| e.body_text(), |e| e.to_string()),
                    ),
                    JsonRejection::JsonSyntaxError(e) => ("broken JSON", e.body_text()),
                    JsonRejection::MissingJsonContentType(e) => ("not sent as JSON", e.body_text()),
                    _ => ("unreadable body", rejection.body_text()),
                };
                let error = ApiError::bad_request(&message);
                tracing::warn!(%method, %path, status = error.status.as_u16(), refusal, "Refused a request body");
                Err(error)
            }
        }
    }
}

pub trait EmptyToOption<T> {
    fn empty_to_option(self) -> Option<T>;
}

// Implement for common types that can be "empty"
impl EmptyToOption<String> for String {
    fn empty_to_option(self) -> Option<String> {
        if self.is_empty() { None } else { Some(self) }
    }
}

impl EmptyToOption<String> for Option<String> {
    fn empty_to_option(self) -> Option<String> {
        match self {
            Some(s) if s.is_empty() => None,
            other => other,
        }
    }
}

impl<T> EmptyToOption<Vec<T>> for Vec<T> {
    fn empty_to_option(self) -> Option<Vec<T>> {
        if self.is_empty() { None } else { Some(self) }
    }
}

pub fn serialize_sensitive_info<S>(_key: &String, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str("**********")
}

pub fn serialize_optional_sensitive_info<S>(
    _key: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str("**********")
}

pub fn deserialize_empty_string_as_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(opt.and_then(|s| if s.is_empty() { None } else { Some(s) }))
}

pub fn deserialize_empty_vec_as_none<'de, D, T>(deserializer: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let opt = Option::<Vec<T>>::deserialize(deserializer)?;
    Ok(opt.and_then(|vec| if vec.is_empty() { None } else { Some(vec) }))
}

/// Forward-compatible deserialization for an optional nested type whose variant
/// set may grow on the server (e.g. a virtualization provider added in a newer
/// release). A value the current build cannot parse degrades to `None` instead
/// of failing the entire response — so an old daemon tolerates a newer server's
/// payload. Pairs with `#[serde(default)]`. Only the field that holds the type
/// becomes lenient; the type's own variants are untouched, so no exhaustive
/// `match` or metadata impl needs a fallback variant.
pub fn deserialize_lenient_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// [`deserialize_lenient_option`] for a field with a default: a value this build can't parse reads
/// as the default instead of failing the whole value. Pairs with `#[serde(default)]`.
pub fn deserialize_lenient_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Reads past a server-owned field, so no request can set it. Pairs with `#[serde(default)]`.
/// Used in place of `skip_deserializing`, which utoipa treats as `skip`: that would drop the field
/// from the schema and the generated types, though responses still carry it.
pub fn ignored<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default,
{
    serde::de::IgnoredAny::deserialize(deserializer)?;
    Ok(T::default())
}

#[cfg(test)]
mod metric_error_code_tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn coded_error_sets_metric_extension() {
        let resp = ApiError::coded(StatusCode::FORBIDDEN, ErrorCode::DaemonStandby).into_response();
        let code = resp
            .extensions()
            .get::<MetricErrorCode>()
            .expect("coded error should set MetricErrorCode extension");
        assert_eq!(code.0, ErrorCode::DaemonStandby.code());
    }

    #[test]
    fn uncoded_error_has_no_metric_extension() {
        let resp =
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "boom".to_string()).into_response();
        assert!(resp.extensions().get::<MetricErrorCode>().is_none());
    }
}

#[cfg(test)]
mod api_json_tests {
    use super::*;
    use crate::server::credentials::r#impl::base::Credential;
    use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
    use crate::server::hosts::r#impl::legacy::HostCreateRequestBody;
    use axum::{Router, body::Body, response::IntoResponse, routing::post};
    use tower::Service;

    /// A body a daemon-facing handler can't read is answered in the standard error envelope, so
    /// the daemon can report what the server rejected instead of guessing at the URL.
    #[tokio::test]
    async fn a_malformed_discovery_update_is_rejected_in_the_standard_format() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/discoveries/00000000-0000-0000-0000-000000000000/update")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"session_id": "not-a-uuid"}"#))
            .unwrap();

        let Err(rejection) = ApiJson::<DiscoveryUpdatePayload>::from_request(request, &()).await
        else {
            panic!("a malformed body must be rejected");
        };
        let response = rejection.into_response();

        assert!(response.status().is_client_error());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let parsed: ApiErrorResponse = serde_json::from_slice(&body).unwrap();
        assert!(!parsed.success);
        assert!(parsed.error.is_some_and(|message| !message.is_empty()));
    }

    /// Sends `body` to a route nested as the API's are, whose handler takes a `T` and must refuse
    /// it. Returns the caller's answer and the log.
    async fn refused<T: DeserializeOwned + Send + 'static>(
        path: &str,
        body: String,
    ) -> (String, String) {
        let route = Router::new().route("/", post(|_: ApiJson<T>| async {}));
        let mut api: Router = Router::new().nest(path, route);
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        let (response, log) = crate::tests::logged(tracing::Level::TRACE, api.call(request)).await;
        let response = response.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let answer: ApiErrorResponse = serde_json::from_slice(&body).unwrap();
        assert!(
            log.contains(&format!("method=POST path={path} status=400")),
            "{log}"
        );
        (answer.error.unwrap(), log)
    }

    /// A refused credential tells its caller what was expected and where, and leaves the secret out
    /// of the log.
    #[tokio::test]
    async fn a_refused_credential_keeps_its_secret_out_of_the_log() {
        const SECRET: &str = "hunter2-community";
        for (credential_type, expected) in [
            // Text where an object belongs.
            (format!(r#""{SECRET}""#), "CredentialType"),
            // The same in a nested field.
            (
                format!(r#"{{"type": "SnmpCommunity", "community": "{SECRET}"}}"#),
                "SecretValue",
            ),
            // Broken JSON.
            (
                format!(r#"{{"type": "SnmpCommunity", "community": "{SECRET}" oops"#),
                "line 1",
            ),
        ] {
            let body = format!(r#"{{"name": "Core", "credential_type": {credential_type}}}"#);
            let (answer, log) = refused::<Credential>("/api/v1/credentials", body).await;
            assert!(answer.contains(expected), "{answer}");
            assert!(!log.contains(SECRET), "{log}");
        }
    }

    /// A host body is read in two formats by its own code. The caller learns what each one missed,
    /// and the log holds no value.
    #[tokio::test]
    async fn a_refused_host_keeps_its_values_out_of_the_log() {
        const SECRET: &str = "hunter2-pasted";
        let body = format!(r#"{{"name": "edge", "tags": "{SECRET}"}}"#);
        let (answer, log) = refused::<HostCreateRequestBody>("/api/v1/hosts", body).await;
        for cause in ["expected a sequence", "missing field `host`"] {
            assert!(answer.contains(cause), "{answer}");
        }
        assert!(!log.contains(SECRET), "{log}");
    }

    /// A `serde_json` error that a handler passes on with `?`.
    #[tokio::test]
    async fn a_json_error_keeps_its_value_out_of_the_log() {
        let error = serde_json::from_str::<u16>(r#""hunter2""#).unwrap_err();
        assert!(error.to_string().contains("hunter2"));
        let (_, log) =
            crate::tests::logged(tracing::Level::TRACE, async { ApiError::from(error) }).await;
        assert!(log.contains("JSON error"), "{log}");
        assert!(!log.contains("hunter2"), "{log}");
    }
}

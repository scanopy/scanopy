use crate::server::{
    organizations::r#impl::base::Organization, shared::types::api::ApiError, sites::r#impl::Site,
};
use uuid::Uuid;

/// Validates that a user has access to a site.
/// Returns an error if the site_id is not in the user's allowed sites.
pub fn validate_site_access(
    site_id: Option<Uuid>,
    user_site_ids: &[Uuid],
    _action: &str,
) -> Result<(), ApiError> {
    if let Some(site_id) = site_id
        && !user_site_ids.contains(&site_id)
    {
        return Err(ApiError::entity_access_denied::<Site>(site_id));
    }
    Ok(())
}

/// Validates that a user has access to every site in `site_ids`.
/// Returns an error on the first id not in the caller's allowed sites.
/// In-memory subset check — use for caller-supplied site-id sets that are
/// validated directly against `auth.site_ids()` (no DB lookup needed).
pub fn validate_site_ids_access(site_ids: &[Uuid], user_site_ids: &[Uuid]) -> Result<(), ApiError> {
    for site_id in site_ids {
        if !user_site_ids.contains(site_id) {
            return Err(ApiError::entity_access_denied::<Site>(*site_id));
        }
    }
    Ok(())
}

/// Validates that a user has access to an organization.
/// Returns an error if the organization_id doesn't match the user's organization.
pub fn validate_organization_access(
    entity_organization_id: Option<Uuid>,
    user_organization_id: Uuid,
    _action: &str,
) -> Result<(), ApiError> {
    if let Some(organization_id) = entity_organization_id
        && organization_id != user_organization_id
    {
        return Err(ApiError::entity_access_denied::<Organization>(
            organization_id,
        ));
    }
    Ok(())
}

/// Validates entity field constraints (custom validation logic).
/// Returns a bad request error if validation fails.
pub fn validate_entity<F>(validate_fn: F, entity_name: &str) -> Result<(), ApiError>
where
    F: FnOnce() -> Result<(), String>,
{
    validate_fn().map_err(|err| {
        ApiError::bad_request(&format!("{} validation failed: {}", entity_name, err))
    })
}

/// Combined validation for create operations.
/// Validates site access, organization access, and entity constraints.
pub fn validate_create_access(
    site_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    user_site_ids: &[Uuid],
    user_organization_id: Uuid,
) -> Result<(), ApiError> {
    validate_site_access(site_id, user_site_ids, "create")?;
    validate_organization_access(organization_id, user_organization_id, "create")?;
    Ok(())
}

/// Validates a domain for safe use in CSP frame-ancestors.
/// Rejects characters that could allow CSP directive injection (spaces, semicolons, quotes).
/// Allows: alphanumeric, dots, hyphens, colons (port), asterisks (wildcard).
pub fn validate_csp_domain(domain: &str) -> Result<(), ApiError> {
    if domain.is_empty() {
        return Err(ApiError::bad_request("Domain cannot be empty"));
    }
    let valid = domain
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '*'));
    if !valid {
        return Err(ApiError::bad_request(&format!(
            "Domain '{}' contains invalid characters. Only alphanumeric, dots, hyphens, colons, and wildcards are allowed.",
            domain
        )));
    }
    Ok(())
}

/// Validation for bulk delete operations.
/// Validates site access and organization access for deleting multiple entities.
pub fn validate_bulk_delete_access(
    site_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    user_site_ids: &[Uuid],
    user_organization_id: Uuid,
) -> Result<(), ApiError> {
    if let Some(site_id) = site_id
        && !user_site_ids.contains(&site_id)
    {
        return Err(ApiError::entity_access_denied::<Site>(site_id));
    }
    if let Some(organization_id) = organization_id
        && organization_id != user_organization_id
    {
        return Err(ApiError::entity_access_denied::<Organization>(
            organization_id,
        ));
    }
    Ok(())
}

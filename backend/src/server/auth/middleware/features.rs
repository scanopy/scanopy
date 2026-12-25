use crate::server::{
    auth::middleware::{
        auth::{AuthError, AuthenticatedEntity},
        cache::CachedOrganization,
        permissions::{Authorized, InOrganization},
    },
    billing::types::{
        base::{BillingPlan, BillingPlanFeatures, LimitSource, LimitType},
        features::Feature,
    },
    config::AppState,
    organizations::r#impl::base::Organization,
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::BillingOperation,
        },
        services::traits::CrudService,
        storage::filter::StorableFilter,
        types::{api::ApiError, error_codes::ErrorCode, metadata::TypeMetadataProvider},
    },
    sites::r#impl::Site,
    users::r#impl::permissions::UserOrgPermissions,
};
use async_trait::async_trait;
use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};

/// Context available for feature/quota checks
pub struct FeatureCheckContext<'a> {
    pub organization: &'a Organization,
    pub plan: BillingPlan,
    pub app_state: &'a AppState,
    pub permissions: UserOrgPermissions,
}

pub enum FeatureCheckResult {
    Allowed,
    Denied { error: ApiError },
    PaymentRequired { message: String },
}

impl FeatureCheckResult {
    pub fn denied(msg: impl Into<String>) -> Self {
        let message = msg.into();
        Self::Denied {
            error: ApiError::forbidden(&message),
        }
    }

    pub fn denied_with_error(error: ApiError) -> Self {
        Self::Denied { error }
    }

    pub fn payment_required(msg: impl Into<String>) -> Self {
        Self::PaymentRequired {
            message: msg.into(),
        }
    }

    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed)
    }

    pub fn into_result(self) -> Result<(), ApiError> {
        match self {
            Self::Allowed => Ok(()),
            Self::Denied { error } => Err(error),
            Self::PaymentRequired { message } => Err(ApiError::payment_required(&message)),
        }
    }
}

#[async_trait]
pub trait FeatureCheck: Send + Sync + Default {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult;
}

// ============ Extractor ============

pub struct RequireFeature<T: FeatureCheck> {
    pub permissions: UserOrgPermissions,
    pub plan: BillingPlan,
    pub organization: Organization,
    pub _phantom: std::marker::PhantomData<T>,
}

impl<S, T> FromRequestParts<S> for RequireFeature<T>
where
    S: Send + Sync + AsRef<AppState>,
    T: FeatureCheck + Default,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = Authorized::<InOrganization>::from_request_parts(parts, state).await?;
        let permissions = auth
            .entity
            .permissions()
            .ok_or_else(|| AuthError(ApiError::internal_error("No permissions")))?;
        let organization_id = auth
            .organization_id()
            .ok_or_else(|| AuthError(ApiError::internal_error("No organization")))?;

        let app_state = state.as_ref();

        // Use cached organization lookup (may have been cached by billing middleware)
        let organization = CachedOrganization::get_or_load(parts, app_state, &organization_id)
            .await
            .map_err(AuthError)?;

        // Plan from the cached organization row.
        let plan = organization.base.plan;

        let ctx = FeatureCheckContext {
            organization: &organization,
            plan,
            app_state,
            permissions,
        };

        let checker = T::default();
        checker.check(&ctx).await.into_result().map_err(AuthError)?;
        Ok(RequireFeature {
            permissions,
            plan,
            organization,
            _phantom: std::marker::PhantomData,
        })
    }
}

impl<T: FeatureCheck> RequireFeature<T> {
    /// Checks a second feature that only some requests to the route need, such as an MCP key among
    /// API keys.
    pub async fn also_requires<U: FeatureCheck>(
        &self,
        app_state: &AppState,
    ) -> Result<(), ApiError> {
        let ctx = FeatureCheckContext {
            organization: &self.organization,
            plan: self.plan,
            app_state,
            permissions: self.permissions,
        };
        U::default().check(&ctx).await.into_result()
    }
}

// ============ Concrete Checkers ============

#[derive(Default)]
pub struct InviteUsersFeature;

#[async_trait]
impl FeatureCheck for InviteUsersFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.can_invite_users() {
            return FeatureCheckResult::denied("Your plan does not include inviting users");
        }

        // Seat check happens in the handler where we have access to the request body
        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct ApiKeyFeature;

#[async_trait]
impl FeatureCheck for ApiKeyFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().api_access {
            return FeatureCheckResult::payment_required("Your plan does not include api access");
        }

        FeatureCheckResult::Allowed
    }
}

/// Gates the MCP server and its keys. While the feature is Coming soon, a release build refuses it
/// on every plan: the terms don't cover connecting an agent yet. A debug build stays open for
/// testing.
#[derive(Default)]
pub struct McpServerFeature;

impl McpServerFeature {
    /// Refuses while the MCP server is Coming soon, unless this is a debug build, and on a plan
    /// without it.
    pub fn refuse(plan: &BillingPlanFeatures, debug_build: bool) -> Result<(), ApiError> {
        if Feature::McpServer.is_coming_soon() && !debug_build {
            return Err(ApiError::forbidden("The MCP server isn't available yet"));
        }
        if !plan.mcp_server {
            return Err(ApiError::coded(
                StatusCode::PAYMENT_REQUIRED,
                ErrorCode::BillingFeatureNotAvailable {
                    feature: Feature::McpServer.name().to_string(),
                },
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl FeatureCheck for McpServerFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        match Self::refuse(&ctx.plan.features(), cfg!(debug_assertions)) {
            Ok(()) => FeatureCheckResult::Allowed,
            Err(refused) => FeatureCheckResult::denied_with_error(refused),
        }
    }
}

#[derive(Default)]
pub struct SharingFeature;

#[async_trait]
impl FeatureCheck for SharingFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().sharing {
            return FeatureCheckResult::payment_required(
                "Your plan does not include sharing. Upgrade to share live network diagrams.",
            );
        }

        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct TopologyViewFeature;

#[async_trait]
impl FeatureCheck for TopologyViewFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().includes_topology() {
            return FeatureCheckResult::payment_required(
                "Your plan does not include the topology view. Choose a plan to explore your network as a diagram.",
            );
        }

        FeatureCheckResult::Allowed
    }
}

const TAGGING_NOT_INCLUDED: &str =
    "Your plan does not include tagging. Choose a plan to tag hosts, services and other entities.";

#[derive(Default)]
pub struct TaggingFeature;

#[async_trait]
impl FeatureCheck for TaggingFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().tagging {
            return FeatureCheckResult::payment_required(TAGGING_NOT_INCLUDED);
        }

        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct MermaidExportFeature;

#[async_trait]
impl FeatureCheck for MermaidExportFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().mermaid_export {
            return FeatureCheckResult::payment_required(
                "Your plan does not include Mermaid export",
            );
        }

        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct ConfluenceExportFeature;

#[async_trait]
impl FeatureCheck for ConfluenceExportFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        if !ctx.plan.features().confluence_export {
            return FeatureCheckResult::payment_required(
                "Your plan does not include Confluence export",
            );
        }

        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct TakeSnapshotFeature;

#[async_trait]
impl FeatureCheck for TakeSnapshotFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        use crate::server::billing::types::base::LimitType;

        let retention = ctx
            .plan
            .snapshot_retention_days(ctx.app_state.config.snapshot_retention_days_override);
        if retention == 0 {
            let _ = ctx
                .app_state
                .services
                .event_bus
                .publish(Event::new(
                    OrgScope {
                        organization_id: ctx.organization.id,
                    },
                    BillingOperation::FeatureLimitHit {
                        limit_type: LimitType::Snapshots,
                        current_count: 0,
                        limit: 0,
                        plan: ctx.plan,
                        source: LimitSource::Api,
                    },
                    AuthenticatedEntity::System,
                ))
                .await;

            return FeatureCheckResult::payment_required(
                "Snapshots aren't available on your plan. Upgrade to capture point-in-time topology.",
            );
        }

        FeatureCheckResult::Allowed
    }
}

#[derive(Default)]
pub struct CreateSiteFeature;

#[async_trait]
impl FeatureCheck for CreateSiteFeature {
    async fn check(&self, ctx: &FeatureCheckContext<'_>) -> FeatureCheckResult {
        // Check sites quota if there's a limit and user doesn't have a plan that lets them buy more sites
        if let Some(max_sites) = ctx.plan.config().included_sites
            && ctx.plan.config().site_cents.is_none()
        {
            let org_filter = StorableFilter::<Site>::new_from_org_id(&ctx.organization.id);

            let current_sites = ctx
                .app_state
                .services
                .site_service
                .get_all(org_filter)
                .await
                .map(|o| o.len())
                .unwrap_or(0);

            if current_sites >= max_sites as usize {
                let _ = ctx
                    .app_state
                    .services
                    .event_bus
                    .publish(Event::new(
                        OrgScope {
                            organization_id: ctx.organization.id,
                        },
                        BillingOperation::FeatureLimitHit {
                            limit_type: LimitType::Sites,
                            current_count: current_sites as u64,
                            limit: max_sites,
                            plan: ctx.plan,
                            source: LimitSource::Api,
                        },
                        AuthenticatedEntity::System,
                    ))
                    .await;

                return FeatureCheckResult::denied(format!(
                    "Site limit reached ({}/{}). Upgrade your plan for more sites.",
                    current_sites, max_sites
                ));
            }
        }

        FeatureCheckResult::Allowed
    }
}

/// Whether `next` changes an entity's tags from `current`, order aside.
pub fn tags_changed(current: Option<&Vec<uuid::Uuid>>, next: Option<&Vec<uuid::Uuid>>) -> bool {
    let sorted = |tags: Option<&Vec<uuid::Uuid>>| {
        let mut tags = tags.cloned().unwrap_or_default();
        tags.sort_unstable();
        tags
    };
    sorted(current) != sorted(next)
}

/// Refuse a change to an entity's tags made through its own create or update
/// when the organization's plan has no tagging. The tag endpoints check
/// [`TaggingFeature`] themselves; tags written by discovery never come
/// through here.
pub async fn ensure_tagging_allowed(
    state: &AppState,
    organization_id: &uuid::Uuid,
) -> Result<(), ApiError> {
    let organization = state
        .services
        .organization_service
        .get_by_id(organization_id)
        .await
        .map_err(|e| ApiError::internal_error(&e.to_string()))?
        .ok_or_else(ApiError::organization_required)?;
    if organization.base.plan.features().tagging {
        Ok(())
    } else {
        Err(ApiError::payment_required(TAGGING_NOT_INCLUDED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::get_enterprise_plan;

    /// Tests are debug builds, so the build type is passed in.
    #[test]
    fn a_release_build_holds_the_mcp_server_until_it_ships() {
        let mut plan = get_enterprise_plan().features();
        assert!(McpServerFeature::refuse(&plan, true).is_ok());
        assert_eq!(
            McpServerFeature::refuse(&plan, false).is_err(),
            Feature::McpServer.is_coming_soon()
        );

        // The REST API alone doesn't include it.
        plan.mcp_server = false;
        assert!(plan.api_access);
        assert!(McpServerFeature::refuse(&plan, true).is_err());
    }
}

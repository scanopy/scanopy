//! Deleting an organization or resetting its data, and the Cloud sweeps that delete inactive
//! organizations ([`inactivity`]) and expired license check-ins ([`license_check_ins`]).

mod inactivity;
mod license_check_ins;

use std::sync::Arc;

use anyhow::Result;
use uuid::Uuid;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::service::BillingService,
    config::DeploymentType,
    credentials::{r#impl::base::Credential, service::CredentialService},
    email::service::EmailService,
    invites::{r#impl::base::Invite, service::InviteService},
    license::instances::service::LicenseInstanceService,
    organizations::{r#impl::base::Organization, service::OrganizationService},
    shared::{
        events::{
            bus::EventBus,
            types::{DeletionReason, UpdateReason},
        },
        services::traits::CrudService,
        storage::{filter::StorableFilter, traits::Storage},
    },
    sites::{r#impl::Site, service::SiteService},
    tags::{
        groups::{base::TagGroup, service::TagGroupService},
        r#impl::base::Tag,
        service::TagService,
    },
    user_api_keys::{r#impl::base::UserApiKey, service::UserApiKeyService},
    users::{
        r#impl::{base::User, permissions::UserOrgPermissions},
        service::UserService,
    },
};

/// An organization's lifecycle across every entity it owns: deleting it, resetting its data, and
/// the Cloud sweeps that delete it after inactivity.
pub struct OrganizationLifecycleService {
    pub organization_service: Arc<OrganizationService>,
    pub user_service: Arc<UserService>,
    pub tag_service: Arc<TagService>,
    pub tag_group_service: Arc<TagGroupService>,
    pub site_service: Arc<SiteService>,
    pub user_api_key_service: Arc<UserApiKeyService>,
    pub invite_service: Arc<InviteService>,
    pub credential_service: Arc<CredentialService>,
    pub license_instance_service: Arc<LicenseInstanceService>,
    pub email_service: Option<Arc<EmailService>>,
    pub billing_service: Option<Arc<BillingService>>,
    pub event_bus: Arc<EventBus>,
    pub deployment_type: DeploymentType,
}

impl OrganizationLifecycleService {
    /// Delete `org`: its Stripe customer (best-effort), its data, every user in it, and the
    /// organization itself, which publishes its `Deleted` event with `reason`.
    pub async fn delete_organization(
        &self,
        org: &Organization,
        actor: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<()> {
        // Stripe cancels the customer's subscriptions when it deletes the customer. A failure
        // here doesn't block the deletion: the webhook handlers do nothing for a missing org.
        if let (Some(customer_id), Some(billing)) = (
            org.base.stripe_customer_id.as_deref(),
            self.billing_service.as_ref(),
        ) && let Err(e) = billing.delete_stripe_customer(customer_id).await
        {
            tracing::error!(
                organization_id = %org.id,
                stripe_customer_id = %customer_id,
                error = %e,
                "Failed to delete Stripe customer during org deletion — proceeding"
            );
        }

        self.delete_data(&org.id).await?;

        let user_ids: Vec<Uuid> = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_org_id(&org.id))
            .await?
            .iter()
            .map(|u| u.id)
            .collect();
        if !user_ids.is_empty() {
            self.user_service.storage().delete_many(&user_ids).await?;
        }

        self.organization_service
            .delete(&org.id, actor, reason)
            .await
    }

    /// Delete the org's data, then publish `OrganizationReset`: `OrgSetupService` gives it back
    /// the setup data it started with.
    pub async fn reset_organization(
        &self,
        organization_id: Uuid,
        authentication: AuthenticatedEntity,
    ) -> Result<()> {
        // Read before the delete: an org that hasn't picked a plan gets its site back only if it
        // had one.
        let had_sites = !self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&organization_id))
            .await?
            .is_empty();

        self.delete_data(&organization_id).await?;

        self.organization_service
            .modify(
                organization_id,
                authentication,
                UpdateReason::OrganizationReset { had_sites },
                |_| {},
            )
            .await?;
        Ok(())
    }

    /// Delete everything the organization holds except its owners and the organization itself.
    ///
    /// Uses storage-level bulk deletes instead of service-level `delete_all_for_org`, to avoid
    /// O(N) per-entity tag removal and event publishing. This is safe because the whole org's
    /// data goes, not selected entities, and tags are deleted first: `tag_id REFERENCES tags(id)
    /// ON DELETE CASCADE` cleans up every entity_tags row.
    pub async fn delete_data(&self, organization_id: &Uuid) -> Result<()> {
        // Deletes run sequentially: several of these cascades overlap on shared junction rows
        // (networks and user_api_keys both cascade site_assignments; tags cascade entity_tags),
        // so running them concurrently risks lock-ordering deadlocks for negligible gain.

        // 1. Tags. CASCADE on tag_id cleans up entity_tags.
        self.tag_service
            .storage()
            .delete_by_filter(StorableFilter::<Tag>::new_from_org_id(organization_id))
            .await?;
        // Then the groups those tags were in, system groups included: a reset gets them back
        // from `OrgSetupService`, and demo data seeds its own.
        self.tag_group_service
            .storage()
            .delete_by_filter(StorableFilter::<TagGroup>::new_from_org_id(organization_id))
            .await?;

        // 2. Sites. CASCADE handles every site-scoped entity (hosts, services, subnets,
        //    topologies, shares, daemons, discoveries, ports, bindings, interfaces, IP
        //    addresses, daemon API keys, etc.).
        self.site_service
            .storage()
            .delete_by_filter(StorableFilter::<Site>::new_from_org_id(organization_id))
            .await?;

        // 3. Org-scoped entities not tied to sites.
        self.user_api_key_service
            .storage()
            .delete_by_filter(StorableFilter::<UserApiKey>::new_from_org_id(
                organization_id,
            ))
            .await?;
        self.invite_service
            .storage()
            .delete_by_filter(StorableFilter::<Invite>::new_from_org_id(organization_id))
            .await?;
        self.credential_service
            .storage()
            .delete_by_filter(StorableFilter::<Credential>::new_from_org_id(
                organization_id,
            ))
            .await?;

        // 4. Users other than owners.
        let non_owner_user_ids: Vec<Uuid> = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_org_id(organization_id))
            .await?
            .iter()
            .filter(|u| u.base.permissions != UserOrgPermissions::Owner)
            .map(|u| u.id)
            .collect();
        if !non_owner_user_ids.is_empty() {
            self.user_service
                .storage()
                .delete_many(&non_owner_user_ids)
                .await?;
        }

        Ok(())
    }
}

//! Gathers the facts the Setup list reads, through each entity's service, and lists the steps.

use std::{collections::BTreeSet, sync::Arc};

use anyhow::Result;
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::items::{LicenseServerFacts, SetupContext, SetupCounts};
use super::types::{SetupCompletion, SetupItemDiscriminants, SetupListEntry, SetupOperation};
use crate::server::openapi::SERVER_VERSION;
use crate::server::servers::{r#impl::health::ServerHealth, service::ServerService};
use crate::server::{
    auth::{
        access::{Action, Resource},
        middleware::auth::AuthenticatedEntity,
    },
    config::DeploymentType,
    daemons::{
        r#impl::{api::DaemonHealth, base::Daemon, version::DaemonVersionPolicy},
        service::DaemonService,
    },
    dependencies::service::DependencyService,
    invites::{r#impl::base::Invite, service::InviteService},
    organizations::{r#impl::base::Organization, service::OrganizationService},
    shared::{services::traits::CrudService, storage::filter::StorableFilter},
    shares::service::ShareService,
    sites::{r#impl::Site, service::SiteService},
    tags::{groups::base::TagGroupType, r#impl::base::Tag, service::TagService},
    user_api_keys::service::UserApiKeyService,
    users::service::UserService,
};

pub struct SetupService {
    pub site_service: Arc<SiteService>,
    pub daemon_service: Arc<DaemonService>,
    pub dependency_service: Arc<DependencyService>,
    pub share_service: Arc<ShareService>,
    pub user_api_key_service: Arc<UserApiKeyService>,
    pub user_service: Arc<UserService>,
    pub invite_service: Arc<InviteService>,
    pub tag_service: Arc<TagService>,
    pub organization_service: Arc<OrganizationService>,
    pub server_service: Arc<ServerService>,
    pub deployment_type: DeploymentType,
}

impl SetupService {
    /// The org's facts. `entity` is the user the list is for, whose writable resources decide
    /// which steps apply. `None` for the sweep.
    pub async fn gather(
        &self,
        org: &Organization,
        entity: Option<&AuthenticatedEntity>,
    ) -> Result<SetupContext> {
        let org_id = org.id;
        let cloud = self.deployment_type == DeploymentType::Cloud;
        let can_write = entity.map(|e| {
            Resource::iter()
                .filter(|r| e.can(*r, Action::Write))
                .collect::<BTreeSet<_>>()
        });
        // A license-plan org on Scanopy Cloud runs its app on its own server, so its one step is
        // that server, read from Cloud's record of its servers, and none of its network is read.
        if cloud && org.base.plan.license_plan().is_some() {
            let servers = self.server_service.list(org_id).await?;
            let running = org.base.license_checkin_at.is_some()
                || servers
                    .iter()
                    .any(|s| s.has_checked_in() || s.base.confirmed_running);
            // Read as the Issues list reads them, so the step and the ServerHealth Issue name the
            // same server.
            let now = crate::server::shared::clock::now();
            let limits = org.license_instance_limits();
            let latest = semver::Version::parse(SERVER_VERSION).ok();
            let pending_server_id = ServerHealth::pending_first_server(
                org.install_server_step_done(),
                servers.iter().map(|s| {
                    (
                        s.id,
                        s.created_at,
                        ServerHealth::of(s, &servers, limits, latest.as_ref(), now),
                    )
                }),
            );
            return Ok(SetupContext {
                recorded: org.base.setup.iter().copied().collect(),
                pending_daemon_id: None,
                first_scan_daemon_id: None,
                counts: SetupCounts::default(),
                has_tag_assignment: false,
                has_application_tag_assignment: false,
                has_client_tag: false,
                use_case: org.base.use_case,
                plan: org.base.plan,
                cloud,
                intents: Vec::new(),
                can_write,
                license_server: Some(LicenseServerFacts {
                    expects_server: !org.is_lapsed(),
                    running,
                    pending_server_id,
                }),
            });
        }
        let site_ids: Vec<Uuid> = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org_id))
            .await?
            .iter()
            .map(|s| s.id)
            .collect();

        // InstallDaemon shows the first daemon until one connects, and RunFirstScan follows the
        // first daemon to connect.
        let policy = DaemonVersionPolicy::default();
        let mut daemons = self
            .daemon_service
            .get_all(StorableFilter::<Daemon>::new_from_site_ids(&site_ids))
            .await?;
        daemons.sort_by_key(|d| d.created_at);
        let first_scan_daemon_id = daemons
            .iter()
            .find(|d| d.base.last_seen.is_some())
            .map(|d| d.id);
        let pending_daemon_id = DaemonHealth::pending_first_daemon(
            org.has_setup(SetupItemDiscriminants::InstallDaemon),
            daemons.iter().map(|d| {
                (
                    d.id,
                    DaemonHealth::of(
                        &d.base,
                        &policy.evaluate(d.base.version.as_ref()),
                        org.base.plan.is_demo(),
                    ),
                )
            }),
        );

        let now = crate::server::shared::clock::now();
        let counts = SetupCounts {
            dependencies: self.dependency_service.count_for_sites(&site_ids).await?,
            user_api_keys: self.user_api_key_service.count_for_org(&org_id).await?,
            shares: self.share_service.count_for_sites(&site_ids).await?,
            members: self.user_service.count_for_org(&org_id).await?,
            pending_invites: self
                .invite_service
                .get_all(StorableFilter::<Invite>::new_from_org_id(&org_id))
                .await?
                .iter()
                .filter(|i| i.base.expires_at > now)
                .count() as u64,
            sites: site_ids.len() as u64,
        };

        // Read only while the step is still to do: once recorded, it stays done.
        let has_tag_assignment = !org.has_setup(SetupItemDiscriminants::Tags) && {
            let tag_ids: Vec<Uuid> = self
                .tag_service
                .get_all(StorableFilter::<Tag>::new_from_org_id(&org_id).live())
                .await?
                .iter()
                .map(|t| t.id)
                .collect();
            self.tag_service.has_live_assignment(&tag_ids).await?
        };
        let has_application_tag_assignment = !org
            .has_setup(SetupItemDiscriminants::ApplicationTags)
            && match self.tag_service.application_group_id(&org_id).await? {
                Some(group_id) => {
                    let tag_ids: Vec<Uuid> = self
                        .tag_service
                        .live_tags_in_group(group_id)
                        .await?
                        .iter()
                        .map(|t| t.id)
                        .collect();
                    // On a host or a service: either groups it on the Application view.
                    self.tag_service.has_live_assignment(&tag_ids).await?
                }
                None => false,
            };
        // Clients are named before any site is tagged, so a Client tag existing is enough. Read
        // only for a use case that lists the step.
        let has_client_tag = org
            .base
            .use_case
            .setup_items()
            .contains(&SetupItemDiscriminants::ClientTags)
            && !org.has_setup(SetupItemDiscriminants::ClientTags)
            && !self
                .tag_service
                .system_group_tags(&org_id, TagGroupType::Client)
                .await?
                .1
                .is_empty();

        Ok(SetupContext {
            recorded: org.base.setup.iter().copied().collect(),
            pending_daemon_id,
            first_scan_daemon_id,
            counts,
            has_tag_assignment,
            has_application_tag_assignment,
            has_client_tag,
            use_case: org.base.use_case,
            plan: org.base.plan,
            cloud,
            intents: org.base.intents.clone().unwrap_or_default(),
            can_write,
            license_server: None,
        })
    }

    /// Every type's entry in declaration order, with the steps the org's intents name moved up
    /// ([`SetupContext::list_rank`]).
    pub fn list(ctx: &SetupContext) -> Vec<SetupListEntry> {
        let mut entries: Vec<SetupListEntry> = SetupItemDiscriminants::iter()
            .flat_map(|t| t.items(ctx))
            .collect();
        // Stable, so entries of one rank keep declaration order.
        entries.sort_by_key(|entry| ctx.list_rank(SetupItemDiscriminants::from(&entry.item)));
        entries
    }

    /// Record each type the org's rows show done and `organizations.setup` doesn't hold yet, so
    /// it stays done after the rows change, and add it to `ctx`.
    pub async fn record_newly_done(
        &self,
        ctx: &mut SetupContext,
        organization_id: Uuid,
        entity: &AuthenticatedEntity,
    ) -> Result<()> {
        let newly_done: Vec<SetupItemDiscriminants> = SetupItemDiscriminants::iter()
            .filter(|t| !ctx.recorded.contains(t) && t.live_done(ctx))
            .collect();
        for item_type in newly_done {
            self.organization_service
                .record_setup(
                    organization_id,
                    SetupOperation::Completed {
                        item_type,
                        completion: SetupCompletion::Done,
                        subject_id: None,
                        answers: None,
                    },
                    entity.clone(),
                )
                .await?;
            ctx.recorded.insert(item_type);
        }
        Ok(())
    }

    /// The Setup list `entity` sees: every step that applies to it, each with its state. Steps
    /// are about the org, so every member reads them.
    pub async fn for_user(
        &self,
        org: &Organization,
        entity: &AuthenticatedEntity,
    ) -> Result<Vec<SetupListEntry>> {
        let mut ctx = self.gather(org, Some(entity)).await?;
        self.record_newly_done(&mut ctx, org.id, entity).await?;
        Ok(Self::list(&ctx))
    }
}

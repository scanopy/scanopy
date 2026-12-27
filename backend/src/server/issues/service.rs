//! Gathers the facts the Issues list reads, through each entity's service, and lists the Issues.

use std::{
    collections::{BTreeSet, HashMap},
    net::IpAddr,
    sync::Arc,
};

use anyhow::Result;
use strum::{IntoDiscriminant, IntoEnumIterator};
use uuid::Uuid;

use super::items::{
    BillingFacts, CloudLicenseFacts, DaemonHostCredential, IssueContext, IssueDaemon, IssueServer,
    IssueSite, LicenseFacts, ServerFacts, ServerState, TargetlessCredential, UncoveredIntegration,
};
use super::types::{
    IssueCategory, IssueDiscriminants, IssueEntry, IssueFilterQuery, IssueOrderField,
    IssuePriority, SubjectNames,
};
use crate::server::hosts::r#impl::{base::Host, name_ladder::UNNAMED_HOST};
use crate::server::openapi::SERVER_VERSION;
use crate::server::servers::r#impl::health::ServerHealth;
use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::{
    handlers::{
        cache::AppCache,
        list::{Computed, ComputedValue, ListOrdering, ListRows},
    },
    types::metadata::HasId,
};
use crate::server::{
    auth::{
        access::{Action, Resource},
        middleware::auth::AuthenticatedEntity,
    },
    billing::service::BillingService,
    config::{DeploymentType, ServerConfig},
    credentials::{
        r#impl::{
            base::Credential,
            mapping::Target,
            types::{CredentialFreeDetection, CredentialIntegration},
        },
        service::{CredentialService, FoundIntegration},
    },
    daemons::{
        r#impl::{api::DaemonHealth, base::Daemon, version::DaemonVersionPolicy},
        service::DaemonService,
    },
    discovery::service::DiscoveryService,
    email::service::EmailService,
    github::latest_release,
    hosts::service::HostService,
    license::{instances::service::LicenseInstanceService, service::LicenseService},
    organizations::{r#impl::base::Organization, service::OrganizationService},
    services::{r#impl::base::Service, service::ServiceService},
    setup::types::SetupItemDiscriminants,
    shared::{
        services::traits::CrudService, storage::filter::StorableFilter,
        types::entities::EntitySource,
    },
    sites::{r#impl::Site, service::SiteService},
    subnets::service::SubnetService,
    users::service::UserService,
};

#[cfg_attr(test, derive(Clone))]
pub struct IssueService {
    pub site_service: Arc<SiteService>,
    pub daemon_service: Arc<DaemonService>,
    pub discovery_service: Arc<DiscoveryService>,
    pub credential_service: Arc<CredentialService>,
    pub host_service: Arc<HostService>,
    pub subnet_service: Arc<SubnetService>,
    pub service_service: Arc<ServiceService>,
    pub organization_service: Arc<OrganizationService>,
    /// Reads the org's owner, whose address a Stuck report carries.
    pub user_service: Arc<UserService>,
    /// Reads whether a license-plan org has a quote out. Scanopy Cloud only.
    pub billing_service: Option<Arc<BillingService>>,
    /// Reads the server's license. A server with a license key only.
    pub license_service: Option<Arc<LicenseService>>,
    /// Reads the servers a license-plan org's key checked in from, which Scanopy Cloud counts
    /// against the plan's limit, and the facts a self-hosted server recorded about itself.
    pub license_instance_service: Arc<LicenseInstanceService>,
    pub server_service: Arc<crate::server::servers::service::ServerService>,
    /// Sends the Issue emails. A server with email set up only.
    pub email_service: Option<Arc<EmailService>>,
    /// The server's settings, which the Server Issues read.
    pub config: ServerConfig,
    pub deployment_type: DeploymentType,
    /// An OIDC provider is set up, so its callback uses the public URL.
    pub oidc_on: bool,
    /// The router's cache, which holds the latest release check's answer. Read on a self-hosted
    /// server only.
    pub app_cache: Arc<AppCache>,
}

impl IssueService {
    /// The org's facts. `entity` is the user the list is for, whose writable resources decide
    /// which Issues apply and whose readable sites count the unconfirmed rows. It is `None` for
    /// the sweep, which reads the whole org. A self-hosted server adds its license, release and
    /// settings, the same for a request and the sweep. A license-plan org on Scanopy Cloud gets
    /// its account's facts only.
    pub async fn gather(
        &self,
        org: &Organization,
        entity: Option<&AuthenticatedEntity>,
    ) -> Result<IssueContext> {
        let org_id = org.id;
        let now = crate::server::shared::clock::now();
        let mut billing = BillingFacts::of(org, self.deployment_type == DeploymentType::Cloud);
        // A Stripe call, so only when the card prompts would show, and only for a request, except
        // for a license-plan org, the only one a quote applies to, whose sweep needs it too.
        if (entity.is_some() || billing.license_plan)
            && billing.may_need_a_card()
            && let Some(billing_service) = &self.billing_service
        {
            billing.pending_quote = billing_service
                .has_open_quote(org)
                .await
                .inspect_err(|e| {
                    tracing::warn!(
                        organization_id = %org_id,
                        error = %e,
                        "Could not read whether the organization has a quote out"
                    )
                })
                .unwrap_or(false);
        }
        // A license-plan org on Scanopy Cloud runs its network on its own servers, which list the
        // rest of its Issues, so none of the network facts are read for it. What Cloud records of
        // those servers is read here, each with the status the Servers tab shows.
        if billing.account_only() {
            let servers = self.server_service.list(org_id).await?;
            let limits = org.license_instance_limits();
            let latest = semver::Version::parse(SERVER_VERSION).ok();
            let cloud_license = CloudLicenseFacts {
                servers: servers
                    .iter()
                    .map(|server| IssueServer {
                        id: server.id,
                        name: server.label(),
                        health: ServerHealth::of(server, &servers, limits, latest.as_ref(), now),
                        lockout_at: server
                            .base
                            .entitlement_expires_at
                            .or_else(|| org.license_lockout_at()),
                        created_at: server.created_at,
                    })
                    .collect(),
                install_server_step_done: org.install_server_step_done(),
                airgap_valid_through: org.airgap_key_expiring(now),
                bills_by_invoice: org.base.bills_by_invoice,
            };
            return Ok(IssueContext::account_only(billing, cloud_license, now));
        }
        // Held in memory and revalidated every 5 minutes, so the sweep reads what a request does.
        let license = match &self.license_service {
            Some(license_service) => Some(LicenseFacts {
                status: license_service.current_status().await,
                instances: license_service.instance_usage().await,
            }),
            None => None,
        };
        // The server's own settings and release, which Scanopy Cloud's users don't run, so Cloud
        // lists none of their Issues.
        let (server, available_upgrade) = if self.deployment_type.is_self_hosted() {
            let recorded = self.license_instance_service.server_facts().await?;
            let server = ServerFacts::read(ServerState {
                config: &self.config,
                recorded: &recorded,
                email_on: self.email_service.is_some(),
                oidc_on: self.oidc_on,
                now,
            });
            (
                Some(server),
                latest_release::available_upgrade(&self.app_cache).await,
            )
        } else {
            (None, None)
        };

        let sites: Vec<IssueSite> = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org_id))
            .await?
            .into_iter()
            .map(|s| IssueSite {
                id: s.id,
                name: s.base.name,
            })
            .collect();
        let site_ids: Vec<Uuid> = sites.iter().map(|s| s.id).collect();

        let policy = DaemonVersionPolicy::default();
        let mut daemon_rows = self
            .daemon_service
            .get_all(StorableFilter::<Daemon>::new_from_site_ids(&site_ids))
            .await?;
        daemon_rows.sort_by_key(|d| d.created_at);
        let daemon_hosts: Vec<DaemonHostRef> = daemon_rows
            .iter()
            .map(|d| DaemonHostRef {
                daemon_id: d.id,
                host_id: d.base.host_id,
                site_id: d.base.site_id,
            })
            .collect();
        let daemons: Vec<IssueDaemon> = daemon_rows
            .into_iter()
            .map(|d| IssueDaemon {
                id: d.id,
                health: DaemonHealth::of(
                    &d.base,
                    &policy.evaluate(d.base.version.as_ref()),
                    org.base.plan.is_demo(),
                ),
                name: d.base.name,
                site_id: d.base.site_id,
                version: d.base.version,
            })
            .collect();
        let daemon_ids: Vec<Uuid> = daemons.iter().map(|d| d.id).collect();
        let daemon_host_credentials = self.daemon_host_credentials(&org_id, &daemon_hosts).await?;

        // Re-checked against today's assignments, so a target saved since clears the Issue without
        // waiting for a scan. Only a credential a person added counts.
        let targetless_credentials = self
            .discovery_service
            .targetless_credentials(&org_id, None)
            .await?
            .into_iter()
            .filter(|c| c.base.source == EntitySource::Manual)
            .map(|c| TargetlessCredential {
                id: c.id,
                integration: c.base.credential_type.discriminant().integration(),
                name: c.base.name,
            })
            .collect();

        // What the latest full scans found with no credential, re-checked against today's
        // assignments so a credential saved since clears it.
        let (found, tried_at) = self
            .discovery_service
            .latest_integrations_without_credentials(&site_ids)
            .await?;
        let uncovered = self
            .credential_service
            .uncovered_integrations(found, &[], None, &tried_at)
            .await?;

        let run_warnings = self
            .discovery_service
            .latest_runs_per_daemon(&daemon_ids)
            .await?;
        let failed_scans = self
            .discovery_service
            .latest_failed_scans_per_daemon(&daemon_ids)
            .await?;

        let (host_sites, subnet_sites) = match entity {
            Some(e) => (
                e.site_ids_for(Resource::Host, Action::Read),
                e.site_ids_for(Resource::Subnet, Action::Read),
            ),
            None => (site_ids.clone(), site_ids.clone()),
        };
        let unconfirmed_hosts = self
            .host_service
            .unconfirmed_count_by_site(&host_sites)
            .await?;
        let unconfirmed_subnets = self
            .subnet_service
            .unconfirmed_count_by_site(&subnet_sites)
            .await?;

        let mut ctx = IssueContext {
            daemons,
            sites,
            targetless_credentials,
            uncovered_integrations: group_by_integration(uncovered),
            daemon_host_credentials,
            run_warnings,
            failed_scans,
            unconfirmed_hosts,
            unconfirmed_subnets,
            subject_names: Default::default(),
            install_daemon_recorded: org.has_setup(SetupItemDiscriminants::InstallDaemon),
            can_write: entity.map(|e| {
                Resource::iter()
                    .filter(|r| e.can(*r, Action::Write))
                    .collect::<BTreeSet<_>>()
            }),
            billing,
            license,
            available_upgrade,
            server,
            cloud_license: None,
            now,
        };
        ctx.subject_names = self.subject_names(&ctx, &org_id, &site_ids).await?;
        Ok(ctx)
    }

    /// The names of the hosts and credentials `ctx`'s Issues name ([`Issue::subject_refs`]).
    /// Read within the org and its sites, so a warning naming another org's entity names nothing.
    async fn subject_names(
        &self,
        ctx: &IssueContext,
        org_id: &Uuid,
        site_ids: &[Uuid],
    ) -> Result<SubjectNames> {
        let (mut host_ids, mut credential_ids) = (Vec::new(), Vec::new());
        for (entity, id, label) in IssueDiscriminants::iter()
            .flat_map(|t| t.items(ctx))
            .flat_map(|item| item.subject_refs())
        {
            match (entity, label) {
                (EntityDiscriminants::Host, None) => host_ids.push(id),
                (EntityDiscriminants::Credential, None) => credential_ids.push(id),
                _ => {}
            }
        }
        let mut names = SubjectNames::new();
        if !host_ids.is_empty() {
            let hosts = self
                .host_service
                .get_all(
                    StorableFilter::<Host>::new_from_site_ids(site_ids)
                        .entity_ids(&host_ids)
                        .live(),
                )
                .await?;
            for host in self.host_service.host_responses(hosts, None, false).await? {
                let name = host
                    .display_name
                    .unwrap_or_else(|| UNNAMED_HOST.to_string());
                names.insert(host.id, name);
            }
        }
        if !credential_ids.is_empty() {
            let credentials = self
                .credential_service
                .get_all(
                    StorableFilter::<Credential>::new_from_org_id(org_id)
                        .entity_ids(&credential_ids),
                )
                .await?;
            names.extend(credentials.into_iter().map(|c| (c.id, c.base.name)));
        }
        Ok(names)
    }

    /// Every type's Issues in declaration order.
    pub fn list(ctx: &IssueContext) -> Vec<IssueEntry> {
        IssueDiscriminants::iter()
            .flat_map(|t| t.items(ctx))
            .map(|item| IssueEntry::new(item, ctx.billing.cloud, &ctx.subject_names))
            .collect()
    }

    /// The Issues `entity` may read.
    pub async fn for_user(
        &self,
        org: &Organization,
        entity: &AuthenticatedEntity,
    ) -> Result<Vec<IssueEntry>> {
        let ctx = self.gather(org, Some(entity)).await?;
        Ok(Self::for_reader(Self::list(&ctx), entity))
    }

    /// `entries` cut to what `entity` may read.
    fn for_reader(entries: Vec<IssueEntry>, entity: &AuthenticatedEntity) -> Vec<IssueEntry> {
        entries
            .into_iter()
            .filter(|entry| entry.item.readable_by(entity))
            .collect()
    }
}

/// The Issues list, paged with [`computed_page`](crate::server::shared::handlers::list::computed_page):
/// priorities, categories and types sort in declaration order, and ties keep the order the list
/// gave.
pub struct IssueList;

impl ListRows for IssueList {
    type Item = IssueEntry;
    type Field = IssueOrderField;
    type Query = IssueFilterQuery;

    fn ordering(query: &IssueFilterQuery) -> ListOrdering<IssueOrderField> {
        ListOrdering {
            group_by: query.group_by,
            order_by: query.order_by,
            direction: query.order_direction,
            tag_group: Default::default(),
        }
    }

    fn computed(field: &IssueOrderField, entry: &IssueEntry) -> Option<Computed> {
        let rank =
            |position: Option<usize>| position.map(|rank| ComputedValue::Number(rank as f64));
        Some(match field {
            IssueOrderField::Priority => {
                let priority = entry.item.priority();
                Computed {
                    value: rank(IssuePriority::iter().position(|p| p == priority)),
                    group: Some(priority.id().to_string()),
                }
            }
            IssueOrderField::Category => {
                let category = entry.item.issue_category();
                Computed {
                    value: rank(IssueCategory::iter().position(|c| c == category)),
                    group: Some(category.id().to_string()),
                }
            }
            IssueOrderField::Type => {
                let issue_type = entry.item.discriminant();
                Computed {
                    value: rank(IssueDiscriminants::iter().position(|t| t == issue_type)),
                    group: Some(<&str>::from(issue_type).to_string()),
                }
            }
        })
    }

    /// An Issue about the whole organization passes every site filter.
    fn keep(query: &IssueFilterQuery, entry: &IssueEntry) -> bool {
        let on_sites = match &query.site_ids {
            Some(wanted) if !wanted.is_empty() => {
                entry.site_ids.is_empty() || entry.site_ids.iter().any(|id| wanted.contains(id))
            }
            _ => true,
        };
        let in_categories = match &query.categories {
            Some(wanted) if !wanted.is_empty() => wanted.contains(&entry.item.issue_category()),
            _ => true,
        };
        let of_priorities = match &query.priorities {
            Some(wanted) if !wanted.is_empty() => wanted.contains(&entry.item.priority()),
            _ => true,
        };
        let of_types = match &query.types {
            Some(wanted) if !wanted.is_empty() => wanted.contains(&entry.item.discriminant()),
            _ => true,
        };
        on_sites && in_categories && of_priorities && of_types
    }
}

/// A daemon and the host it runs on.
#[derive(PartialEq)]
struct DaemonHostRef {
    daemon_id: Uuid,
    host_id: Uuid,
    site_id: Uuid,
}

impl IssueService {
    /// The credentials assigned to a daemon's own host, by a host assignment or a pending
    /// daemon-host target, once per daemon host. Only a type that can also be assigned elsewhere
    /// counts: a Docker or Podman socket can only be on the daemon's host.
    async fn daemon_host_credentials(
        &self,
        org_id: &Uuid,
        daemons: &[DaemonHostRef],
    ) -> Result<Vec<DaemonHostCredential>> {
        if daemons.is_empty() {
            return Ok(Vec::new());
        }
        let host_ids: Vec<Uuid> = daemons.iter().map(|d| d.host_id).collect();
        let site_ids: Vec<Uuid> = daemons.iter().map(|d| d.site_id).collect();
        let mut assigned: Vec<(&DaemonHostRef, Uuid)> = Vec::new();
        for (host_id, assignments) in self
            .credential_service
            .get_credential_assignments_for_hosts(&host_ids)
            .await?
        {
            for daemon in daemons.iter().filter(|d| d.host_id == host_id) {
                assigned.extend(assignments.iter().map(|a| (daemon, a.credential_id)));
            }
        }
        for (daemon_id, credential_id) in self
            .discovery_service
            .pending_daemon_host_targets(&site_ids)
            .await?
        {
            if let Some(daemon) = daemons.iter().find(|d| d.daemon_id == daemon_id)
                && !assigned.contains(&(daemon, credential_id))
            {
                assigned.push((daemon, credential_id));
            }
        }
        // The assignments come from a map, whose order changes on every read.
        assigned.sort_by_cached_key(|(daemon, credential_id)| {
            (daemons.iter().position(|d| d == *daemon), *credential_id)
        });
        if assigned.is_empty() {
            return Ok(Vec::new());
        }

        let credentials: Vec<Credential> = self
            .credential_service
            .get_all(StorableFilter::<Credential>::new_from_org_id(org_id))
            .await?
            .into_iter()
            .filter(|c| assigned.iter().any(|(_, id)| *id == c.id))
            .filter(|c| {
                let targets = c.base.credential_type.targets();
                targets.contains(&Target::DaemonHost)
                    && (targets.contains(&Target::Hosts) || targets.contains(&Target::Site))
            })
            .collect();
        if credentials.is_empty() {
            return Ok(Vec::new());
        }

        let services: Vec<Service> = self
            .service_service
            .get_all(StorableFilter::<Service>::new_from_site_ids(&site_ids).live())
            .await?;
        let mut addresses: HashMap<Uuid, Vec<IpAddr>> = HashMap::new();
        let mut found = Vec::new();
        for (daemon, credential_id) in assigned {
            let Some(credential) = credentials.iter().find(|c| c.id == credential_id) else {
                continue;
            };
            let integration = credential.base.credential_type.discriminant().integration();
            let daemon_addresses = match addresses.get(&daemon.host_id) {
                Some(known) => known.clone(),
                None => {
                    let read: Vec<IpAddr> = self
                        .host_service
                        .get_ip_addresses_for_host(&daemon.host_id)
                        .await?
                        .iter()
                        .map(|a| a.base.ip_address)
                        .collect();
                    addresses.insert(daemon.host_id, read.clone());
                    read
                }
            };
            let mut other_host_ids: Vec<Uuid> = Vec::new();
            if integration.credential_free_detection() == CredentialFreeDetection::Probe {
                for service in services.iter().filter(|s| {
                    s.base.site_id == daemon.site_id
                        && s.base.host_id != daemon.host_id
                        && CredentialIntegration::for_service(&*s.base.service_definition)
                            == Some(integration)
                }) {
                    if !other_host_ids.contains(&service.base.host_id) {
                        other_host_ids.push(service.base.host_id);
                    }
                }
            }
            found.push(DaemonHostCredential {
                id: credential.id,
                name: credential.base.name.clone(),
                integration,
                daemon_id: daemon.daemon_id,
                daemon_host_id: daemon.host_id,
                site_id: daemon.site_id,
                addresses: daemon_addresses,
                other_host_ids,
            });
        }
        Ok(found)
    }
}

/// One entry per integration, naming every host it was found on, most hosts first.
fn group_by_integration(found: Vec<FoundIntegration>) -> Vec<UncoveredIntegration> {
    let mut grouped: Vec<UncoveredIntegration> = Vec::new();
    for f in found {
        match grouped.iter_mut().find(|g| g.integration == f.integration) {
            Some(g) => {
                g.host_ids.push(f.host_id);
                if !g.site_ids.contains(&f.site_id) {
                    g.site_ids.push(f.site_id);
                }
            }
            None => grouped.push(UncoveredIntegration {
                integration: f.integration,
                host_ids: vec![f.host_id],
                site_ids: vec![f.site_id],
            }),
        }
    }
    grouped.sort_by(|a, b| b.host_ids.len().cmp(&a.host_ids.len()));
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        credentials::r#impl::types::CredentialIntegration,
        daemons::r#impl::api::DaemonHealth,
        issues::types::Issue,
        shared::{
            handlers::{list::computed_page, query::OrderDirection},
            types::api::PaginatedApiResponse,
        },
        users::r#impl::permissions::UserOrgPermissions,
    };
    use email_address::EmailAddress;

    /// GH #902: SNMP and Docker found on the same host are two Issues, and the Issues list and
    /// the sweep tell them apart by key.
    #[test]
    fn integrations_found_on_one_host_have_distinct_keys() {
        let (host_id, site_id) = (Uuid::new_v4(), Uuid::new_v4());
        let found = |integration| FoundIntegration {
            host_id,
            site_id,
            integration,
        };
        let keys: Vec<_> = group_by_integration(vec![
            found(CredentialIntegration::Snmp),
            found(CredentialIntegration::Docker),
        ])
        .into_iter()
        .map(|u| {
            Issue::UncoveredIntegration {
                integration: u.integration,
                host_ids: u.host_ids,
                site_ids: u.site_ids,
            }
            .key()
        })
        .collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
    }

    fn member_on(site_ids: &[Uuid]) -> AuthenticatedEntity {
        user_on(UserOrgPermissions::Member, site_ids)
    }

    fn user_on(role: UserOrgPermissions, site_ids: &[Uuid]) -> AuthenticatedEntity {
        AuthenticatedEntity::User {
            user_id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            permissions: role,
            access: crate::tests::access_on(role, site_ids),
            email: EmailAddress::new_unchecked("member@example.test"),
            email_verified: true,
            terms_accepted_at: None,
        }
    }

    fn entry(item: Issue) -> IssueEntry {
        IssueEntry::new(item, true, &SubjectNames::new())
    }

    fn daemon_issue(site_id: Uuid, health: DaemonHealth) -> Issue {
        Issue::DaemonHealth {
            daemon_id: Uuid::new_v4(),
            name: "edge-01".to_string(),
            site_id,
            health,
            sunset: None,
        }
    }

    fn outdated_daemon(site_id: Uuid) -> Issue {
        daemon_issue(site_id, DaemonHealth::Outdated)
    }

    fn unconfirmed_hosts(site_id: Uuid) -> Issue {
        Issue::UnconfirmedHosts { site_id, count: 3 }
    }

    fn targetless_credential() -> Issue {
        Issue::TargetlessCredential {
            credential_id: Uuid::new_v4(),
            name: "Warehouse switches".to_string(),
            integration: CredentialIntegration::Snmp,
        }
    }

    fn site_without_daemon(site_id: Uuid) -> Issue {
        Issue::SiteWithoutDaemon {
            site_id,
            name: "Branch".to_string(),
        }
    }

    fn page(
        issues: &[Issue],
        site_ids: Option<Vec<Uuid>>,
        limit: u32,
        offset: u32,
    ) -> PaginatedApiResponse<IssueEntry> {
        page_for(
            issues,
            IssueFilterQuery {
                site_ids,
                group_by: Some(IssueOrderField::Category),
                limit: Some(limit),
                offset: Some(offset),
                ..Default::default()
            },
        )
    }

    fn page_for(issues: &[Issue], query: IssueFilterQuery) -> PaginatedApiResponse<IssueEntry> {
        let entries = issues.iter().cloned().map(entry).collect();
        computed_page::<IssueList>(entries, &query, query.pagination())
    }

    /// Sorting by type descending puts later-declared types first; a category filter drops
    /// every other category.
    #[test]
    fn issues_sort_by_type_and_filter_by_category() {
        let site = Uuid::new_v4();
        let issues = [
            outdated_daemon(site),
            unconfirmed_hosts(site),
            outdated_daemon(site),
        ];
        let sorted: Vec<IssueDiscriminants> = page_for(
            &issues,
            IssueFilterQuery {
                order_by: Some(IssueOrderField::Type),
                order_direction: Some(OrderDirection::Desc),
                ..Default::default()
            },
        )
        .data
        .iter()
        .map(|e| e.item.discriminant())
        .collect();
        assert_eq!(
            sorted,
            [
                IssueDiscriminants::UnconfirmedHosts,
                IssueDiscriminants::DaemonHealth,
                IssueDiscriminants::DaemonHealth,
            ]
        );

        let review = page_for(
            &issues,
            IssueFilterQuery {
                categories: Some(vec![IssueCategory::Review]),
                ..Default::default()
            },
        );
        assert_eq!(review.meta.pagination.total_count, 1);
        assert!(review.meta.pagination.group_counts.is_none());
    }

    /// Grouped by priority, Critical comes first and Improvement last whatever order the list gave,
    /// a daemon's row sits in its health's group, and category order holds inside each group.
    #[test]
    fn grouping_by_priority_puts_broken_first_with_category_order_inside() {
        let site = Uuid::new_v4();
        let issues = [
            unconfirmed_hosts(site),
            outdated_daemon(site),
            site_without_daemon(site),
            targetless_credential(),
            daemon_issue(site, DaemonHealth::Unreachable),
        ];
        let listed = page_for(
            &issues,
            IssueFilterQuery {
                group_by: Some(IssueOrderField::Priority),
                order_by: Some(IssueOrderField::Category),
                ..Default::default()
            },
        );
        let rows: Vec<(IssuePriority, IssueCategory)> = listed
            .data
            .iter()
            .map(|e| (e.item.priority(), e.item.issue_category()))
            .collect();
        assert_eq!(
            rows,
            [
                (IssuePriority::Critical, IssueCategory::Daemons),
                (IssuePriority::Degraded, IssueCategory::Daemons),
                (IssuePriority::Improvement, IssueCategory::Daemons),
                (IssuePriority::Improvement, IssueCategory::Credentials),
                (IssuePriority::Improvement, IssueCategory::Review),
            ]
        );
        let groups: Vec<(Option<String>, u64)> = listed
            .meta
            .pagination
            .group_counts
            .expect("grouped")
            .into_iter()
            .map(|g| (g.value, g.count))
            .collect();
        assert_eq!(
            groups,
            [
                (Some(IssuePriority::Critical.id().to_string()), 1),
                (Some(IssuePriority::Degraded.id().to_string()), 1),
                (Some(IssuePriority::Improvement.id().to_string()), 3),
            ]
        );

        let broken = page_for(
            &issues,
            IssueFilterQuery {
                priorities: Some(vec![IssuePriority::Critical]),
                ..Default::default()
            },
        );
        assert_eq!(broken.meta.pagination.total_count, 1);
    }

    /// Groups come out in category order, whatever order the list gave, and a group a page cuts
    /// still reports its full count.
    #[test]
    fn a_page_groups_by_category_and_counts_whole_groups() {
        let site = Uuid::new_v4();
        let issues = [
            unconfirmed_hosts(site),
            outdated_daemon(site),
            outdated_daemon(site),
            outdated_daemon(site),
        ];
        let first = page(&issues, None, 2, 0);
        let categories: Vec<IssueCategory> =
            first.data.iter().map(|e| e.item.issue_category()).collect();
        assert_eq!(categories, [IssueCategory::Daemons; 2]);
        let counts = first.meta.pagination.group_counts.expect("grouped");
        let counts: Vec<(Option<String>, u64)> =
            counts.into_iter().map(|g| (g.value, g.count)).collect();
        assert_eq!(
            counts,
            [
                (Some(IssueCategory::Daemons.id().to_string()), 3),
                (Some(IssueCategory::Review.id().to_string()), 1),
            ]
        );
        assert_eq!(first.meta.pagination.total_count, 4);

        let second = page(&issues, None, 2, 2);
        let categories: Vec<IssueCategory> = second
            .data
            .iter()
            .map(|e| e.item.issue_category())
            .collect();
        assert_eq!(categories, [IssueCategory::Daemons, IssueCategory::Review]);
    }

    /// Narrowing to a site keeps that site's Issues, its unconfirmed rows among them, and the
    /// ones about the whole org.
    #[test]
    fn a_site_filter_keeps_that_sites_and_org_wide_issues() {
        let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
        let issues = [
            outdated_daemon(mine),
            outdated_daemon(other),
            unconfirmed_hosts(mine),
            unconfirmed_hosts(other),
            targetless_credential(),
        ];
        let kept: Vec<(IssueDiscriminants, Vec<Uuid>)> = page(&issues, Some(vec![mine]), 50, 0)
            .data
            .into_iter()
            .map(|e| (e.item.discriminant(), e.site_ids))
            .collect();
        assert_eq!(
            kept,
            [
                (IssueDiscriminants::DaemonHealth, vec![mine]),
                (IssueDiscriminants::TargetlessCredential, vec![]),
                (IssueDiscriminants::UnconfirmedHosts, vec![mine]),
            ]
        );
        assert_eq!(page(&issues, Some(vec![]), 50, 0).data.len(), 5);
    }

    /// A failed scan shows only to a member who reads scans on its daemon's site.
    #[test]
    fn a_failed_scan_shows_only_on_the_readers_sites() {
        let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
        let failed = |site_id| Issue::FailedScans {
            daemon_id: Uuid::new_v4(),
            daemon_name: "edge-01".to_string(),
            site_id,
            reason: crate::daemon::discovery::types::base::DiscoveryTerminalReason::SessionSilent,
            scans: Vec::new(),
        };
        let shown: Vec<Vec<Uuid>> = IssueService::for_reader(
            vec![entry(failed(mine)), entry(failed(other))],
            &member_on(&[mine]),
        )
        .into_iter()
        .map(|e| e.site_ids)
        .collect();
        assert_eq!(shown, [vec![mine]]);
    }

    /// The summary counts each priority, names the most urgent one open, and lists each Issue
    /// with the entities it names.
    #[test]
    fn the_summary_counts_by_priority_and_names_the_top_one() {
        let site = Uuid::new_v4();
        let entries: Vec<IssueEntry> = [
            unconfirmed_hosts(site),
            daemon_issue(site, DaemonHealth::Standby),
            daemon_issue(site, DaemonHealth::Deprecated),
        ]
        .map(entry)
        .to_vec();
        let summary = super::super::types::IssueSummary::of(&entries);
        assert_eq!(summary.count, 3);
        assert_eq!(summary.top_priority, Some(IssuePriority::Degraded));
        let counts: Vec<(IssuePriority, u64)> = summary
            .counts_by_priority
            .iter()
            .map(|c| (c.priority, c.count))
            .collect();
        assert_eq!(
            counts,
            [
                (IssuePriority::Critical, 0),
                (IssuePriority::Security, 0),
                (IssuePriority::Degraded, 1),
                (IssuePriority::Deadline, 1),
                (IssuePriority::Improvement, 1),
            ]
        );
        assert_eq!(summary.site_ids, [site]);
        // Unconfirmed hosts carry their own badge; a daemon is fixed on its own row.
        assert!(summary.open[0].fix_entity_ids.is_empty());
        assert_eq!(summary.open[1].fix_entity_ids.len(), 1);
        assert!(
            super::super::types::IssueSummary::of(&[])
                .top_priority
                .is_none()
        );
    }

    /// Billing, license and server Issues show to the org's owner, who manages billing, the
    /// license and the server, and to no one else, and the owner's summary counts them.
    #[test]
    fn account_and_server_issues_show_only_to_the_owner() {
        let site = Uuid::new_v4();
        let entries = vec![
            entry(Issue::BillingPastDue {}),
            entry(Issue::LicenseInstanceLimit {
                active: 3,
                limit: 2,
            }),
            entry(Issue::DefaultDatabasePassword {}),
            entry(unconfirmed_hosts(site)),
        ];
        let types = |role| -> Vec<IssueDiscriminants> {
            IssueService::for_reader(entries.clone(), &user_on(role, &[site]))
                .iter()
                .map(|e| e.item.discriminant())
                .collect()
        };
        assert_eq!(
            types(UserOrgPermissions::Owner),
            [
                IssueDiscriminants::BillingPastDue,
                IssueDiscriminants::LicenseInstanceLimit,
                IssueDiscriminants::DefaultDatabasePassword,
                IssueDiscriminants::UnconfirmedHosts,
            ]
        );
        for role in [UserOrgPermissions::Admin, UserOrgPermissions::Member] {
            assert_eq!(types(role), [IssueDiscriminants::UnconfirmedHosts]);
        }

        let owner = IssueService::for_reader(entries, &user_on(UserOrgPermissions::Owner, &[site]));
        let summary = super::super::types::IssueSummary::of(&owner);
        assert_eq!(summary.count, 4);
        assert_eq!(summary.top_priority, Some(IssuePriority::Critical));
        // Org-wide, so they add no site and mark no entity.
        assert_eq!(summary.site_ids, [site]);
        assert!(
            summary.open[..3]
                .iter()
                .all(|o| o.fix_entity_ids.is_empty())
        );
    }

    /// A chip goes on the entity whose page holds the fix: a failed scan marks its scans and not
    /// its daemon, a site without a daemon marks the site, and unconfirmed hosts, which carry their
    /// own badge, and a scan warning about no credential mark nothing.
    #[test]
    fn chips_mark_only_the_entities_a_fix_happens_on() {
        let site = Uuid::new_v4();
        let (daemon_id, scan_id) = (Uuid::new_v4(), Uuid::new_v4());
        let failed = Issue::FailedScans {
            daemon_id,
            daemon_name: "edge-01".to_string(),
            site_id: site,
            reason: crate::daemon::discovery::types::base::DiscoveryTerminalReason::DaemonReportedFailure,
            scans: vec![super::super::types::FailedScan {
                scan_id,
                name: "Office LAN".to_string(),
                run_id: Uuid::new_v4(),
                error: None,
                next_run_full: false,
            }],
        };
        assert_eq!(failed.fix_entity_ids(), [scan_id]);
        let warnings = Issue::RunWarnings {
            daemon_id,
            daemon_name: "edge-01".to_string(),
            site_id: site,
            discovery_id: Uuid::new_v4(),
            scan_ids: vec![scan_id],
            code: crate::daemon::discovery::types::warnings::DiscoveryWarningCode::ScanTimeLimit,
            warnings: Vec::new(),
        };
        assert!(warnings.fix_entity_ids().is_empty());
        assert_eq!(site_without_daemon(site).fix_entity_ids(), [site]);
        assert!(unconfirmed_hosts(site).fix_entity_ids().is_empty());
        let uncovered = Issue::UncoveredIntegration {
            integration: CredentialIntegration::Snmp,
            host_ids: vec![Uuid::new_v4()],
            site_ids: vec![site],
        };
        assert!(uncovered.fix_entity_ids().is_empty());
    }
}

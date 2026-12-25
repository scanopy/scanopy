//! Daemon service for managing daemon lifecycle, processing, and polling.
//!
//! This service consolidates:
//! - CRUD operations for daemons
//! - Processing logic for daemon data (formerly in processor.rs)
//! - Polling loop for ServerPoll mode (formerly in poller.rs)
//! - HTTP client for daemon communication
use crate::server::shared::events::types::{DeletionReason, UpdateReason};

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Error, Result};
use async_trait::async_trait;
use backon::{ExponentialBuilder, Retryable};
use chrono::{DateTime, Utc};
use futures::future::join_all;
use futures::stream::{self, StreamExt};
use secrecy::{ExposeSecret, SecretString};
use semver::Version;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::daemon::runtime::state::{
    BufferedEntities, CreatedEntitiesPayload, DaemonStatus, DiscoveryPollResponse,
};
use crate::daemon::runtime::types::InitializeDaemonRequest;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::types::base::{LimitSource, LimitType};
use crate::server::credentials::r#impl::mapping::IntegrationTarget;
use crate::server::credentials::service::CredentialService;
use crate::server::daemon_api_keys::r#impl::base::{DaemonApiKey, DaemonApiKeyBase};
use crate::server::daemon_api_keys::service::DaemonApiKeyService;
use crate::server::daemons::r#impl::api::{
    DaemonDiscoveryRequest, DaemonHealth, DaemonRegistrationRequest, DaemonRegistrationResponse,
    DiscoveryUpdatePayload, FirstContactRequest, InactiveDaemon, LegacyCapabilities,
    ProvisionDaemonRequest, ProvisionEligibility, ServerCapabilities,
};
use crate::server::daemons::r#impl::base::{
    Daemon, DaemonBase, DaemonMode, DaemonOs, ReportedOsOutcome,
};
use crate::server::daemons::r#impl::interfaced_subnets::DaemonInterfacedSubnet;
use crate::server::daemons::r#impl::version::{
    DaemonVersionPolicy, pre_interface_to_ip_address_rename, supports_server_provisioned_identity,
    supports_unified_discovery,
};
use crate::server::discovery::r#impl::base::{Discovery, DiscoveryBase};
use crate::server::discovery::r#impl::scan_settings::ScanSettings;
use crate::server::discovery::r#impl::types::{DiscoveryType, HostNamingFallback, RunType};
use crate::server::discovery::service::DiscoveryService;
use crate::server::hosts::r#impl::base::{Host, HostBase};
use crate::server::hosts::r#impl::name::HostName;
use crate::server::hosts::r#impl::name::HostNameSources;
use crate::server::hosts::service::{HostLimitContext, HostService};
use crate::server::organizations::service::OrganizationService;
use crate::server::setup::types::{SetupCompletion, SetupItemDiscriminants, SetupOperation};
use crate::server::shared::api_key_common::{
    ApiKeyType, generate_api_key_for_storage, hash_api_key,
};
use crate::server::shared::entities::ChangeTriggersTopologyStaleness;
use crate::server::shared::events::bus::EventBus;
use crate::server::shared::events::traits::{EntityEventFlags, EntityScope, Event, OrgScope};
use crate::server::shared::events::types::{BillingOperation, EntityOperation};
use crate::server::shared::legacy::rewrite_response_for_legacy_daemon;
use crate::server::shared::services::traits::{CrudService, EventBusService};
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::generic::GenericPostgresStorage;
use crate::server::shared::storage::traits::{Entity, Storable, Storage};
use crate::server::shared::trusted_ca::TrustedCaBundle;
use crate::server::shared::types::api::{ApiError, ApiResponse};
use crate::server::shared::types::entities::EntitySource;
use crate::server::sites::r#impl::Site;
use crate::server::sites::service::SiteService;
use crate::server::subnets::r#impl::base::Subnet;
use crate::server::subnets::service::SubnetService;
use crate::server::tags::entity_tags::EntityTagService;
use crate::server::users::service::UserService;
use crate::server::vlans::service::VlanService;

/// Weekly Sunday midnight cron schedule for default discovery jobs
pub(crate) const WEEKLY_SUNDAY_MIDNIGHT_CRON: &str = "0 0 0 * * 0";

/// Default polling interval in seconds
const DEFAULT_POLL_INTERVAL_SECS: u64 = 30;
/// How often a ServerPoll daemon is polled while its setup waits on its install.
const INSTALL_WATCH_POLL_SECS: u64 = 5;
/// How long a setup's request to watch an install keeps the short interval.
const INSTALL_WATCH_WINDOW: Duration = Duration::from_secs(10 * 60);

/// How long one request to a daemon may take.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(10);

/// Number of consecutive failures before marking daemon as unreachable
const UNREACHABLE_THRESHOLD: usize = 5;

/// Maximum number of concurrent daemon polls
const MAX_CONCURRENT_POLLS: usize = 10;

/// Number of days after a standby → active transition during which the
/// daily inactivity check skips the daemon. Matches the 30-day inactivity
/// window so the grace covers at least one full scheduled-discovery
/// cycle regardless of cadence.
pub const STANDBY_GRACE_PERIOD_DAYS: i64 = 30;

/// Returns true if a daemon with the given `standby_cleared_at` timestamp
/// is currently within its post-reactivation grace window. Pulled out as
/// a free function so it can be unit-tested without standing up a
/// `DaemonService`.
pub(crate) fn is_within_standby_grace(
    standby_cleared_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    standby_cleared_at.is_some_and(|t| t > now - chrono::Duration::days(STANDBY_GRACE_PERIOD_DAYS))
}

/// What stops an organization adding another daemon once it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonLimit {
    /// The org is on Free, which runs one daemon.
    PlanRequired,
    /// No owner has verified their email.
    EmailVerification,
}

/// Every [`DaemonLimit`] that applies to an organization at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DaemonLimits {
    pub plan_required: bool,
    pub email_verification_required: bool,
}

impl DaemonLimits {
    /// A new daemon is refused.
    pub fn refused(&self) -> bool {
        self.plan_required || self.email_verification_required
    }
}

pub struct DaemonService {
    // Storage and core dependencies
    daemon_storage: Arc<GenericPostgresStorage<Daemon>>,
    interfaced_subnet_storage: Arc<GenericPostgresStorage<DaemonInterfacedSubnet>>,
    client: reqwest::Client,
    event_bus: Arc<EventBus>,
    entity_tag_service: Arc<EntityTagService>,

    // Direct dependencies (passed to constructor)
    pub(super) discovery_service: Arc<DiscoveryService>,
    credential_service: Arc<CredentialService>,
    subnet_service: Arc<SubnetService>,
    vlan_service: Arc<VlanService>,
    site_service: Arc<SiteService>,
    organization_service: Arc<OrganizationService>,
    user_service: Arc<UserService>,
    daemon_api_key_service: Arc<DaemonApiKeyService>,

    // Lazy dependency (set after construction to break circular dependency)
    // HostService uses DaemonService, and DaemonService uses HostService
    host_service: std::sync::OnceLock<Arc<HostService>>,

    // Polling state
    poll_semaphore: Arc<Semaphore>,

    // Deployment mode — gates the cloud-only SSRF guard on outbound daemon URLs.
    deployment_type: crate::server::config::DeploymentType,
    // Which daemon addresses the poller may call.
    daemon_urls: crate::server::daemons::ssrf::DaemonUrlPolicy,

    // Whether the server can send email; lifts the unverified-org daemon limit when it can't.
    has_email_service: bool,

    /// Per daemon, the interface fingerprint its interfaced subnets were last classified from.
    /// See `interface_refresh`.
    classified_interfaces: tokio::sync::RwLock<std::collections::HashMap<Uuid, String>>,
    /// The hash of the API key each ServerPoll daemon had when it last got its first contact.
    /// See `first_contact_or_status`.
    first_contact_keys: tokio::sync::RwLock<std::collections::HashMap<Uuid, String>>,
    /// Never-connected ServerPoll daemons a setup is waiting on, polled every
    /// [`INSTALL_WATCH_POLL_SECS`] until the time each maps to. Held in memory: a restart drops it,
    /// and the setup asks again.
    install_watch: tokio::sync::RwLock<std::collections::HashMap<Uuid, tokio::time::Instant>>,
    // Check-ins that changed a daemon's version or health, for the live-update stream.
    live_update_tx:
        tokio::sync::broadcast::Sender<crate::server::live_updates::types::LiveDaemonUpdate>,
}

impl EventBusService<Daemon> for DaemonService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, entity: &Daemon) -> Option<Uuid> {
        Some(entity.base.site_id)
    }

    fn get_organization_id(&self, _entity: &Daemon) -> Option<Uuid> {
        None
    }
}

#[async_trait]
impl CrudService<Daemon> for DaemonService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<Daemon>> {
        &self.daemon_storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        Some(&self.entity_tag_service)
    }

    async fn delete(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<(), anyhow::Error> {
        // Clean up in-memory discovery session state (queued/pending/terminal)
        // to prevent stale references after deletion.
        self.discovery_service.clear_sessions_for_daemon(id).await;

        // Delegate to the default CrudService delete implementation
        let entity = self
            .get_by_id(id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("{} with id {} not found", Daemon::table_name(), id))?;

        self.storage().delete(id).await?;

        let trigger_stale = entity.triggers_staleness(None);

        if let Some(entity_tag_service) = self.entity_tag_service() {
            entity_tag_service
                .remove_all_for_entity(entity.id(), <Daemon as Entity>::ENTITY_TYPE)
                .await?;
        }

        if let Some(scope) = EntityScope::from_ids(
            *id,
            entity.clone().into(),
            self.get_site_id(&entity),
            self.get_organization_id(&entity),
        ) {
            self.event_bus()
                .publish(
                    Event::new(scope, EntityOperation::Deleted { reason }, authentication)
                        .with_flags(EntityEventFlags {
                            trigger_stale,
                            ..Default::default()
                        }),
                )
                .await;
        }

        Ok(())
    }
}

mod http;
mod install_report;
mod interface_refresh;
pub(crate) use http::DaemonHttpError;
mod lifecycle;
mod monitoring;
mod polling;
mod processing;
mod provisioning;
mod report_scope;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grace_window_none_is_not_within_grace() {
        let now = crate::server::shared::clock::now();
        assert!(!is_within_standby_grace(None, now));
    }

    #[test]
    fn grace_window_recent_clear_is_within_grace() {
        let now = crate::server::shared::clock::now();
        let one_hour_ago = now - chrono::Duration::hours(1);
        assert!(is_within_standby_grace(Some(one_hour_ago), now));
    }

    #[test]
    fn grace_window_just_inside_boundary_is_within_grace() {
        let now = crate::server::shared::clock::now();
        let just_inside =
            now - chrono::Duration::days(STANDBY_GRACE_PERIOD_DAYS) + chrono::Duration::hours(1);
        assert!(is_within_standby_grace(Some(just_inside), now));
    }

    #[test]
    fn grace_window_at_exact_boundary_is_expired() {
        let now = crate::server::shared::clock::now();
        let exactly_at_boundary = now - chrono::Duration::days(STANDBY_GRACE_PERIOD_DAYS);
        // strict `>`, not `>=`
        assert!(!is_within_standby_grace(Some(exactly_at_boundary), now));
    }

    #[test]
    fn grace_window_past_boundary_is_expired() {
        let now = crate::server::shared::clock::now();
        let past_boundary = now - chrono::Duration::days(STANDBY_GRACE_PERIOD_DAYS + 1);
        assert!(!is_within_standby_grace(Some(past_boundary), now));
    }
}

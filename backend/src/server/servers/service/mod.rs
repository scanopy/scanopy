//! Scanopy Cloud's record of each licensed server: its check-ins, its slot on the key, and the
//! rows the setup form creates before a server first checks in.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use semver::Version;
use uuid::Uuid;

use crate::server::license::online::InstanceUsage;
use crate::server::servers::r#impl::base::{Server, ServerBase, ServerKeyType};
use crate::server::servers::r#impl::slots::{InstanceLimits, is_refused, usage};
use crate::server::shared::events::bus::EventBus;
use crate::server::shared::services::traits::{CrudService, EventBusService};
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::generic::GenericPostgresStorage;
use crate::server::shared::storage::lock::{DEFAULT_LOCK_TIMEOUT, LockKey};
use crate::server::shared::storage::traits::{Storable, Storage};
use crate::server::tags::entity_tags::EntityTagService;

#[cfg(test)]
mod tests;

/// One entitlement check-in, as the cloud saw it.
#[derive(Debug, Clone)]
pub struct CheckIn {
    pub organization_id: Uuid,
    pub instance_id: Option<Uuid>,
    pub server_version: Option<Version>,
    pub ip: Option<IpAddr>,
    /// `None` from servers older than `SCANOPY_NON_PRODUCTION`; they count
    /// as production.
    pub non_production: Option<bool>,
    pub at: DateTime<Utc>,
    /// When the entitlement this check-in is answered with runs out, unless it is refused.
    pub entitlement_expires_at: Option<DateTime<Utc>>,
}

/// What a recorded check-in found: the organization's instance counts, and
/// whether the instance that checked in is refused for being past its
/// class's limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedCheckIn {
    pub usage: InstanceUsage,
    pub refused: bool,
}

pub struct ServerService {
    storage: Arc<GenericPostgresStorage<Server>>,
    event_bus: Arc<EventBus>,
}

impl EventBusService<Server> for ServerService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, _entity: &Server) -> Option<Uuid> {
        None
    }

    fn get_organization_id(&self, entity: &Server) -> Option<Uuid> {
        Some(entity.base.organization_id)
    }
}

impl CrudService<Server> for ServerService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<Server>> {
        &self.storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        None
    }
}

impl ServerService {
    pub fn new(storage: Arc<GenericPostgresStorage<Server>>, event_bus: Arc<EventBus>) -> Self {
        Self { storage, event_bus }
    }

    /// Record a check-in against the instance it came from, creating the row
    /// on its first check-in, and return the organization's instance counts
    /// against `limits` and whether this instance holds a slot in its class.
    /// Check-ins with no instance id share one row, and the first check-in
    /// that sends an id takes that row over, so upgrading an old server keeps
    /// its slot.
    pub async fn record_check_in(
        &self,
        check_in: CheckIn,
        limits: InstanceLimits,
    ) -> Result<RecordedCheckIn> {
        let guard = self
            .storage
            .session_lock(
                LockKey::LicenseInstances {
                    organization_id: check_in.organization_id,
                },
                DEFAULT_LOCK_TIMEOUT,
            )
            .await?;
        let result = self.record_check_in_locked(check_in, limits).await;
        guard.release().await?;
        result
    }

    async fn record_check_in_locked(
        &self,
        check_in: CheckIn,
        limits: InstanceLimits,
    ) -> Result<RecordedCheckIn> {
        let mut instances = self.list(check_in.organization_id).await?;
        let server_version = check_in.server_version.map(|v| v.to_string());
        let non_production = check_in.non_production;

        // Offline-key servers never check in, so a check-in only ever matches an online one. A row the
        // setup form created holds the id Scanopy Cloud minted for the install, so the first check-in
        // finds it here and turns it into a checked-in server.
        let online = |i: &Server| i.base.key_type == ServerKeyType::Online;
        let matching = instances
            .iter()
            .position(|i| online(i) && i.base.instance_id == check_in.instance_id)
            .or_else(|| {
                check_in.instance_id.and_then(|_| {
                    instances
                        .iter()
                        .position(|i| online(i) && i.base.instance_id.is_none())
                })
            });
        let index = match matching {
            Some(index) => {
                let instance = &mut instances[index];
                // Back after a silence, or moved to the other class: join the
                // end of the queue rather than reclaim a slot held meanwhile.
                if !instance.is_active_at(check_in.at)
                    || instance.is_non_production() != non_production.unwrap_or(false)
                {
                    instance.base.active_since = Some(check_in.at);
                }
                instance.base.first_seen_at = instance.base.first_seen_at.or(Some(check_in.at));
                instance.base.non_production = non_production;
                instance.base.instance_id = check_in.instance_id;
                instance.base.last_seen_at = Some(check_in.at);
                instance.base.last_seen_ip = check_in.ip.or(instance.base.last_seen_ip);
                instance.base.server_version =
                    server_version.or(instance.base.server_version.take());
                instance.base.entitlement_expires_at = check_in.entitlement_expires_at;
                self.storage.update(instance).await?;
                index
            }
            None => {
                let created = self
                    .storage
                    .create(&Server::new(ServerBase {
                        organization_id: check_in.organization_id,
                        key_type: ServerKeyType::Online,
                        instance_id: check_in.instance_id,
                        server_version,
                        last_seen_ip: check_in.ip,
                        non_production,
                        first_seen_at: Some(check_in.at),
                        last_seen_at: Some(check_in.at),
                        active_since: Some(check_in.at),
                        entitlement_expires_at: check_in.entitlement_expires_at,
                        ..Default::default()
                    }))
                    .await?;
                instances.push(created);
                instances.len() - 1
            }
        };

        // A refused server gets no entitlement, and drops the one it held.
        let refused = is_refused(&instances, &instances[index], limits, check_in.at);
        if refused && instances[index].base.entitlement_expires_at.is_some() {
            instances[index].base.entitlement_expires_at = None;
            self.storage.update(&mut instances[index]).await?;
        }

        Ok(RecordedCheckIn {
            usage: usage(&instances, limits, check_in.at),
            refused,
        })
    }

    /// Every instance that has checked in with the organization's key, most
    /// recent first.
    pub async fn list(&self, organization_id: Uuid) -> Result<Vec<Server>> {
        let mut instances = self
            .storage
            .get_all(StorableFilter::new_from_org_id(&organization_id))
            .await?;
        instances.sort_by_key(|i| std::cmp::Reverse(i.base.last_seen_at));
        Ok(instances)
    }

    /// Delete every instance recorded for the organization's key. Returns how many went.
    pub async fn delete_all(&self, organization_id: Uuid) -> Result<usize> {
        self.storage
            .delete_by_filter(StorableFilter::new_from_org_id(&organization_id))
            .await
    }

    /// Delete one of the organization's instances, freeing its slot. Returns
    /// `false` when the organization has no instance with that id. A server
    /// that is still running is recorded again at its next check-in.
    pub async fn delete(&self, organization_id: Uuid, id: Uuid) -> Result<bool> {
        let deleted = self
            .storage
            .delete_by_filter(StorableFilter::new_from_org_id(&organization_id).entity_id(&id))
            .await?;
        Ok(deleted > 0)
    }
}

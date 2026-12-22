use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use moka::future::Cache;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use crate::server::{
    auth::{
        access::{Action, Resource},
        middleware::auth::AuthenticatedEntity,
    },
    daemon_api_keys::r#impl::base::DaemonApiKey,
    shared::{
        api_key_common::ApiKeyService,
        events::{
            bus::EventBus,
            types::{DeletionReason, UpdateReason},
        },
        services::traits::{CrudService, EventBusService},
        storage::{filter::StorableFilter, generic::GenericPostgresStorage, traits::Storage},
    },
    tags::entity_tags::EntityTagService,
};

/// The minimum a daemon request needs to authenticate + resolve its identity,
/// cached by hashed key so hot poll loops don't hit the DB every ~30s. Validity
/// (`is_enabled`/`expires_at`) is re-evaluated on each cache hit, not cached as a
/// verdict; a short TTL backstops mutations that don't explicitly evict.
#[derive(Clone)]
pub struct ResolvedDaemonKey {
    pub api_key_id: Uuid,
    pub site_id: Uuid,
    /// The daemon bound 1:1 to this key, or None for a legacy site-shared key.
    pub daemon_id: Option<Uuid>,
    pub is_enabled: bool,
    pub expires_at: Option<DateTime<Utc>>,
}

/// Short enough that an un-evicted disable/expiry propagates quickly, long enough
/// to absorb a fleet of 30s poll loops.
const RESOLUTION_CACHE_TTL: Duration = Duration::from_secs(10);

pub struct DaemonApiKeyService {
    storage: Arc<GenericPostgresStorage<DaemonApiKey>>,
    event_bus: Arc<EventBus>,
    entity_tag_service: Arc<EntityTagService>,
    /// hashed_key -> resolution. Populated on auth cache-miss, evicted on
    /// rotate/delete/update of the key.
    resolution_cache: Cache<String, ResolvedDaemonKey>,
}

impl EventBusService<DaemonApiKey> for DaemonApiKeyService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, entity: &DaemonApiKey) -> Option<Uuid> {
        Some(entity.base.site_id)
    }

    fn get_organization_id(&self, _entity: &DaemonApiKey) -> Option<Uuid> {
        None
    }
}

#[async_trait]
impl CrudService<DaemonApiKey> for DaemonApiKeyService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<DaemonApiKey>> {
        &self.storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        Some(&self.entity_tag_service)
    }

    async fn update(
        &self,
        entity: &mut DaemonApiKey,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<DaemonApiKey> {
        self.update_key(entity, authentication, reason).await
    }

    async fn update_in_tx(
        &self,
        entity: &mut DaemonApiKey,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<()> {
        self.update_key_in_tx(entity, tx).await.map(|_| ())
    }

    async fn delete(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<()> {
        let key = self.storage.get_by_id(id).await?;
        self.delete_base(id, authentication, reason).await?;
        if let Some(key) = key {
            self.forget_key(&key.base.key).await;
        }
        Ok(())
    }

    async fn delete_many(
        &self,
        ids: &[Uuid],
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<usize> {
        let keys = self
            .storage
            .get_all(StorableFilter::<DaemonApiKey>::new_from_entity_ids(ids))
            .await?;
        let deleted = self.delete_many_base(ids, authentication, reason).await?;
        for key in keys {
            self.forget_key(&key.base.key).await;
        }
        Ok(deleted)
    }
}

impl DaemonApiKeyService {
    pub fn new(
        storage: Arc<GenericPostgresStorage<DaemonApiKey>>,
        event_bus: Arc<EventBus>,
        entity_tag_service: Arc<EntityTagService>,
    ) -> Self {
        Self {
            storage,
            event_bus,
            entity_tag_service,
            resolution_cache: Cache::builder().time_to_live(RESOLUTION_CACHE_TTL).build(),
        }
    }

    /// Read a cached auth resolution for a hashed key, if present. The caller
    /// re-checks validity (`is_enabled`/`expires_at`) on the returned value.
    pub async fn cached_resolution(&self, hashed_key: &str) -> Option<ResolvedDaemonKey> {
        self.resolution_cache.get(hashed_key).await
    }

    /// Populate the resolution cache after a fresh DB load in the auth path.
    pub async fn cache_resolution(&self, hashed_key: &str, resolved: ResolvedDaemonKey) {
        self.resolution_cache
            .insert(hashed_key.to_string(), resolved)
            .await;
    }

    /// Evict a hashed key from the resolution cache. [`ApiKeyService::forget_key`] calls it after
    /// every change to a key but a use.
    pub async fn invalidate_resolution(&self, hashed_key: &str) {
        self.resolution_cache.invalidate(hashed_key).await;
    }

    /// Bind a new key to the daemon it was made for.
    pub async fn bind_to_daemon(
        &self,
        key_id: &Uuid,
        daemon_id: Uuid,
        authentication: AuthenticatedEntity,
    ) -> Result<DaemonApiKey> {
        self.change_key(
            key_id,
            authentication,
            UpdateReason::EntityKeyBound,
            |key| {
                key.base.daemon_id = Some(daemon_id);
                Ok(())
            },
        )
        .await
    }
}

#[async_trait]
impl ApiKeyService for DaemonApiKeyService {
    type Key = DaemonApiKey;

    async fn forget_key(&self, hashed_key: &str) {
        self.invalidate_resolution(hashed_key).await;
    }

    fn api_key_event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn validate_access(&self, key: &DaemonApiKey, entity: &AuthenticatedEntity) -> Result<()> {
        // User must have access to the site this key belongs to
        let site_ids = entity.site_ids_for(Resource::DaemonApiKey, Action::Write);
        if !site_ids.contains(&key.base.site_id) {
            return Err(anyhow!(
                "You don't have access to the site for this daemon API key"
            ));
        }
        Ok(())
    }
}

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use axum::http::Method;
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use strum::{IntoEnumIterator, IntoStaticStr};
use uuid::Uuid;

use std::fmt::Display;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    mcp::{catalog, setup_routes},
    shared::{
        entities::{ChangeTriggersTopologyStaleness, Entity as EntityEnum, EntityDiscriminants},
        events::{
            bus::EventBus,
            traits::{AuthScope, Event},
            types::{AuthOperation, UpdateReason},
        },
        services::traits::{CrudService, EventBusService},
        storage::{
            generic::GenericPostgresStorage,
            lock::{DEFAULT_LOCK_TIMEOUT, LockKey},
            traits::{Entity, Storable},
        },
        types::{
            Color, Icon,
            api::ApiError,
            metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
        },
    },
};

/// The type of API key, which sets its prefix and the routes it opens.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    IntoStaticStr,
    Serialize,
    Deserialize,
    Default,
    strum::EnumIter,
    strum::EnumString,
    strum::VariantNames,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyType {
    /// Authenticates one daemon. Stored in `api_keys`.
    Daemon,
    /// Acts as a person on the REST API. Stored in `user_api_keys`.
    #[default]
    User,
    /// Acts as a person through the MCP server. Stored in `user_api_keys`.
    Mcp,
}

/// Where the MCP server is mounted.
pub const MCP_PATH: &str = "/mcp";

impl ApiKeyType {
    /// Get the prefix for this key type
    pub fn prefix(&self) -> &'static str {
        match self {
            ApiKeyType::Daemon => "scp_d_",
            ApiKeyType::User => "scp_u_",
            ApiKeyType::Mcp => "scp_m_",
        }
    }

    /// Whether a key of this type may call `path`. The one declaration of what an MCP key reaches:
    /// the MCP server, and the REST routes `scanopy mcp` calls for its tools. Every other route
    /// refuses it, and the MCP server refuses every other key.
    pub fn opens(self, method: &Method, path: &str) -> bool {
        match self {
            ApiKeyType::Daemon | ApiKeyType::User => path != MCP_PATH,
            ApiKeyType::Mcp => {
                path == MCP_PATH
                    || (*method == Method::GET && catalog::is_export(path))
                    || setup_routes::is_setup(method, path)
            }
        }
    }

    /// Detect key type from a key string
    /// Returns (key_type, is_prefixed) - legacy keys without prefix default to Daemon
    pub fn from_key(key: &str) -> (Self, bool) {
        match Self::iter().find(|key_type| key.starts_with(key_type.prefix())) {
            Some(key_type) => (key_type, true),
            // Legacy key without prefix - assume daemon
            None => (ApiKeyType::Daemon, false),
        }
    }
}

impl HasId for ApiKeyType {
    /// The value the API sends, so the UI finds a key's type by its field.
    fn id(&self) -> &'static str {
        match self {
            ApiKeyType::Daemon => "daemon",
            ApiKeyType::User => "user",
            ApiKeyType::Mcp => "mcp",
        }
    }
}

impl EntityMetadataProvider for ApiKeyType {
    fn color(&self) -> Color {
        match self {
            ApiKeyType::Daemon => EntityDiscriminants::DaemonApiKey.color(),
            ApiKeyType::User | ApiKeyType::Mcp => EntityDiscriminants::UserApiKey.color(),
        }
    }

    fn icon(&self) -> Icon {
        match self {
            ApiKeyType::Daemon => EntityDiscriminants::DaemonApiKey.icon(),
            ApiKeyType::User | ApiKeyType::Mcp => EntityDiscriminants::UserApiKey.icon(),
        }
    }
}

impl TypeMetadataProvider for ApiKeyType {
    fn name(&self) -> &'static str {
        match self {
            ApiKeyType::Daemon => "Daemon",
            ApiKeyType::User => "API",
            ApiKeyType::Mcp => "MCP",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            ApiKeyType::Daemon => "Connects one daemon to the server",
            ApiKeyType::User => "Calls the Scanopy API from your scripts and tools",
            ApiKeyType::Mcp => "Connects an AI agent, such as Claude Code, to Scanopy",
        }
    }
}

/// Common behavior for both daemon and user API keys.
/// This trait provides shared functionality for key validation, expiration checking,
/// and access to common fields.
pub trait ApiKeyCommon {
    // Getters
    fn key_type(&self) -> ApiKeyType;
    fn key(&self) -> &str;
    fn name(&self) -> &str;
    fn is_enabled(&self) -> bool;
    fn expires_at(&self) -> Option<DateTime<Utc>>;
    fn last_used(&self) -> Option<DateTime<Utc>>;
    fn tags(&self) -> &[Uuid];

    // Setters
    fn set_key(&mut self, key: String);
    fn set_is_enabled(&mut self, enabled: bool);
    fn set_last_used(&mut self, time: Option<DateTime<Utc>>);

    /// Refresh the server-held plaintext copy after a rotation, for key types
    /// that keep one (ServerPoll daemon keys, so the poller can present the key).
    /// Default: no-op — user and DaemonPoll keys never store plaintext.
    fn refresh_stored_plaintext(&mut self, _plaintext: &str) {}

    /// Take what an edit can't change from `stored`, the row as it is now.
    fn keep_stored_fields(&mut self, stored: &Self) {
        self.set_key(stored.key().to_string());
        self.set_last_used(stored.last_used());
    }

    /// Check if the key has expired
    fn is_expired(&self) -> bool {
        self.expires_at()
            .map(|exp| crate::server::shared::clock::now() > exp)
            .unwrap_or(false)
    }

    /// Check if the key is valid (enabled and not expired)
    fn is_valid(&self) -> bool {
        self.is_enabled() && !self.is_expired()
    }
}

/// Base62 alphabet for key generation
const BASE62_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Hash an API key using SHA-256
pub fn hash_api_key(key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    hex::encode(hasher.finalize())
}

/// Generate a new API key with prefix and its hash for storage
/// Returns (plaintext, hashed) - plaintext is shown once to user, hash is stored in DB
pub fn generate_api_key_for_storage(key_type: ApiKeyType) -> (String, String) {
    let plaintext = generate_prefixed_api_key(key_type);
    let hashed = hash_api_key(&plaintext);
    (plaintext, hashed)
}

/// Generate a new API key without prefix (for legacy compatibility)
/// Returns (plaintext, hashed)
#[allow(dead_code)]
pub fn generate_api_key_for_storage_legacy() -> (String, String) {
    let plaintext = Uuid::new_v4().simple().to_string();
    let hashed = hash_api_key(&plaintext);
    (plaintext, hashed)
}

/// Generate a prefixed API key with 32 characters of base62 random data
fn generate_prefixed_api_key(key_type: ApiKeyType) -> String {
    let random_part = generate_base62_string(32);
    format!("{}{}", key_type.prefix(), random_part)
}

/// Generate a random base62 string of the specified length
fn generate_base62_string(length: usize) -> String {
    let mut rng = rand::rng();
    (0..length)
        .map(|_| {
            let idx = rng.random_range(0..BASE62_ALPHABET.len());
            BASE62_ALPHABET[idx] as char
        })
        .collect()
}

/// Check if an API key is valid for authentication
/// Returns Ok(()) if valid, or an appropriate error
pub fn check_key_validity<K: Entity + ApiKeyCommon>(key: &K) -> Result<(), ApiError> {
    if key.is_expired() {
        // Use specific error for daemon keys for backward compatibility with daemons < v0.13.5
        return Err(match key.key_type() {
            ApiKeyType::Daemon => ApiError::daemon_api_key_expired(),
            ApiKeyType::User | ApiKeyType::Mcp => ApiError::entity_expired::<K>(),
        });
    }
    if !key.is_enabled() {
        // Use specific error for daemon keys for backward compatibility with daemons < v0.13.5
        return Err(match key.key_type() {
            ApiKeyType::Daemon => ApiError::daemon_api_key_disabled(),
            ApiKeyType::User | ApiKeyType::Mcp => ApiError::entity_disabled::<K>(),
        });
    }
    Ok(())
}

/// Trait for API key service operations shared between daemon and user API keys.
/// Provides a default implementation for `rotate_key` that uses `validate_access`
/// for authorization checks.
#[async_trait]
pub trait ApiKeyService: CrudService<Self::Key> + EventBusService<Self::Key> {
    /// The API key type this service manages
    type Key: ApiKeyCommon
        + Entity
        + Clone
        + Send
        + Sync
        + Default
        + Display
        + Into<EntityEnum>
        + ChangeTriggersTopologyStaleness<Self::Key>;

    /// Get a reference to the event bus
    fn api_key_event_bus(&self) -> &Arc<EventBus>;

    /// Validate that the user has access to perform operations on this key.
    /// - For daemon keys: user must have access to the key's site
    /// - For user keys: user must own the key
    fn validate_access(&self, key: &Self::Key, entity: &AuthenticatedEntity) -> Result<()>;

    /// Drop what the service remembers about a stored key value, after its row changes.
    async fn forget_key(&self, _hashed_key: &str) {}

    /// Read a key's row in `tx` and lock it, so a change made from it can't overwrite another one.
    async fn lock_key_in_tx(
        &self,
        id: &Uuid,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<Self::Key> {
        GenericPostgresStorage::<Self::Key>::get_by_id_for_update_in_tx(id, tx)
            .await?
            .ok_or_else(|| anyhow!("API key '{id}' not found"))
    }

    /// Write `key` in `tx`, keeping what an edit can't change as its row has it now. Returns the
    /// row as it was.
    async fn update_key_in_tx(
        &self,
        key: &mut Self::Key,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<Self::Key> {
        let before = self.lock_key_in_tx(&key.id(), tx).await?;
        key.keep_stored_fields(&before);
        key.set_updated_at(crate::server::shared::clock::now());
        GenericPostgresStorage::rewrite_many_in_tx(std::slice::from_ref(key), tx).await?;
        Ok(before)
    }

    /// The `CrudService::update` of both key services, through [`Self::update_key_in_tx`].
    async fn update_key(
        &self,
        key: &mut Self::Key,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<Self::Key> {
        let mut tx = self.storage().begin_multi_table_transaction().await?;
        let mut before = self.update_key_in_tx(key, &mut tx).await?;
        tx.commit().await?;
        self.forget_key(before.key()).await;

        self.hydrate_tags(&mut before).await?;
        if let Some(entity_tag_service) = self.entity_tag_service()
            && let Some(org_id) = authentication.organization_id()
            && let Some(tags) = key.get_tags()
        {
            entity_tag_service
                .set_tags(key.id(), Self::Key::ENTITY_TYPE, tags.clone(), org_id)
                .await?;
        }
        self.publish_updated(&before, key, authentication, reason)
            .await;
        Ok(key.clone())
    }

    /// Apply `change` to a key's row under its lock. Returns the key as saved.
    async fn change_key<F>(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
        change: F,
    ) -> Result<Self::Key>
    where
        F: FnOnce(&mut Self::Key) -> Result<()> + Send,
    {
        let mut tx = self.storage().begin_multi_table_transaction().await?;
        let before = self.lock_key_in_tx(id, &mut tx).await?;
        let mut after = before.clone();
        change(&mut after)?;
        after.set_updated_at(crate::server::shared::clock::now());
        GenericPostgresStorage::rewrite_many_in_tx(std::slice::from_ref(&after), &mut tx).await?;
        tx.commit().await?;
        self.forget_key(before.key()).await;
        self.publish_updated(&before, &after, authentication, reason)
            .await;
        Ok(after)
    }

    /// Apply `change` to the row of `read`, the key a request authenticated with. Writes nothing
    /// when the key has been rotated since, when another change holds the row, or when `change`
    /// returns false.
    async fn change_key_in_use<F>(
        &self,
        read: &Self::Key,
        reason: UpdateReason,
        change: F,
    ) -> Result<()>
    where
        F: FnOnce(&mut Self::Key) -> bool + Send,
    {
        let mut tx = self.storage().begin_multi_table_transaction().await?;
        let row =
            GenericPostgresStorage::<Self::Key>::get_by_id_if_unlocked_in_tx(&read.id(), &mut tx)
                .await?;
        let Some(before) = row.filter(|row| row.key() == read.key()) else {
            return Ok(());
        };
        let mut after = before.clone();
        if !change(&mut after) {
            return Ok(());
        }
        after.set_updated_at(crate::server::shared::clock::now());
        GenericPostgresStorage::rewrite_many_in_tx(std::slice::from_ref(&after), &mut tx).await?;
        tx.commit().await?;
        self.publish_updated(&before, &after, AuthenticatedEntity::System, reason)
            .await;
        Ok(())
    }

    /// Record that a request authenticated with `read`.
    async fn record_use(&self, read: &Self::Key) -> Result<()> {
        self.change_key_in_use(read, UpdateReason::EntityKeyUsed, |key| {
            key.set_last_used(Some(crate::server::shared::clock::now()));
            true
        })
        .await
    }

    /// Disable `read` if its row is still past its expiry.
    async fn disable_expired(&self, read: &Self::Key) -> Result<()> {
        self.change_key_in_use(read, UpdateReason::EntityKeyExpired, |key| {
            let expired = key.is_expired() && key.is_enabled();
            if expired {
                key.set_is_enabled(false);
            }
            expired
        })
        .await
    }

    /// Rotate the API key, generating a new key value.
    /// Uses `validate_access` to verify the user can rotate this key.
    async fn rotate_key(
        &self,
        api_key_id: Uuid,
        ip_address: IpAddr,
        user_agent: Option<String>,
        entity: AuthenticatedEntity,
    ) -> Result<String> {
        // Serialize concurrent rotations of one key: without this, last
        // write wins and the losing caller is handed a plaintext that
        // authenticates nothing. Error paths release via Drop.
        let lock_guard = self
            .storage()
            .session_lock(LockKey::ApiKey(api_key_id), DEFAULT_LOCK_TIMEOUT)
            .await?;

        let mut plaintext = String::new();
        let api_key = self
            .change_key(
                &api_key_id,
                entity.clone(),
                UpdateReason::EntityKeyRotated,
                |api_key| {
                    self.validate_access(api_key, &entity)?;
                    // The new key keeps the old one's type, and so its prefix
                    let (new, hashed) = generate_api_key_for_storage(api_key.key_type());
                    api_key.set_key(hashed);
                    // Keep the server-held plaintext in sync for ServerPoll keys, or the poller
                    // would present the old (now invalid) key after a rotation.
                    api_key.refresh_stored_plaintext(&new);
                    plaintext = new;
                    Ok(())
                },
            )
            .await?;
        let key_type = api_key.key_type();

        // Publish auth event for audit trail, once the new key is what authenticates
        self.api_key_event_bus()
            .publish(Event::new(
                AuthScope {
                    user_id: entity.user_id(),
                    organization_id: entity.organization_id(),
                    ip_address,
                    user_agent,
                },
                AuthOperation::RotateKey {
                    api_key_id,
                    key_type,
                },
                entity,
            ))
            .await;

        lock_guard.release().await?;
        Ok(plaintext)
    }
}

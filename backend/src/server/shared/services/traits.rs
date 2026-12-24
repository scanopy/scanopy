use anyhow::{Error, anyhow};
use async_trait::async_trait;
use std::{fmt::Display, sync::Arc};
use uuid::Uuid;

use std::collections::HashMap;

use crate::server::shared::events::traits::{EntityEventFlags, EntityScope, Event as TypedEvent};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    shared::types::api::{ApiError, GroupCount},
    shared::{
        entities::{ChangeTriggersTopologyStaleness, Entity as EntityEnum},
        events::{
            bus::EventBus,
            types::{DeletionReason, EntityOperation, UpdateReason},
        },
        storage::{
            filter::StorableFilter,
            generic::GenericPostgresStorage,
            relation::{Relation, RelationKey},
            traits::{Entity, PaginatedResult, Storage, Unique},
        },
    },
    tags::entity_tags::EntityTagService,
};

pub trait EventBusService<T: Into<EntityEnum> + Default + Clone> {
    /// Event bus and helpers
    fn event_bus(&self) -> &Arc<EventBus>;

    fn get_site_id(&self, entity: &T) -> Option<Uuid>;
    fn get_organization_id(&self, entity: &T) -> Option<Uuid>;
}

/// Build a typed entity event from the per-service identity helpers + entity.
/// Returns `None` if neither site_id nor organization_id is available — in
/// that case the publish should be skipped.
fn build_entity_event<T, S>(
    bus_service: &S,
    entity: T,
    entity_id: Uuid,
    operation: EntityOperation,
    flags: EntityEventFlags,
    authentication: AuthenticatedEntity,
) -> Option<TypedEvent<EntityOperation>>
where
    T: Into<EntityEnum> + Default + Clone,
    S: EventBusService<T> + ?Sized,
{
    let site_id = bus_service.get_site_id(&entity);
    let organization_id = bus_service.get_organization_id(&entity);
    let scope = EntityScope::from_ids(entity_id, entity.into(), site_id, organization_id)?;
    Some(TypedEvent::new(scope, operation, authentication).with_flags(flags))
}

/// Helper trait for services that use generic storage
/// Provides default implementations for common CRUD operations
/// The entity `create_base` stores: server-owned id and timestamps.
///
/// A nil id gets a fresh entity. A client that mints its own id (the credential wizard, so its
/// targets can name the credential before it exists) keeps that id, but still sends the UI's
/// placeholder timestamps (the Unix epoch), which are replaced: creation order decides which of two
/// equally specific credentials a scan uses. Real timestamps a caller set on purpose are kept.
fn ready_for_create<T: Entity>(entity: T) -> T {
    if entity.id() == Uuid::nil() {
        T::new(entity.get_base())
    } else if entity.created_at() == chrono::DateTime::<chrono::Utc>::UNIX_EPOCH {
        let mut stamped = T::new(entity.get_base());
        stamped.set_id(entity.id());
        stamped
    } else {
        entity
    }
}

#[async_trait]
pub trait CrudService<T: Entity + Into<EntityEnum> + Default>: EventBusService<T>
where
    T: Display + ChangeTriggersTopologyStaleness<T>,
{
    /// Get reference to the storage
    fn storage(&self) -> &Arc<GenericPostgresStorage<T>>;

    /// Get entity tag service, if it supports tags
    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>>;

    /// Get entity by ID
    async fn get_by_id(&self, id: &Uuid) -> Result<Option<T>, anyhow::Error> {
        if let Some(mut entity) = self.storage().get_by_id(id).await? {
            self.hydrate_tags(&mut entity).await?;
            Ok(Some(entity))
        } else {
            Ok(None)
        }
    }

    /// The record `id` names, for a caller on `user_site_ids` in `user_organization_id`. One on
    /// another site or in another organization answers as a missing one does.
    async fn get_accessible(
        &self,
        id: &Uuid,
        user_site_ids: &[Uuid],
        user_organization_id: Uuid,
    ) -> Result<T, ApiError> {
        self.get_by_id(id)
            .await?
            .filter(|entity| {
                self.get_site_id(entity)
                    .is_none_or(|site_id| user_site_ids.contains(&site_id))
                    && self
                        .get_organization_id(entity)
                        .is_none_or(|organization_id| organization_id == user_organization_id)
            })
            .ok_or_else(|| ApiError::entity_not_found::<T>(id))
    }

    async fn hydrate_tags(&self, entity: &mut T) -> Result<(), Error> {
        if let Some(entity_tag_service) = self.entity_tag_service() {
            let tags = entity_tag_service
                .get_tags(&entity.id(), &T::ENTITY_TYPE)
                .await?;
            entity.set_tags(tags);
        }
        Ok(())
    }

    /// Hydrate tags from junction table for multiple entities, if they support it.
    ///
    /// `snapshot_id = None` hydrates from live associations; `Some(id)` hydrates
    /// from the associations captured under that snapshot (the entities must
    /// then be the snapshot's closed copies, so their ids match the closed
    /// `entity_tags`).
    async fn bulk_hydrate_tags(
        &self,
        entities: &mut [T],
        snapshot_id: Option<Uuid>,
    ) -> Result<(), Error> {
        if let Some(entity_tag_service) = self.entity_tag_service() {
            let ids: Vec<Uuid> = entities.iter().map(|e| e.id()).collect();
            let tags_map = entity_tag_service
                .get_tags_map(&ids, T::ENTITY_TYPE, snapshot_id)
                .await?;
            for entity in entities {
                if let Some(tags) = tags_map.get(&entity.id()) {
                    entity.set_tags(tags.clone());
                }
            }
        }
        Ok(())
    }

    /// Get all entities with filter (live tag hydration).
    async fn get_all(&self, filter: StorableFilter<T>) -> Result<Vec<T>, anyhow::Error> {
        let mut all = self.storage().get_all(filter).await?;
        self.bulk_hydrate_tags(&mut all, None).await?;
        Ok(all)
    }

    /// Get all entities with filter, hydrating tags as-of a snapshot.
    ///
    /// Use when `filter` is already snapshot-scoped (so the rows are closed
    /// copies): tag associations hydrate from the same snapshot rather than
    /// from live `entity_tags`, which reference live (different) entity ids.
    ///
    /// Delegates to `get_all` (NOT `storage().get_all`) so per-service
    /// hydration overrides — e.g. `ServiceService::get_all` populating
    /// `bindings`, which the topology edge builder needs — still run. Then it
    /// re-hydrates tags as-of the snapshot, overwriting the live tags `get_all`
    /// applied. For the live view (`snapshot_id = None`) it is exactly `get_all`.
    async fn get_all_as_of_snapshot(
        &self,
        filter: StorableFilter<T>,
        snapshot_id: Option<Uuid>,
    ) -> Result<Vec<T>, anyhow::Error> {
        let mut all = self.get_all(filter).await?;
        if snapshot_id.is_some() {
            self.bulk_hydrate_tags(&mut all, snapshot_id).await?;
        }
        Ok(all)
    }

    /// Get entities with pagination, returning items and total count.
    async fn get_paginated(
        &self,
        filter: StorableFilter<T>,
    ) -> Result<PaginatedResult<T>, anyhow::Error> {
        let mut paginated = self
            .storage()
            .get_paginated(filter, "created_at ASC")
            .await?;
        let mut entities = paginated.items;
        self.bulk_hydrate_tags(&mut entities, None).await?;
        paginated.items = entities;
        Ok(paginated)
    }

    /// Get entities with pagination and custom ordering, returning items and total count.
    /// Hydrates tags from junction table.
    async fn get_paginated_ordered(
        &self,
        filter: StorableFilter<T>,
        order_by: &str,
    ) -> Result<PaginatedResult<T>, anyhow::Error> {
        let mut paginated = self.storage().get_paginated(filter, order_by).await?;
        self.bulk_hydrate_tags(&mut paginated.items, None).await?;
        Ok(paginated)
    }

    /// Count rows for the given sites. Scope is standardized here (not built
    /// at the call site): SCD2 entities are narrowed to live rows so snapshot
    /// closed-copies aren't counted; non-SCD2 entities get a plain count. For
    /// scopes more custom than site/org (e.g. parent-scoped junctions), drop
    /// to `storage().count(filter)` with a bespoke filter.
    async fn count_for_sites(&self, site_ids: &[Uuid]) -> Result<u64, anyhow::Error> {
        let mut filter = StorableFilter::<T>::new_from_site_ids(site_ids);
        if T::HAS_SCD2 {
            filter = filter.live();
        }
        self.storage().count(filter).await
    }

    /// Per-group totals for a grouped list, under the filter the list query
    /// already built. `group_sql` is the group field's ORDER BY expression, so
    /// the filter must already carry any JOIN that expression needs.
    async fn count_by_group(
        &self,
        filter: StorableFilter<T>,
        group_sql: &str,
    ) -> Result<Vec<GroupCount>, anyhow::Error> {
        Ok(self
            .storage()
            .count_by_group(filter, group_sql)
            .await?
            .into_iter()
            .map(GroupCount::from)
            .collect())
    }

    /// Rows matching `filter`, counted per `id_sql`, a column holding an entity's id. An id with
    /// none is absent.
    async fn count_by_id(
        &self,
        filter: StorableFilter<T>,
        id_sql: &str,
    ) -> Result<Vec<(Uuid, u64)>, anyhow::Error> {
        Ok(self
            .storage()
            .count_by_group(filter, id_sql)
            .await?
            .into_iter()
            .filter_map(|(id, count)| Some((id?.parse().ok()?, count)))
            .collect())
    }

    /// [`Self::count_by_group`], with the groups in the order `order_sql` gives.
    async fn count_by_group_ordered(
        &self,
        filter: StorableFilter<T>,
        group_sql: &str,
        order_sql: &str,
    ) -> Result<Vec<GroupCount>, anyhow::Error> {
        Ok(self
            .storage()
            .count_by_group_ordered(filter, group_sql, order_sql)
            .await?
            .into_iter()
            .map(GroupCount::from)
            .collect())
    }

    /// [`Self::count_by_group`], counting distinct values of `distinct_sql` per group.
    async fn count_distinct_by_group(
        &self,
        filter: StorableFilter<T>,
        group_sql: &str,
        distinct_sql: &str,
    ) -> Result<Vec<GroupCount>, anyhow::Error> {
        Ok(self
            .storage()
            .count_distinct_by_group(filter, group_sql, distinct_sql)
            .await?
            .into_iter()
            .map(GroupCount::from)
            .collect())
    }

    /// Count rows for an organization. Same SCD2-aware live narrowing as
    /// [`count_for_sites`].
    async fn count_for_org(&self, organization_id: &Uuid) -> Result<u64, anyhow::Error> {
        let mut filter = StorableFilter::<T>::new_from_org_id(organization_id);
        if T::HAS_SCD2 {
            filter = filter.live();
        }
        self.storage().count(filter).await
    }

    /// Whether any row matches.
    ///
    /// For guards that ask "does this exist" rather than "which one is it" — deleting a host with
    /// a daemon on it, rejecting a duplicate. Distinct from [`Self::get_unique`] on purpose: an
    /// existence check has nothing to say about uniqueness, and answering it with a lookup that
    /// treats several matches as an error turns a clear "delete the daemon first" into an
    /// internal error on exactly the data that most needs the guard.
    async fn exists(&self, filter: StorableFilter<T>) -> Result<bool, anyhow::Error> {
        self.storage().exists(filter).await
    }

    /// Fetch the one entity a filter identifies, with its tags hydrated.
    ///
    /// See [`Storage::get_unique`] for why this returns [`Unique`] rather than `Option`.
    async fn get_unique(&self, filter: StorableFilter<T>) -> Result<Unique<T>, anyhow::Error> {
        match self.storage().get_unique(filter).await? {
            Unique::One(mut entity) => {
                self.hydrate_tags(&mut entity).await?;
                Ok(Unique::One(entity))
            }
            Unique::None => Ok(Unique::None),
            Unique::Multiple => Ok(Unique::Multiple),
        }
    }

    /// Validate that every id in `ids` refers to a live entity owned by `org_id`.
    ///
    /// Loads the referenced rows and rejects if any requested id is missing
    /// (does not exist / is not visible) or belongs to a different organization.
    /// Call this before persisting caller-supplied foreign-key references (e.g.
    /// junction rows) so a caller cannot reference another tenant's entities by
    /// id. Returns `entity_access_denied` for the first offending id — the same
    /// response for "missing" and "wrong org", so it is not an existence oracle.
    async fn validate_ids_in_org(&self, ids: &[Uuid], org_id: Uuid) -> Result<(), ApiError> {
        let unique: Vec<Uuid> = ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<Uuid>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(());
        }
        let filter = StorableFilter::<T>::new_from_entity_ids(&unique);
        let entities = self.get_all(filter).await.map_err(ApiError::from)?;
        let owned: std::collections::HashSet<Uuid> = entities
            .iter()
            .filter(|e| self.get_organization_id(e) == Some(org_id))
            .map(|e| e.id())
            .collect();
        if let Some(missing) = unique.iter().find(|id| !owned.contains(id)) {
            return Err(ApiError::entity_access_denied::<T>(*missing));
        }
        Ok(())
    }

    /// Validate that every id in `ids` refers to a live entity on a site the
    /// caller can access. Site-keyed analogue of [`validate_ids_in_org`], for
    /// entities scoped by `site_id` rather than `organization_id`.
    async fn validate_ids_in_sites(
        &self,
        ids: &[Uuid],
        user_site_ids: &[Uuid],
    ) -> Result<(), ApiError> {
        let unique: Vec<Uuid> = ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<Uuid>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(());
        }
        let filter = StorableFilter::<T>::new_from_entity_ids(&unique);
        let entities = self.get_all(filter).await.map_err(ApiError::from)?;
        let accessible: std::collections::HashSet<Uuid> = entities
            .iter()
            .filter(|e| {
                self.get_site_id(e)
                    .is_some_and(|n| user_site_ids.contains(&n))
            })
            .map(|e| e.id())
            .collect();
        if let Some(missing) = unique.iter().find(|id| !accessible.contains(id)) {
            return Err(ApiError::entity_access_denied::<T>(*missing));
        }
        Ok(())
    }

    /// Keep only the ids in `ids` that name a row on `site_id`. For ids a daemon reports about its
    /// own site, where one bad id must not cost the rest of the report.
    async fn retain_on_site(&self, ids: &mut Vec<Uuid>, site_id: Uuid) -> Result<(), Error> {
        if ids.is_empty() {
            return Ok(());
        }
        let filter = StorableFilter::<T>::new_from_entity_ids(ids);
        let on_site: std::collections::HashSet<Uuid> = self
            .storage()
            .get_all(filter)
            .await?
            .iter()
            .filter(|e| self.get_site_id(e) == Some(site_id))
            .map(|e| e.id())
            .collect();
        ids.retain(|id| on_site.contains(id));
        Ok(())
    }

    /// Keep only the ids in `ids` that name a row in `org_id`. The organization-keyed
    /// counterpart of [`Self::retain_on_site`].
    async fn retain_in_org(&self, ids: &mut Vec<Uuid>, org_id: Uuid) -> Result<(), Error> {
        if ids.is_empty() {
            return Ok(());
        }
        let filter = StorableFilter::<T>::new_from_entity_ids(ids);
        let in_org: std::collections::HashSet<Uuid> = self
            .storage()
            .get_all(filter)
            .await?
            .iter()
            .filter(|e| self.get_organization_id(e) == Some(org_id))
            .map(|e| e.id())
            .collect();
        ids.retain(|id| in_org.contains(id));
        Ok(())
    }

    /// Delete entity by ID. Override this to refuse a delete, delegating to `delete_base()` for
    /// the standard behavior.
    async fn delete(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<(), anyhow::Error> {
        self.delete_base(id, authentication, reason).await
    }

    /// Base delete implementation: storage, tag cleanup and the Deleted event.
    async fn delete_base(
        &self,
        id: &Uuid,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<(), anyhow::Error> {
        if let Some(entity) = self.get_by_id(id).await? {
            self.storage().delete(id).await?;

            let trigger_stale = entity.triggers_staleness(None);

            if let Some(entity_tag_service) = self.entity_tag_service() {
                entity_tag_service
                    .remove_all_for_entity(entity.id(), T::ENTITY_TYPE)
                    .await?;
            }

            if let Some(event) = build_entity_event(
                self,
                entity,
                *id,
                EntityOperation::Deleted {
                    reason: reason.clone(),
                },
                EntityEventFlags {
                    trigger_stale,
                    ..Default::default()
                },
                authentication,
            ) {
                self.event_bus().publish(event).await;
            }

            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "{} with id {} not found",
                T::table_name(),
                id
            ))
        }
    }

    /// Base create implementation. Services that override `create()` should
    /// delegate to this method for the standard storage + event logic.
    async fn create_base(
        &self,
        entity: T,
        authentication: AuthenticatedEntity,
    ) -> Result<T, anyhow::Error> {
        let created = self.store_created(entity, &authentication).await?;
        self.publish_created(&created, authentication).await;
        Ok(created)
    }

    /// The storage half of [`Self::create_base`]: the row and its tags, no event. For a create
    /// whose dependent writes (junction rows keyed by the new id) must land before
    /// [`Self::publish_created`] announces it.
    async fn store_created(
        &self,
        entity: T,
        authentication: &AuthenticatedEntity,
    ) -> Result<T, anyhow::Error> {
        let entity = ready_for_create(entity);

        let created = self.storage().create(&entity).await?;

        if let Some(entity_tag_service) = self.entity_tag_service()
            && let Some(org_id) = authentication.organization_id()
            && let Some(tags) = created.get_tags()
        {
            entity_tag_service
                .set_tags(created.id(), T::ENTITY_TYPE, tags.clone(), org_id)
                .await?;
        }

        Ok(created)
    }

    /// The Created event for an entity [`Self::store_created`] wrote.
    async fn publish_created(&self, created: &T, authentication: AuthenticatedEntity) {
        if let Some(event) = build_entity_event(
            self,
            created.clone(),
            created.id(),
            EntityOperation::Created,
            EntityEventFlags {
                trigger_stale: created.triggers_staleness(None),
                ..Default::default()
            },
            authentication,
        ) {
            self.event_bus().publish(event).await;
        }
    }

    /// Create entity. Override this to add post-creation logic (e.g. onboarding
    /// events), delegating to `create_base()` for the standard behavior.
    async fn create(
        &self,
        entity: T,
        authentication: AuthenticatedEntity,
    ) -> Result<T, anyhow::Error> {
        self.create_base(entity, authentication).await
    }

    /// Bulk create entities. Bypasses per-entity service logic for speed,
    /// but publishes a Created event for each entity so subscribers
    /// (e.g. topology) pick up the new data.
    async fn create_many(
        &self,
        entities: &[T],
        authentication: AuthenticatedEntity,
    ) -> Result<Vec<T>, anyhow::Error> {
        let created = self.storage().create_many(entities).await?;

        for entity in &created {
            if let Some(event) = build_entity_event(
                self,
                entity.clone(),
                entity.id(),
                EntityOperation::Created,
                EntityEventFlags::default(),
                authentication.clone(),
            ) {
                self.event_bus().publish(event).await;
            }
        }

        Ok(created)
    }

    /// Update entity. Override this to check or adjust an update, delegating to `update_base()`
    /// for the standard behavior.
    async fn update(
        &self,
        entity: &mut T,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<T, anyhow::Error> {
        self.update_base(entity, authentication, reason).await
    }

    /// Base update implementation: storage, tags and the Updated event, logged as the entity's
    /// [`EntityLog`](crate::server::shared::events::log::EntityLog) says.
    async fn update_base(
        &self,
        entity: &mut T,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<T, anyhow::Error> {
        let current = self
            .get_by_id(&entity.id())
            .await?
            .ok_or_else(|| anyhow!("Could not find {}", entity))?;
        let updated = self.storage().update(entity).await?;

        if let Some(entity_tag_service) = self.entity_tag_service()
            && let Some(org_id) = authentication.organization_id()
            && let Some(tags) = updated.get_tags()
        {
            entity_tag_service
                .set_tags(updated.id(), T::ENTITY_TYPE, tags.clone(), org_id)
                .await?;
        }

        self.publish_updated(&current, &updated, authentication, reason)
            .await;

        Ok(updated)
    }

    /// Write `entity`'s row in the caller's transaction, `updated_at` set to now on both: no tags
    /// and no event. The caller calls [`Self::publish_updated`] after it commits.
    async fn update_in_tx(
        &self,
        entity: &mut T,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<(), anyhow::Error> {
        entity.set_updated_at(crate::server::shared::clock::now());
        GenericPostgresStorage::<T>::rewrite_many_in_tx(std::slice::from_ref(entity), tx).await
    }

    /// The Updated event for `before` becoming `after`, logged as the entity's [`EntityLog`](crate::server::shared::events::log::EntityLog)
    /// says. For services whose own update or upsert writes storage directly.
    async fn publish_updated(
        &self,
        before: &T,
        after: &T,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) {
        let log = after.update_log(before, after.id(), &reason);
        if let Some(event) = build_entity_event(
            self,
            after.clone(),
            after.id(),
            EntityOperation::Updated { reason },
            EntityEventFlags {
                trigger_stale: after.triggers_staleness(Some(before.clone())),
                ..Default::default()
            },
            authentication,
        ) {
            self.event_bus().publish(event.with_log(log)).await;
        }
    }

    /// Bulk update entities: one storage write, then an Updated event per entity whose stored
    /// version existed, each with its changes.
    async fn update_many_base(
        &self,
        entities: &[T],
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<Vec<T>, anyhow::Error> {
        if entities.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<Uuid> = entities.iter().map(|e| e.id()).collect();
        let current: HashMap<Uuid, T> = self
            .storage()
            .get_all(StorableFilter::<T>::new_from_entity_ids(&ids))
            .await?
            .into_iter()
            .map(|e| (e.id(), e))
            .collect();
        let updated = self.storage().update_many(entities).await?;
        for after in &updated {
            if let Some(before) = current.get(&after.id()) {
                self.publish_updated(before, after, authentication.clone(), reason.clone())
                    .await;
            }
        }
        Ok(updated)
    }

    /// Delete entities by ID. Override this to refuse a delete, delegating to
    /// `delete_many_base()` for the standard behavior.
    async fn delete_many(
        &self,
        ids: &[Uuid],
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<usize, anyhow::Error> {
        self.delete_many_base(ids, authentication, reason).await
    }

    /// Base bulk delete implementation: tag cleanup, a Deleted event per entity, then storage.
    async fn delete_many_base(
        &self,
        ids: &[Uuid],
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<usize, anyhow::Error> {
        if ids.is_empty() {
            return Ok(0);
        }

        // Build each entity's event before deleting it; publish after, so subscribers that
        // recount (billing seats, plan limits) see the rows already gone.
        let mut events = Vec::new();
        for id in ids {
            if let Some(entity) = self.get_by_id(id).await? {
                let trigger_stale = entity.triggers_staleness(None);

                if let Some(entity_tag_service) = self.entity_tag_service() {
                    entity_tag_service
                        .remove_all_for_entity(entity.id(), T::ENTITY_TYPE)
                        .await?;
                }

                events.extend(build_entity_event(
                    self,
                    entity,
                    *id,
                    EntityOperation::Deleted {
                        reason: reason.clone(),
                    },
                    EntityEventFlags {
                        trigger_stale,
                        ..Default::default()
                    },
                    authentication.clone(),
                ));
            }
        }

        let deleted_count = self.storage().delete_many(ids).await?;

        for event in events {
            self.event_bus().publish(event).await;
        }

        Ok(deleted_count)
    }

    /// Delete all entities for an organization
    async fn delete_all_for_org(
        &self,
        organization_id: &Uuid,
        site_ids: &[Uuid],
        authentication: AuthenticatedEntity,
    ) -> Result<usize, anyhow::Error> {
        let reason = DeletionReason::EntityOrganizationDeleted;
        let filter = if T::is_site_keyed() {
            StorableFilter::<T>::new_from_site_ids(site_ids)
        } else {
            StorableFilter::<T>::new_from_org_id(organization_id)
        };

        // Build delete events before deletion; publish them after, as in `delete_many`.
        let entities = self.get_all(filter.clone()).await?;

        let mut events = Vec::new();
        for entity in &entities {
            let trigger_stale = entity.triggers_staleness(None);

            if let Some(entity_tag_service) = self.entity_tag_service() {
                entity_tag_service
                    .remove_all_for_entity(entity.id(), T::ENTITY_TYPE)
                    .await?;
            }

            events.extend(build_entity_event(
                self,
                entity.clone(),
                entity.id(),
                EntityOperation::Deleted {
                    reason: reason.clone(),
                },
                EntityEventFlags {
                    trigger_stale,
                    ..Default::default()
                },
                authentication.clone(),
            ));
        }

        let deleted = self.storage().delete_by_filter(filter).await?;

        for event in events {
            self.event_bus().publish(event).await;
        }

        Ok(deleted)
    }

    // Sets keyed by a relation: the entities that point at one row (see `shared/relations.rs`).

    /// The entities in `key`'s set.
    async fn get_for(&self, key: &RelationKey<T>) -> Result<Vec<T>, anyhow::Error> {
        self.get_all(key.filter()).await
    }

    /// The entities pointing at each of `ids` through `relation`, grouped by id.
    async fn get_for_many(
        &self,
        relation: &'static Relation<T>,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<T>>, anyhow::Error> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }

        let filter = StorableFilter::<T>::new_from_uuids_column(relation.column, ids);
        let entities = self.get_all(filter).await?;
        // Note: get_all already hydrates tags, no need to call bulk_hydrate_tags again

        let mut result: HashMap<Uuid, Vec<T>> = HashMap::new();
        for entity in entities {
            for id in relation.ids_of(&entity) {
                result.entry(id).or_default().push(entity.clone());
            }
        }

        Ok(result)
    }

    /// Make `children` the entities in `key`'s set, preserving ids where possible.
    ///
    /// This uses a sync pattern instead of delete-all + insert-all to preserve
    /// existing entity IDs. This is important for entities with foreign key
    /// references (like bindings referenced by group_bindings with ON DELETE CASCADE).
    ///
    /// Also preserves `created_at` timestamps for existing children and generates
    /// new UUIDs for children with nil IDs.
    ///
    /// Returns the saved entities with their actual IDs (including generated ones). `reason`
    /// names why dropped children are deleted, `update_reason` why kept ones are rewritten.
    async fn sync_for(
        &self,
        key: &RelationKey<T>,
        children: &[T],
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
        update_reason: UpdateReason,
    ) -> Result<Vec<T>, Error> {
        // Fetch full existing children to get their created_at timestamps
        let existing_children = self.get_for(key).await?;
        let existing_by_id: std::collections::HashMap<Uuid, T> =
            existing_children.into_iter().map(|c| (c.id(), c)).collect();

        let current_ids: std::collections::HashSet<Uuid> = existing_by_id.keys().cloned().collect();

        // Compute which IDs are in the new set (excluding nil UUIDs which will get new IDs)
        let new_ids: std::collections::HashSet<Uuid> = children
            .iter()
            .filter(|c| !c.id().is_nil())
            .map(|c| c.id())
            .collect();

        // Delete only children that are no longer present
        let ids_to_delete: Vec<Uuid> = current_ids.difference(&new_ids).cloned().collect();

        if !ids_to_delete.is_empty() {
            self.delete_many(&ids_to_delete, authentication.clone(), reason)
                .await?;
        }

        // Upsert children (insert or update), collecting the saved entities
        let mut saved: Vec<T> = Vec::with_capacity(children.len());
        for child in children {
            let mut child_clone = child.clone();

            let saved_child = if child.id().is_nil() {
                // New child with nil UUID - generate a proper ID
                child_clone.set_id(Uuid::new_v4());
                self.create(child_clone, authentication.clone()).await?
            } else if let Some(existing) = existing_by_id.get(&child.id()) {
                // Existing child - preserve created_at from database
                child_clone.set_created_at(existing.created_at());
                self.update(
                    &mut child_clone,
                    authentication.clone(),
                    update_reason.clone(),
                )
                .await?
            } else {
                // New child with explicit ID
                self.create(child_clone, authentication.clone()).await?
            };

            saved.push(saved_child);
        }

        Ok(saved)
    }

    /// Delete every entity in `key`'s set.
    async fn delete_for(
        &self,
        key: &RelationKey<T>,
        authentication: AuthenticatedEntity,
        reason: DeletionReason,
    ) -> Result<usize, anyhow::Error> {
        let filter = key.filter();

        let entities = self.storage().get_all(filter.clone()).await?;

        // Built before deletion, published after, as in `delete_many`.
        let mut events = Vec::new();
        for entity in entities {
            let trigger_stale = entity.triggers_staleness(None);

            if let Some(entity_tag_service) = self.entity_tag_service() {
                entity_tag_service
                    .remove_all_for_entity(entity.id(), T::ENTITY_TYPE)
                    .await?;
            }

            if let Some(scope) = EntityScope::from_ids(
                entity.id(),
                entity.clone().into(),
                entity.site_id(),
                entity.organization_id(),
            ) {
                events.push(
                    TypedEvent::new(
                        scope,
                        EntityOperation::Deleted {
                            reason: reason.clone(),
                        },
                        authentication.clone(),
                    )
                    .with_flags(EntityEventFlags {
                        trigger_stale,
                        ..Default::default()
                    }),
                );
            }
        }

        let deleted = self.storage().delete_by_filter(filter).await?;

        for event in events {
            self.event_bus().publish(event).await;
        }

        Ok(deleted)
    }
}

// =============================================================================
// SCD2 service-trait extensions
// =============================================================================

use crate::server::daemons::r#impl::api::ScannedEntityIds;
use crate::server::shared::storage::snapshot::{DiscoveryTracked, Snapshotable};

/// Per-action close-and-clone for service-driven mutations
/// (`TagService::update`, `EntityTagsService` lifecycle, etc.).
///
/// Closes the existing live row by inserting a closed historical copy with a
/// synthetic id and `lineage_id` pointing back to the live row, then advances
/// the live row's `valid_from` to NOW and applies the new field values. The
/// live row's id is stable across mutations — external FKs continue to work.
#[async_trait]
pub trait SnapshotMutator<E: Snapshotable + Display> {
    async fn close_and_clone(&self, new_entity: E) -> Result<E, Error>;
}

#[async_trait]
impl<S, E> SnapshotMutator<E> for S
where
    S: CrudService<E> + Sync,
    E: Entity
        + Into<EntityEnum>
        + Default
        + Display
        + ChangeTriggersTopologyStaleness<E>
        + Snapshotable
        + Send
        + Sync,
{
    async fn close_and_clone(&self, mut new_entity: E) -> Result<E, Error> {
        let mut tx = self.storage().begin_transaction().await?;
        // FOR UPDATE: concurrent close-and-clones of the same entity
        // serialize on the live row, so each change gets exactly one closed
        // historical copy instead of two copies of the same interval.
        let live = tx
            .get_by_id_for_update(&Snapshotable::id_value(&new_entity))
            .await?
            .ok_or_else(|| anyhow!("close_and_clone: live row not found"))?;
        let now = crate::server::shared::clock::now();
        // Closed historical copy: synthetic id, lineage_id pointing at live id.
        let mut closed = live.make_closed_copy(now);
        closed.set_id_value(uuid::Uuid::new_v4());
        tx.create(&closed).await?;
        // Advance live row's valid_from; new field values come from the input.
        new_entity.set_valid_from(now);
        let updated = tx.update(&mut new_entity).await?;
        tx.commit().await?;
        Ok(updated)
    }
}

/// Post-terminal FK update for `DiscoveryTracked` entities. Called from
/// `HostService::stamp_discovery` once a finished session's historical Discovery row is
/// written, to set `last_discovery_id` (always) and `first_discovery_id` (only when
/// currently NULL) on the rows the session scanned.
#[async_trait]
pub trait DiscoveryFkUpdater<E: DiscoveryTracked + Display> {
    async fn update_discovery_fks(
        &self,
        scanned: &ScannedEntityIds,
        discovery_id: Uuid,
    ) -> Result<(), Error>;
}

#[async_trait]
impl<S, E> DiscoveryFkUpdater<E> for S
where
    S: CrudService<E> + Sync,
    E: Entity
        + Into<EntityEnum>
        + Default
        + Display
        + ChangeTriggersTopologyStaleness<E>
        + DiscoveryTracked
        + Send
        + Sync,
{
    async fn update_discovery_fks(
        &self,
        scanned: &ScannedEntityIds,
        discovery_id: Uuid,
    ) -> Result<(), Error> {
        let filter = E::scanned_in_session_filter(scanned);
        let mut entities = self.storage().get_all(filter).await?;
        if entities.is_empty() {
            return Ok(());
        }
        for e in entities.iter_mut() {
            e.set_last_discovery_id(Some(discovery_id));
            if e.first_discovery_id().is_none() {
                e.set_first_discovery_id(Some(discovery_id));
            }
        }
        self.storage().update_many(&entities).await?;
        Ok(())
    }
}

/// Advance `last_seen_at` on rows a scan observed through evidence rather than a submission.
///
/// A daemon's submission refreshes what it names as it is written. The server-side neighbour
/// pass finds more: far ends a switch re-advertised, the ports and addresses they carry, and the
/// ranges those addresses sit in. Nothing writes those rows, so without this their Last seen stays
/// at the scan that first created them and they drift stale while every scan still sees them.
///
/// Called before the run's session is written, so the digest computed when the session finishes
/// reads the refreshed `last_seen_at`.
#[async_trait]
pub trait ObservationRefresher<E: DiscoveryTracked + Display> {
    /// Load the live rows `filter` matches, move any older `last_seen_at` up to `scan_time`, and
    /// return every matched row.
    async fn refresh_observed(
        &self,
        filter: StorableFilter<E>,
        scan_time: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<E>, Error>;
}

#[async_trait]
impl<S, E> ObservationRefresher<E> for S
where
    S: CrudService<E> + Sync,
    E: Entity
        + Into<EntityEnum>
        + Default
        + Display
        + ChangeTriggersTopologyStaleness<E>
        + DiscoveryTracked
        + Send
        + Sync,
{
    async fn refresh_observed(
        &self,
        filter: StorableFilter<E>,
        scan_time: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<E>, Error> {
        let mut observed = self.storage().get_all(filter.live()).await?;
        let mut stale: Vec<E> = observed
            .iter()
            .filter(|e| e.last_seen_at() < scan_time)
            .cloned()
            .collect();
        if !stale.is_empty() {
            for e in stale.iter_mut() {
                e.set_last_seen_at(scan_time);
            }
            self.storage().update_many(&stale).await?;
            for e in observed.iter_mut() {
                if e.last_seen_at() < scan_time {
                    e.set_last_seen_at(scan_time);
                }
            }
        }
        Ok(observed)
    }
}

#[cfg(test)]
mod ready_for_create_tests {
    use super::*;
    use crate::server::credentials::r#impl::base::Credential;

    /// The wizard's own id survives, and the placeholder date does not reach storage.
    #[test]
    fn a_client_id_keeps_its_id_and_gets_real_timestamps() {
        let id = Uuid::new_v4();
        let sent = Credential {
            id,
            created_at: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
            updated_at: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
            ..Default::default()
        };
        let stored = ready_for_create(sent);
        assert_eq!(stored.id, id);
        assert!(stored.created_at > chrono::DateTime::<chrono::Utc>::UNIX_EPOCH);
    }

    #[test]
    fn a_real_timestamp_is_kept() {
        let when = crate::server::shared::clock::now() - chrono::Duration::days(3);
        let sent = Credential {
            id: Uuid::new_v4(),
            created_at: when,
            updated_at: when,
            ..Default::default()
        };
        assert_eq!(ready_for_create(sent).created_at, when);
    }
}

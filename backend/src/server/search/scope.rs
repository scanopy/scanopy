//! Whom the global search searches for, and what with: the caller's scope, and the text and tags
//! that narrow each entity's filter before its service is asked.

use uuid::Uuid;

use crate::server::{
    auth::{access::Grants, middleware::auth::AuthenticatedEntity},
    hosts::{r#impl::base::Host, service::TierMatches},
    shared::storage::{
        filter::{StorableFilter, is_searchable},
        traits::Entity,
    },
};

/// Whose search this is: the rows a list endpoint would show this caller.
#[derive(Debug, Clone)]
pub struct SearchScope {
    /// Who is searching. Each entity type asks what they may read of it.
    pub reader: AuthenticatedEntity,
    pub organization_id: Uuid,
    pub organization_grants: Grants,
    /// The signed-in user, for entities only their owner lists (user API keys). `None` for an API
    /// key, which those lists refuse.
    pub session_user_id: Option<Uuid>,
    /// The user the caller acts as, signed in or through an API key.
    pub user_id: Uuid,
}

impl SearchScope {
    /// The scope of a user or API key. `None` for a caller with no organization (a daemon).
    pub fn for_entity(entity: &AuthenticatedEntity) -> Option<Self> {
        Some(Self {
            reader: entity.clone(),
            organization_id: entity.organization_id()?,
            organization_grants: entity.organization_grants()?,
            session_user_id: entity.is_user().then(|| entity.user_id()).flatten(),
            user_id: entity.user_id()?,
        })
    }

    /// The sites whose `T` rows this search may read, or `None` when it may not read `T`.
    pub fn site_ids<T: Entity>(&self) -> Option<Vec<Uuid>> {
        self.reader.readable_site_ids(T::ENTITY_TYPE.resource())
    }
}

/// What to search for. Text matches an entity's searchable fields (`EntityField::searchable`); every
/// tag must be on the entity.
#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    text: String,
    tag_ids: Vec<Uuid>,
    pub limit: u32,
    pub offset: u32,
}

impl SearchQuery {
    pub fn new(text: &str, tag_ids: Vec<Uuid>, limit: u32, offset: u32) -> Self {
        Self {
            text: text.trim().to_string(),
            tag_ids,
            limit,
            offset,
        }
    }

    /// Whether there is anything to search for.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tag_ids.is_empty()
    }

    /// The free text, trimmed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The tags every match must carry.
    pub fn tag_ids(&self) -> &[Uuid] {
        &self.tag_ids
    }

    /// `filter` narrowed to live rows matching the text and carrying every tag, or `None` when `T`
    /// can't match: it has no searchable field, or tags were asked for and `T` takes none.
    /// The caller applies the page.
    pub fn narrow<T: Entity>(&self, filter: StorableFilter<T>) -> Option<StorableFilter<T>> {
        self.narrow_also(filter, &[], |_| &[])
    }

    /// [`narrow`](Self::narrow) for hosts, which also match by the network tier `tiers` places
    /// them in: the text by the tier's name, and a tier's tag by the hosts in that tier as well as
    /// those carrying it.
    pub fn narrow_hosts(
        &self,
        filter: StorableFilter<Host>,
        tiers: &TierMatches,
    ) -> Option<StorableFilter<Host>> {
        self.narrow_also(filter, &tiers.named, |tag_id| tiers.in_tier(tag_id))
    }

    /// [`narrow`](Self::narrow), with the rows in `text_ids` matching the text, and those
    /// `tag_rows` gives for a tag matching that tag.
    fn narrow_also<'a, T: Entity>(
        &self,
        filter: StorableFilter<T>,
        text_ids: &[Uuid],
        tag_rows: impl Fn(&Uuid) -> &'a [Uuid],
    ) -> Option<StorableFilter<T>> {
        if !is_searchable(T::ENTITY_TYPE)
            || self.is_empty()
            || (!self.tag_ids.is_empty() && !T::is_taggable())
        {
            return None;
        }
        let mut filter = if T::HAS_SCD2 { filter.live() } else { filter };
        // One condition per tag, so they combine with AND.
        for tag_id in &self.tag_ids {
            filter = filter.has_any_tags_or_ids(
                std::slice::from_ref(tag_id),
                T::ENTITY_TYPE,
                tag_rows(tag_id),
            );
        }
        if !self.text.is_empty() {
            filter = filter.text_search_or_ids(&self.text, text_ids);
        }
        Some(filter)
    }
}

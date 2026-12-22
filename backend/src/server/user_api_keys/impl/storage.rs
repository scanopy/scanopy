use chrono::{DateTime, Utc};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::server::{
    shared::{
        entities::EntityDiscriminants,
        product_area::ProductArea,
        storage::traits::{Entity, SqlValue, Storable},
    },
    user_api_keys::r#impl::base::{UserApiKey, UserApiKeyBase},
    users::r#impl::permissions::UserOrgPermissions,
};

impl Storable for UserApiKey {
    const HAS_SCD2: bool = false;

    fn set_updated_at(&mut self, time: DateTime<Utc>) {
        self.updated_at = time;
    }
    type BaseData = UserApiKeyBase;

    fn table_name() -> &'static str {
        "user_api_keys"
    }

    fn new(base: Self::BaseData) -> Self {
        let now = crate::server::shared::clock::now();

        Self {
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base,
        }
    }

    fn get_base(&self) -> Self::BaseData {
        self.base.clone()
    }

    fn to_params(&self) -> Result<(Vec<&'static str>, Vec<SqlValue>), anyhow::Error> {
        let Self {
            id,
            created_at,
            updated_at,
            base:
                Self::BaseData {
                    key,
                    key_type,
                    name,
                    user_id,
                    organization_id,
                    permissions,
                    last_used,
                    expires_at,
                    is_enabled,
                    tags: _,     // Stored in entity_tags junction table
                    site_ids: _, // Stored in junction table, not here
                },
        } = self.clone();

        Ok((
            vec![
                "id",
                "created_at",
                "updated_at",
                "key",
                "key_type",
                "name",
                "user_id",
                "organization_id",
                "permissions",
                "last_used",
                "expires_at",
                "is_enabled",
            ],
            vec![
                SqlValue::Uuid(id),
                SqlValue::Timestamp(created_at),
                SqlValue::Timestamp(updated_at),
                SqlValue::String(key),
                SqlValue::String(<&str>::from(key_type).to_string()),
                SqlValue::String(name),
                SqlValue::Uuid(user_id),
                SqlValue::Uuid(organization_id),
                SqlValue::String(permissions.to_string()),
                SqlValue::OptionTimestamp(last_used),
                SqlValue::OptionTimestamp(expires_at),
                SqlValue::Bool(is_enabled),
            ],
        ))
    }

    fn from_row(row: &PgRow) -> Result<Self, anyhow::Error> {
        let permissions_str: String = row.get("permissions");
        let permissions = permissions_str
            .parse::<UserOrgPermissions>()
            .unwrap_or_default();

        Ok(UserApiKey {
            id: row.get("id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            base: UserApiKeyBase {
                key: row.get("key"),
                // An unknown type is an error: read as a user key, it would open the REST API.
                key_type: row.get::<&str, _>("key_type").parse()?,
                name: row.get("name"),
                user_id: row.get("user_id"),
                organization_id: row.get("organization_id"),
                permissions,
                last_used: row.get("last_used"),
                expires_at: row.get("expires_at"),
                is_enabled: row.get("is_enabled"),
                tags: Vec::new(), // Hydrated from entity_tags junction table
                site_ids: Some(Vec::new()), // Hydrated from site_assignments
            },
        })
    }
}

impl Entity for UserApiKey {
    fn id(&self) -> Uuid {
        self.id
    }

    fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    fn set_id(&mut self, id: Uuid) {
        self.id = id;
    }

    fn set_created_at(&mut self, time: DateTime<Utc>) {
        self.created_at = time;
    }

    const ENTITY_TYPE: EntityDiscriminants = EntityDiscriminants::UserApiKey;

    const ENTITY_NAME_SINGULAR: &'static str = "User API Key";
    const ENTITY_NAME_PLURAL: &'static str = "User API Keys";
    const ENTITY_DESCRIPTION: &'static str = "User API keys for programmatic access. Create and manage personal API keys with scoped permissions.";

    fn product_area() -> ProductArea {
        ProductArea::Platform
    }

    fn site_id(&self) -> Option<Uuid> {
        // User API keys use a junction table for site access
        None
    }

    fn organization_id(&self) -> Option<Uuid> {
        Some(self.base.organization_id)
    }

    fn updated_at(&self) -> DateTime<Utc> {
        self.updated_at
    }

    fn get_tags(&self) -> Option<&Vec<Uuid>> {
        Some(&self.base.tags)
    }

    fn set_tags(&mut self, tags: Vec<Uuid>) {
        self.base.tags = tags;
    }
}

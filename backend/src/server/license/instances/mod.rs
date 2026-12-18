//! A self-hosted server's own instance record, and Scanopy Cloud's check-in bookkeeping.
//!
//! A self-hosted server's instance is its database: the first container to start creates one
//! [`ServerInstance`] row, and every container and replica on that database sends its id with each
//! check-in. Scanopy Cloud records one [`Server`](crate::server::servers::r#impl::base::Server) per
//! id it hears from.

pub mod service;

use std::fmt::Display;

use chrono::{DateTime, Utc};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::server::shared::storage::traits::{SqlValue, Storable};

/// This database's instance id, held by self-hosted servers, with the facts the server records
/// about itself for the Server Issues. One row per database, so every container reads the same
/// facts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerInstance {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub facts: ServerInstanceFacts,
}

/// What a self-hosted server records about itself, which the Server Issues read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerInstanceFacts {
    /// The origin of the latest browser request, and when it was recorded.
    pub last_request_origin: Option<(String, DateTime<Utc>)>,
    /// When a request last named its client in a forwarding header while
    /// `SCANOPY_CLIENT_IP_SOURCE` was unset.
    pub forwarded_header_seen_at: Option<DateTime<Utc>>,
    /// The error the latest email send failed with. `None` once a send succeeds.
    pub email_last_error: Option<String>,
    /// When the latest send's outcome was recorded.
    pub email_last_error_at: Option<DateTime<Utc>>,
}

impl Display for ServerInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "server instance {}", self.id)
    }
}

impl Storable for ServerInstance {
    const HAS_SCD2: bool = false;

    fn set_updated_at(&mut self, time: DateTime<Utc>) {
        self.updated_at = time;
    }
    type BaseData = ();

    fn table_name() -> &'static str {
        "server_instance"
    }

    fn new(_base: Self::BaseData) -> Self {
        let now = crate::server::shared::clock::now();
        Self {
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            facts: ServerInstanceFacts::default(),
        }
    }

    fn get_base(&self) -> Self::BaseData {}

    fn to_params(&self) -> Result<(Vec<&'static str>, Vec<SqlValue>), anyhow::Error> {
        let facts = &self.facts;
        let (origin, origin_at) = match &facts.last_request_origin {
            Some((origin, at)) => (Some(origin.clone()), Some(*at)),
            None => (None, None),
        };
        Ok((
            vec![
                "id",
                "created_at",
                "updated_at",
                "last_request_origin",
                "last_request_origin_at",
                "forwarded_header_seen_at",
                "email_last_error",
                "email_last_error_at",
            ],
            vec![
                SqlValue::Uuid(self.id),
                SqlValue::Timestamp(self.created_at),
                SqlValue::Timestamp(self.updated_at),
                SqlValue::OptionalString(origin),
                SqlValue::OptionTimestamp(origin_at),
                SqlValue::OptionTimestamp(facts.forwarded_header_seen_at),
                SqlValue::OptionalString(facts.email_last_error.clone()),
                SqlValue::OptionTimestamp(facts.email_last_error_at),
            ],
        ))
    }

    fn from_row(row: &PgRow) -> Result<Self, anyhow::Error> {
        let origin: Option<String> = row.get("last_request_origin");
        let origin_at: Option<DateTime<Utc>> = row.get("last_request_origin_at");
        Ok(Self {
            id: row.get("id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            facts: ServerInstanceFacts {
                last_request_origin: origin.zip(origin_at),
                forwarded_header_seen_at: row.get("forwarded_header_seen_at"),
                email_last_error: row.get("email_last_error"),
                email_last_error_at: row.get("email_last_error_at"),
            },
        })
    }
}

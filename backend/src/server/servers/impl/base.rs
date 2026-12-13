//! A licensed self-hosted server, as Scanopy Cloud records it.
//!
//! The setup form creates one when it saves its settings, and `scanopy server install` fetches
//! those settings and reports its progress to it. An online-key server's first check-in fills in
//! `first_seen_at`, and every check-in after that refreshes it. An offline-key server never
//! checks in, so a user marks it as running instead.

use std::fmt::Display;
use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use sqlx::postgres::PgRow;
use strum::{IntoStaticStr, VariantNames};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::installer::report::InstallReport;
use crate::server::license::install_artifacts::ServerInstallSettings;
use crate::server::organizations::r#impl::base::LICENSE_SILENCE_THRESHOLD_DAYS;
use crate::server::shared::entities::{ChangeTriggersTopologyStaleness, EntityDiscriminants};
use crate::server::shared::product_area::ProductArea;
use crate::server::shared::storage::traits::{Entity, SqlValue, Storable};

/// How a server's license key reaches it.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    IntoStaticStr,
    VariantNames,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ServerKeyType {
    /// The server checks in with Scanopy Cloud for its entitlement.
    #[default]
    Online,
    /// The key carries the entitlement, so the server never checks in. Air-gapped servers use one.
    Offline,
}

impl std::str::FromStr for ServerKeyType {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "online" => Ok(Self::Online),
            "offline" => Ok(Self::Offline),
            other => Err(anyhow::anyhow!("unknown server key type {other}")),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct ServerBase {
    /// Organization whose license key the server runs.
    pub organization_id: Uuid,
    /// A label for the server. Unset shows the server's class and version.
    pub name: Option<String>,
    /// Whether the server checks in with Scanopy Cloud.
    pub key_type: ServerKeyType,
    /// The id the server's database holds. An online server created by the setup form gets one
    /// from Scanopy Cloud, which `scanopy server install` passes to it. `None` on the one row
    /// shared by servers too old to send an id, and on offline-key servers.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub instance_id: Option<Uuid>,
    /// Version the latest check-in reported, as semver text.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub server_version: Option<String>,
    /// Source address Scanopy Cloud observed on the latest check-in. The server never sends an
    /// address; behind NAT several servers share one.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only, value_type = Option<String>, example = "203.0.113.7")]
    pub last_seen_ip: Option<IpAddr>,
    /// Whether the server is for staging, testing or recovery. Production and non-production
    /// servers take slots from separate limits. `None` when the latest check-in came from a
    /// server older than the setting: it counts as production and is never refused.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub non_production: Option<bool>,
    /// First check-in. `None` until the server checks in.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub first_seen_at: Option<DateTime<Utc>>,
    /// Latest check-in.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub last_seen_at: Option<DateTime<Utc>>,
    /// When the server last started counting in its class: its first check-in, its first after a
    /// silence, or a change of class. Slots go to active servers in this order, so a server coming
    /// back never displaces one that held the slot meanwhile.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub active_since: Option<DateTime<Utc>>,
    /// When the entitlement handed out at the latest check-in runs out, the date a server that
    /// stops checking in turns read-only. `None` on a check-in that was refused for being past
    /// the limit, and on rows from before the date was recorded.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub entitlement_expires_at: Option<DateTime<Utc>>,
    /// Offline-key servers only: a user confirmed the server is running.
    #[serde(default)]
    pub confirmed_running: bool,
    /// The settings saved in the setup form, which `scanopy server install` starts the server
    /// with. They hold no password.
    pub install_settings: Option<ServerInstallSettings>,
    /// The latest stage the server's install reported.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::ignored"
    )]
    #[schema(read_only)]
    pub install_report: Option<InstallReport>,
}

#[derive(
    Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Validate,
)]
pub struct Server {
    /// Server-assigned unique identifier.
    #[serde(default)]
    #[schema(read_only, required)]
    pub id: Uuid,
    /// When this record was first created.
    #[serde(default)]
    #[schema(read_only, required)]
    pub created_at: DateTime<Utc>,
    /// When this record was last modified.
    #[serde(default)]
    #[schema(read_only, required)]
    pub updated_at: DateTime<Utc>,
    #[serde(flatten)]
    pub base: ServerBase,
}

impl Server {
    /// What the server is called: its name, else its key type and class.
    pub fn label(&self) -> String {
        if let Some(name) = self.base.name.as_deref().filter(|n| !n.trim().is_empty()) {
            return name.to_string();
        }
        match (self.base.key_type, self.is_non_production()) {
            (ServerKeyType::Offline, _) => "Air-gapped server",
            (ServerKeyType::Online, true) => "Non-production server",
            (ServerKeyType::Online, false) => "Production server",
        }
        .to_string()
    }

    /// Whether the server has checked in at least once.
    pub fn has_checked_in(&self) -> bool {
        self.base.first_seen_at.is_some()
    }

    /// Whether the server counts against the limit at `now`: it checked in within
    /// `LICENSE_SILENCE_THRESHOLD_DAYS`, the span after which a server that stopped checking in
    /// counts as gone. A server that has never checked in doesn't count.
    pub fn is_active_at(&self, now: DateTime<Utc>) -> bool {
        self.base.last_seen_at.is_some_and(|last_seen_at| {
            now - last_seen_at < chrono::Duration::days(LICENSE_SILENCE_THRESHOLD_DAYS)
        })
    }

    /// The class whose slots the server takes. Servers that don't say are production.
    pub fn is_non_production(&self) -> bool {
        self.base.non_production.unwrap_or(false)
    }

    /// Whether this row is a saved setup still waiting for its install: one of this key type and
    /// class, from an online server that hasn't checked in yet, or an air-gapped one nobody has
    /// marked running.
    pub fn awaits_install(&self, key_type: ServerKeyType, non_production: bool) -> bool {
        self.base.key_type == key_type
            && self.is_non_production() == non_production
            && match key_type {
                ServerKeyType::Online => !self.has_checked_in(),
                ServerKeyType::Offline => !self.base.confirmed_running,
            }
    }
}

impl Display for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "server {}", self.id)
    }
}

impl crate::server::shared::events::log::EntityLog for Server {}

impl ChangeTriggersTopologyStaleness<Server> for Server {
    fn triggers_staleness(&self, _other: Option<Server>) -> bool {
        false
    }
}

impl Storable for Server {
    const HAS_SCD2: bool = false;

    fn set_updated_at(&mut self, time: DateTime<Utc>) {
        self.updated_at = time;
    }
    type BaseData = ServerBase;

    fn table_name() -> &'static str {
        "servers"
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
                ServerBase {
                    organization_id,
                    name,
                    key_type,
                    instance_id,
                    server_version,
                    last_seen_ip,
                    non_production,
                    first_seen_at,
                    last_seen_at,
                    active_since,
                    entitlement_expires_at,
                    confirmed_running,
                    install_settings,
                    install_report,
                },
        } = self.clone();

        Ok((
            vec![
                "id",
                "organization_id",
                "name",
                "key_type",
                "instance_id",
                "server_version",
                "last_seen_ip",
                "non_production",
                "first_seen_at",
                "last_seen_at",
                "active_since",
                "entitlement_expires_at",
                "confirmed_running",
                "install_settings",
                "install_report",
                "created_at",
                "updated_at",
            ],
            vec![
                SqlValue::Uuid(id),
                SqlValue::Uuid(organization_id),
                SqlValue::OptionalString(name),
                SqlValue::ServerKeyType(key_type),
                SqlValue::OptionalUuid(instance_id),
                SqlValue::OptionalString(server_version),
                SqlValue::OptionalIpAddr(last_seen_ip),
                SqlValue::OptionalBool(non_production),
                SqlValue::OptionTimestamp(first_seen_at),
                SqlValue::OptionTimestamp(last_seen_at),
                SqlValue::OptionTimestamp(active_since),
                SqlValue::OptionTimestamp(entitlement_expires_at),
                SqlValue::Bool(confirmed_running),
                SqlValue::OptionalServerInstallSettings(install_settings),
                SqlValue::OptionalInstallReport(install_report),
                SqlValue::Timestamp(created_at),
                SqlValue::Timestamp(updated_at),
            ],
        ))
    }

    fn from_row(row: &PgRow) -> Result<Self, anyhow::Error> {
        let key_type: String = row.get("key_type");
        Ok(Self {
            id: row.get("id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            base: ServerBase {
                organization_id: row.get("organization_id"),
                name: row.get("name"),
                key_type: key_type.parse()?,
                instance_id: row.get("instance_id"),
                server_version: row.get("server_version"),
                last_seen_ip: row
                    .get::<Option<ipnetwork::IpNetwork>, _>("last_seen_ip")
                    .map(|network| network.ip()),
                non_production: row.get("non_production"),
                first_seen_at: row.get("first_seen_at"),
                last_seen_at: row.get("last_seen_at"),
                active_since: row.get("active_since"),
                entitlement_expires_at: row.get("entitlement_expires_at"),
                confirmed_running: row.get("confirmed_running"),
                install_settings: row
                    .get::<Option<serde_json::Value>, _>("install_settings")
                    .map(serde_json::from_value)
                    .transpose()?,
                // A report this binary can't decode, written by a newer one, reads as none.
                install_report: row
                    .get::<Option<serde_json::Value>, _>("install_report")
                    .and_then(|value| serde_json::from_value(value).ok()),
            },
        })
    }
}

impl Entity for Server {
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

    const ENTITY_TYPE: EntityDiscriminants = EntityDiscriminants::Server;

    const ENTITY_NAME_SINGULAR: &'static str = "Server";
    const ENTITY_NAME_PLURAL: &'static str = "Servers";
    const ENTITY_DESCRIPTION: &'static str = "Self-hosted servers running the organization's license key. Each one is created by the setup form, then updated by its install reports and license check-ins.";

    fn product_area() -> ProductArea {
        ProductArea::Platform
    }

    fn site_id(&self) -> Option<Uuid> {
        None
    }

    fn organization_id(&self) -> Option<Uuid> {
        Some(self.base.organization_id)
    }

    fn updated_at(&self) -> DateTime<Utc> {
        self.updated_at
    }
}
